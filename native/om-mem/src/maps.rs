//! The memory map of a process: its regions and the files (modules) mapped into it.
//! Read from /proc/<pid>/maps, which root can always see.

use crate::json::quote;
use std::fmt::Write;

#[derive(Clone)]
pub struct Region {
    pub start: u64,
    pub end: u64,
    pub read: bool,
    pub write: bool,
    pub exec: bool,
    pub private: bool,
    pub offset: u64,
    pub path: String,
}

impl Region {
    pub fn size(&self) -> u64 {
        self.end - self.start
    }

    /// "rw-p" and the like, the usual form.
    pub fn perms(&self) -> String {
        let f = |b, c| if b { c } else { '-' };
        format!("{}{}{}{}", f(self.read, 'r'), f(self.write, 'w'), f(self.exec, 'x'), if self.private { 'p' } else { 's' })
    }

    /// A region with no file behind it, where an app keeps its own data: heap, stack, anon mmap.
    pub fn is_anonymous(&self) -> bool {
        self.path.is_empty() || self.path.starts_with('[')
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\"start\":{},\"end\":{},\"size\":{},\"perms\":{},\"offset\":{},\"path\":{}}}",
            self.start, self.end, self.size(), quote(&self.perms()), self.offset, quote(&self.path)
        )
    }
}

/// A file mapped into the process: where it begins and what of it is mapped. Between `base` and `end`
/// there may be holes, with other modules in them: the JIT cache of ART has them of hundreds of GB.
pub struct Module {
    pub path: String,
    pub base: u64,
    pub end: u64,
    pub executable: bool,
    /// Each of its mappings, from start to end.
    pub ranges: Vec<(u64, u64)>,
}

impl Module {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// The bytes that are mapped, without the holes.
    pub fn size(&self) -> u64 {
        self.ranges.iter().map(|(start, end)| end - start).sum()
    }

    pub fn contains(&self, address: u64) -> bool {
        self.ranges.iter().any(|(start, end)| address >= *start && address < *end)
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\"name\":{},\"path\":{},\"base\":{},\"end\":{},\"size\":{},\"executable\":{}}}",
            quote(self.name()), quote(&self.path), self.base, self.end, self.size(), self.executable
        )
    }
}

pub fn read(pid: i32) -> std::io::Result<Vec<Region>> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/maps"))?;
    Ok(parse(&text))
}

pub fn parse(text: &str) -> Vec<Region> {
    let mut out = Vec::new();
    for line in text.lines() {
        // start-end perms offset dev inode path
        let mut it = line.splitn(6, ' ').filter(|s| !s.is_empty());
        let range = match it.next() {
            Some(r) => r,
            None => continue,
        };
        let (start, end) = match range.split_once('-') {
            Some((a, b)) => (
                u64::from_str_radix(a, 16).unwrap_or(0),
                u64::from_str_radix(b, 16).unwrap_or(0),
            ),
            None => continue,
        };
        let perms = it.next().unwrap_or("----");
        let offset = it.next().and_then(|o| u64::from_str_radix(o, 16).ok()).unwrap_or(0);
        it.next(); // dev
        it.next(); // inode
        let path = it.next().unwrap_or("").trim().to_string();
        let perm = |i: usize, c: u8| perms.as_bytes().get(i) == Some(&c);
        if end > start {
            out.push(Region {
                start,
                end,
                read: perm(0, b'r'),
                write: perm(1, b'w'),
                exec: perm(2, b'x'),
                private: perm(3, b'p'),
                offset,
                path,
            });
        }
    }
    out
}

/// The files mapped into the process, each once, from the lowest to the highest address of its
/// mappings. The base is where a library is loaded, what a pointer chain or a pattern is counted from.
pub fn modules(regions: &[Region]) -> Vec<Module> {
    let mut out: Vec<Module> = Vec::new();
    for r in regions {
        if r.path.is_empty() || r.path.starts_with('[') || r.path.starts_with("anon") {
            continue;
        }
        match out.iter_mut().find(|m| m.path == r.path) {
            Some(m) => {
                m.base = m.base.min(r.start);
                m.end = m.end.max(r.end);
                m.executable |= r.exec;
                m.ranges.push((r.start, r.end));
            }
            None => out.push(Module {
                path: r.path.clone(),
                base: r.start,
                end: r.end,
                executable: r.exec,
                ranges: vec![(r.start, r.end)],
            }),
        }
    }
    out
}

/// The module a given address falls in, if any. Not one that only has it in a hole.
pub fn module_at<'a>(modules: &'a [Module], address: u64) -> Option<&'a Module> {
    modules.iter().find(|m| m.contains(address))
}

/// How many bytes a pointer has in the process. One of 64 bits always has something above the first
/// 4 GB: its stack, at least.
pub fn pointer_size(regions: &[Region]) -> usize {
    if regions.iter().any(|r| r.end > u32::MAX as u64) {
        8
    } else {
        4
    }
}

/// A one-line summary of the map: how many regions and how much memory, by kind.
pub fn summary(regions: &[Region]) -> String {
    let (mut total, mut anon, mut writable) = (0u64, 0u64, 0u64);
    for r in regions {
        total += r.size();
        if r.is_anonymous() {
            anon += r.size();
        }
        if r.write {
            writable += r.size();
        }
    }
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"regions\":{},\"total\":{total},\"anonymous\":{anon},\"writable\":{writable}}}",
        regions.len()
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
12c00000-12e00000 rw-p 00000000 00:00 0                                  [anon:dalvik-main space]
7f1000000000-7f1000050000 r-xp 00000000 fd:00 123   /system/lib64/libc.so
7f1000050000-7f1000060000 r--p 00050000 fd:00 123   /system/lib64/libc.so
7f1000060000-7f1000061000 rw-p 00060000 fd:00 123   /system/lib64/libc.so
7fffffffe000-7ffffffff000 rw-p 00000000 00:00 0                          [stack]
";

    #[test]
    fn parses_regions() {
        let r = parse(SAMPLE);
        assert_eq!(r.len(), 5);
        assert_eq!(r[0].perms(), "rw-p");
        assert!(r[0].is_anonymous());
        assert_eq!(r[1].start, 0x7f1000000000);
        assert!(r[1].exec && r[1].read && !r[1].write);
        assert_eq!(r[1].path, "/system/lib64/libc.so");
    }

    #[test]
    fn groups_a_module_across_its_mappings() {
        let m = modules(&parse(SAMPLE));
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].name(), "libc.so");
        assert_eq!(m[0].base, 0x7f1000000000);
        assert_eq!(m[0].end, 0x7f1000061000);
        assert!(m[0].executable);
    }

    #[test]
    fn finds_the_module_at_an_address() {
        let m = modules(&parse(SAMPLE));
        assert_eq!(module_at(&m, 0x7f1000050100).map(|m| m.name()), Some("libc.so"));
        assert!(module_at(&m, 0x12c00000).is_none());
    }

    /// The JIT cache of ART: the same file in parts that are very far apart, with others between them.
    #[test]
    fn a_module_does_not_have_its_holes() {
        let m = modules(&parse(
            "\
50000000-52000000 r--s 00000000 00:01 9   /memfd:jit-cache (deleted)
7000000000-7000050000 r-xp 00000000 fd:00 123   /system/lib64/libc.so
7f00000000-7f02000000 r-xs 02000000 00:01 9   /memfd:jit-cache (deleted)
",
        ));
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].base, m[0].end), (0x50000000, 0x7f02000000));
        assert_eq!(m[0].size(), 0x4000000);
        assert!(m[0].to_json().contains("\"size\":67108864,"));
        assert_eq!(m[1].size(), 0x50000);
        // The last byte of each part, what is inside of the hole, and the hole.
        assert_eq!(module_at(&m, 0x51ffffff).map(|m| m.name()), Some("memfd:jit-cache (deleted)"));
        assert_eq!(module_at(&m, 0x7f01ffffff).map(|m| m.name()), Some("memfd:jit-cache (deleted)"));
        assert_eq!(module_at(&m, 0x7000000010).map(|m| m.name()), Some("libc.so"));
        assert!(module_at(&m, 0x52000000).is_none());
        assert!(module_at(&m, 0x7f02000000).is_none());
    }

    #[test]
    fn a_pointer_is_as_wide_as_the_process() {
        assert_eq!(pointer_size(&parse(SAMPLE)), 8);
        // One of 32 bits, with something as high as it can be.
        let narrow = "\
12c00000-12e00000 rw-p 00000000 00:00 0   [anon:dalvik-main space]
ff800000-ffffe000 rw-p 00000000 00:00 0   [stack]
ffff0000-ffff1000 r-xp 00000000 00:00 0   [vectors]
";
        assert_eq!(pointer_size(&parse(narrow)), 4);
    }
}
