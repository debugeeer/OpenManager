//! A pointer chain: from a fixed start, follow a pointer, add an offset, follow again... the way a
//! value keeps its place across runs of an app even though the address changes. The same idea as in
//! Cheat Engine or GameGuardian.
//!
//! The chain resolves to an ADDRESS. Starting at `base`, for every offset but the last we read the
//! pointer there (`4` bytes on 32-bit, `8` on 64-bit) and go to it; the last offset is added
//! without a read, because it names the field, not another pointer. Each step is reported, so a
//! broken link is easy to see.

use crate::reader::MemReader;

pub struct Step {
    pub read_at: u64,
    pub pointer: Option<u64>,
}

pub struct Resolved {
    pub address: Option<u64>,
    pub steps: Vec<Step>,
}

fn read_pointer(reader: &dyn MemReader, address: u64, ptr_size: usize) -> Option<u64> {
    let mut buf = [0u8; 8];
    if reader.read_at(address, &mut buf[..ptr_size]) == ptr_size {
        Some(u64::from_le_bytes(buf))
    } else {
        None
    }
}

pub fn resolve(reader: &dyn MemReader, base: u64, offsets: &[i64], ptr_size: usize) -> Resolved {
    let mut steps = Vec::new();
    if offsets.is_empty() {
        return Resolved { address: Some(base), steps };
    }
    let mut address = base;
    for (i, off) in offsets.iter().enumerate() {
        let here = address.wrapping_add(*off as u64);
        if i == offsets.len() - 1 {
            return Resolved { address: Some(here), steps };
        }
        let pointer = read_pointer(reader, here, ptr_size);
        steps.push(Step { read_at: here, pointer });
        match pointer {
            Some(p) if p != 0 => address = p,
            _ => return Resolved { address: None, steps },
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader backed by a flat image starting at a known base, for a honest chain test.
    struct Fake {
        base: u64,
        bytes: Vec<u8>,
    }

    impl MemReader for Fake {
        fn read_at(&self, address: u64, buf: &mut [u8]) -> usize {
            let start = match address.checked_sub(self.base) {
                Some(s) if (s as usize) < self.bytes.len() => s as usize,
                _ => return 0,
            };
            let n = buf.len().min(self.bytes.len() - start);
            buf[..n].copy_from_slice(&self.bytes[start..start + n]);
            n
        }
        fn how(&self) -> &'static str {
            "fake"
        }
    }

    #[test]
    fn follows_pointers_and_adds_the_last_offset() {
        // base+0x10 -> 0x1100; 0x1100+0x20 -> 0x1200; final = 0x1200 + 0x8.
        let base = 0x1000u64;
        let mut bytes = vec![0u8; 0x400];
        bytes[0x10..0x18].copy_from_slice(&0x1100u64.to_ne_bytes());
        // Next read is at 0x1100 + 0x20 = 0x1120, i.e. offset 0x120 into the image.
        bytes[0x120..0x128].copy_from_slice(&0x1200u64.to_ne_bytes());
        let fake = Fake { base, bytes };
        let r = resolve(&fake, base, &[0x10, 0x20, 0x8], 8);
        assert_eq!(r.address, Some(0x1208));
        assert_eq!(r.steps.len(), 2);
        assert_eq!(r.steps[0].pointer, Some(0x1100));
    }

    #[test]
    fn follows_32bit_pointers_without_reading_neighboring_bytes() {
        let base = 0x1000u64;
        let mut bytes = vec![0xFFu8; 0x400];
        bytes[0x10..0x14].copy_from_slice(&0x1100u32.to_le_bytes());
        bytes[0x120..0x124].copy_from_slice(&0x1200u32.to_le_bytes());
        let fake = Fake { base, bytes };
        let r = resolve(&fake, base, &[0x10, 0x20, 0x4], 4);
        assert_eq!(r.address, Some(0x1204));
        assert_eq!(r.steps[0].pointer, Some(0x1100));
        assert_eq!(r.steps[1].pointer, Some(0x1200));
    }

    #[test]
    fn a_null_link_breaks_the_chain() {
        let fake = Fake { base: 0x1000, bytes: vec![0u8; 0x400] };
        let r = resolve(&fake, 0x1000, &[0x10, 0x20], 8);
        assert_eq!(r.address, None);
        assert_eq!(r.steps.last().unwrap().pointer, Some(0));
    }

    #[test]
    fn no_offsets_is_the_base_itself() {
        let fake = Fake { base: 0x1000, bytes: vec![0u8; 16] };
        assert_eq!(resolve(&fake, 0x1234, &[], 8).address, Some(0x1234));
    }
}
