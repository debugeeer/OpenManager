//! Looking for a sequence of bytes (an AOB, "array of bytes") across the memory of a process,
//! wildcards allowed. The quality is in not reading what is not there: only the pages that pagemap
//! says are present, and inside each run a jump straight to the next possible start with memchr, so
//! most bytes are never compared.

use crate::maps::Region;
use crate::reader::{MemReader, Pagemap};

/// The bytes to find and which of them must match (false = a wildcard, anything goes).
pub struct Pattern {
    bytes: Vec<u8>,
    mask: Vec<bool>,
    /// The first byte that is not a wildcard, to skip ahead to with memchr.
    anchor: Option<(usize, u8)>,
}

impl Pattern {
    /// From "48 8B ?? C0", "488B??C0" or "48 8b ? c0". ?? or ? is a wildcard.
    pub fn parse(text: &str) -> Result<Pattern, String> {
        let mut bytes = Vec::new();
        let mut mask = Vec::new();
        // Tokens split by spaces, but also "488B??" with no spaces: walk two chars at a time.
        let compact: String = text.split_whitespace().collect();
        let chars: Vec<char> = compact.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let a = chars[i];
            if a == '?' {
                bytes.push(0);
                mask.push(false);
                // A single ? or a ??: eat the second ? if it is there.
                i += if chars.get(i + 1) == Some(&'?') { 2 } else { 1 };
                continue;
            }
            let b = *chars.get(i + 1).ok_or("the pattern has a half byte at the end")?;
            let hi = a.to_digit(16).ok_or_else(|| format!("'{a}' is not hex"))?;
            let lo = b.to_digit(16).ok_or_else(|| format!("'{b}' is not hex"))?;
            bytes.push((hi * 16 + lo) as u8);
            mask.push(true);
            i += 2;
        }
        if bytes.is_empty() {
            return Err("the pattern is empty".into());
        }
        let anchor = mask.iter().position(|m| *m).map(|i| (i, bytes[i]));
        Ok(Pattern { bytes, mask, anchor })
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn raw_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn raw_mask(&self) -> &[bool] {
        &self.mask
    }

    /// Does the pattern sit at the start of `window`?
    fn matches(&self, window: &[u8]) -> bool {
        window.len() >= self.bytes.len()
            && self
                .bytes
                .iter()
                .zip(&self.mask)
                .enumerate()
                .all(|(i, (b, keep))| !keep || window[i] == *b)
    }

    /// Every start of the pattern inside `buf` (relative to its start).
    fn find_all(&self, buf: &[u8], out: &mut Vec<usize>, limit: usize) {
        let n = self.bytes.len();
        if buf.len() < n {
            return;
        }
        match self.anchor {
            // Jump from one anchor byte to the next; most of the buffer is never looked at.
            Some((at, value)) => {
                let last_start = buf.len() - n;
                let mut from = at;
                while from <= last_start + at {
                    let hay = &buf[from..];
                    let found = unsafe {
                        libc::memchr(hay.as_ptr() as *const libc::c_void, value as i32, hay.len())
                    };
                    if found.is_null() {
                        break;
                    }
                    let pos = from + (found as usize - hay.as_ptr() as usize);
                    if pos < at {
                        from = pos + 1;
                        continue;
                    }
                    let start = pos - at;
                    if start <= last_start && self.matches(&buf[start..]) {
                        out.push(start);
                        if out.len() >= limit {
                            return;
                        }
                    }
                    from = pos + 1;
                }
            }
            // All wildcards: every position matches, which is not a useful search, but be correct.
            None => {
                for start in 0..=buf.len() - n {
                    out.push(start);
                    if out.len() >= limit {
                        return;
                    }
                }
            }
        }
    }
}

/// Which regions to look in.
pub struct Where {
    pub writable_only: bool,
    pub include_file_backed: bool,
}

impl Default for Where {
    fn default() -> Where {
        // By default the data an app keeps and can change: anonymous writable memory.
        Where { writable_only: true, include_file_backed: false }
    }
}

impl Where {
    fn wants(&self, r: &Region) -> bool {
        r.read && (!self.writable_only || r.write) && (self.include_file_backed || r.is_anonymous())
    }
}

/// How much to read at once. Big enough that the cost of the call is nothing next to the bytes, and
/// the overlap so a pattern across the seam of two windows is still found.
const WINDOW: usize = 4 << 20;

/// All the addresses where `pattern` is found, up to `limit`.
pub fn scan(
    reader: &dyn MemReader,
    pagemap: &Pagemap,
    regions: &[Region],
    pattern: &Pattern,
    sel: &Where,
    limit: usize,
) -> Vec<u64> {
    let mut hits = Vec::new();
    let overlap = pattern.len() as u64 - 1;
    for r in regions.iter().filter(|r| sel.wants(r)) {
        for (run_start, run_len) in pagemap.present_runs(r.start, r.end) {
            let run_end = run_start + run_len;
            let mut at = run_start;
            while at < run_end {
                let want = ((run_end - at) as usize).min(WINDOW);
                let mut buf = vec![0u8; want];
                let got = reader.read_at(at, &mut buf);
                if got == 0 {
                    at += pagemap.page_size();
                    continue;
                }
                buf.truncate(got);
                let mut found = Vec::new();
                pattern.find_all(&buf, &mut found, limit - hits.len());
                for pos in found {
                    hits.push(at + pos as u64);
                }
                if hits.len() >= limit {
                    return hits;
                }
                // Step back the overlap so a match on the seam is not lost, but always move on.
                let step = (got as u64).saturating_sub(overlap).max(1);
                at += step;
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_spaced_and_compact() {
        let p = Pattern::parse("48 8B ?? C0").unwrap();
        assert_eq!(p.bytes, [0x48, 0x8b, 0x00, 0xc0]);
        assert_eq!(p.mask, [true, true, false, true]);
        assert_eq!(p.anchor, Some((0, 0x48)));
        // Compact with a single ? as the third byte is still well formed.
        assert_eq!(Pattern::parse("488b?c0").unwrap().bytes, [0x48, 0x8b, 0x00, 0xc0]);
        assert_eq!(Pattern::parse("488B??C0").unwrap().bytes, [0x48, 0x8b, 0x00, 0xc0]);
        // A half byte at the end is an error.
        assert!(Pattern::parse("48 8").is_err());
        assert!(Pattern::parse("ZZ").is_err());
        assert!(Pattern::parse("").is_err());
    }

    #[test]
    fn a_leading_wildcard_still_anchors_on_the_first_real_byte() {
        let p = Pattern::parse("?? 8B C0").unwrap();
        assert_eq!(p.anchor, Some((1, 0x8b)));
        let hay = [0x11, 0x8b, 0xc0, 0x99, 0x22, 0x8b, 0xc0];
        let mut out = Vec::new();
        p.find_all(&hay, &mut out, 10);
        assert_eq!(out, [0, 4]);
    }

    #[test]
    fn finds_with_wildcards_and_respects_the_limit() {
        let p = Pattern::parse("DE AD ?? EF").unwrap();
        let hay = [0u8, 0xde, 0xad, 0x01, 0xef, 0xde, 0xad, 0x02, 0xef, 0xde];
        let mut out = Vec::new();
        p.find_all(&hay, &mut out, 10);
        assert_eq!(out, [1, 5]);
        let mut one = Vec::new();
        p.find_all(&hay, &mut one, 1);
        assert_eq!(one, [1]);
    }

    #[test]
    fn no_match() {
        let p = Pattern::parse("ca fe").unwrap();
        let mut out = Vec::new();
        p.find_all(&[0, 1, 2, 3], &mut out, 10);
        assert!(out.is_empty());
    }
}
