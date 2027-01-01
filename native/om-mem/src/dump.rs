//! Dumping a library (an ELF) straight from the memory of a process and repairing it so tools can
//! read it again. In memory the loader has spread the segments out by their virtual address, not
//! the way they sit in a file; a plain copy is not a valid ELF. We rebuild one where each loadable
//! segment's file offset equals its place in memory, and drop the section headers, which a dump
//! does not have. This is what an il2cpp or .so dumper does by hand.

use crate::reader::MemReader;

struct Elf {
    is64: bool,
    little: bool,
    phoff: u64,
    phentsize: usize,
    phnum: usize,
    header_len: usize,
}

fn u16(b: &[u8], at: usize, little: bool) -> u16 {
    let v = [b[at], b[at + 1]];
    if little {
        u16::from_le_bytes(v)
    } else {
        u16::from_be_bytes(v)
    }
}

fn u32(b: &[u8], at: usize, little: bool) -> u32 {
    let v: [u8; 4] = b[at..at + 4].try_into().unwrap();
    if little {
        u32::from_le_bytes(v)
    } else {
        u32::from_be_bytes(v)
    }
}

fn u64v(b: &[u8], at: usize, little: bool) -> u64 {
    let v: [u8; 8] = b[at..at + 8].try_into().unwrap();
    if little {
        u64::from_le_bytes(v)
    } else {
        u64::from_be_bytes(v)
    }
}

impl Elf {
    fn parse(ident_and_header: &[u8]) -> Result<Elf, String> {
        let b = ident_and_header;
        if b.len() < 64 || &b[..4] != b"\x7fELF" {
            return Err("there is no ELF at that address".into());
        }
        let is64 = match b[4] {
            1 => false,
            2 => true,
            _ => return Err("the ELF class is neither 32 nor 64 bits".into()),
        };
        let little = match b[5] {
            1 => true,
            2 => false,
            _ => return Err("the ELF byte order is unknown".into()),
        };
        let (phoff, phentsize, phnum, header_len) = if is64 {
            (u64v(b, 0x20, little), u16(b, 0x36, little) as usize, u16(b, 0x38, little) as usize, 64)
        } else {
            (u32(b, 0x1c, little) as u64, u16(b, 0x2a, little) as usize, u16(b, 0x2c, little) as usize, 52)
        };
        if phnum == 0 || phnum > 1024 || phentsize < if is64 { 56 } else { 32 } {
            return Err("the ELF program headers make no sense".into());
        }
        Ok(Elf { is64, little, phoff, phentsize, phnum, header_len })
    }
}

/// A loadable segment, as read from a program header.
struct Load {
    vaddr: u64,
    memsz: u64,
    phdr_at: usize,
}

/// The repaired file, and how much of its segments could not be read: that is zeros in `bytes`.
pub struct Dump {
    pub bytes: Vec<u8>,
    pub skipped: u64,
}

/// Fills `buf` from `address`. What cannot be read is left as it was, and the reading goes on in the
/// next page. Returns how many bytes were left out.
fn read_over_holes(reader: &dyn MemReader, address: u64, buf: &mut [u8]) -> u64 {
    // The smallest page there is; a larger one only takes more steps.
    const PAGE: u64 = 4096;
    let mut at = 0usize;
    let mut skipped = 0u64;
    while at < buf.len() {
        let here = address + at as u64;
        let n = reader.read_at(here, &mut buf[at..]);
        if n > 0 {
            at += n;
            continue;
        }
        let hole = ((PAGE - here % PAGE) as usize).min(buf.len() - at);
        skipped += hole as u64;
        at += hole;
    }
    skipped
}

/// Reads the ELF at `base` and rebuilds it.
pub fn dump(reader: &dyn MemReader, base: u64) -> Result<Dump, String> {
    let mut head = vec![0u8; 64];
    if reader.read_at(base, &mut head) < 64 {
        return Err("the start of the library could not be read".into());
    }
    let elf = Elf::parse(&head)?;

    // The program header table.
    let ph_bytes = elf.phnum * elf.phentsize;
    let mut ph = vec![0u8; ph_bytes];
    if reader.read_at(base + elf.phoff, &mut ph) < ph_bytes {
        return Err("the program headers could not be read".into());
    }

    // The loadable segments; PT_LOAD is type 1.
    let mut loads = Vec::new();
    for i in 0..elf.phnum {
        let at = i * elf.phentsize;
        let p = &ph[at..at + elf.phentsize];
        let p_type = u32(p, 0, elf.little);
        if p_type != 1 {
            continue;
        }
        let (vaddr, memsz) = if elf.is64 {
            (u64v(p, 0x10, elf.little), u64v(p, 0x28, elf.little))
        } else {
            (u32(p, 0x08, elf.little) as u64, u32(p, 0x14, elf.little) as u64)
        };
        loads.push(Load { vaddr, memsz, phdr_at: at });
    }
    if loads.is_empty() {
        return Err("the ELF has no loadable segments".into());
    }

    // Where in memory the first byte of the file lives, so every vaddr is counted from there.
    let min_vaddr = loads.iter().map(|l| l.vaddr).min().unwrap();
    let max_end = loads.iter().map(|l| l.vaddr + l.memsz).max().unwrap();
    let size = (max_end - min_vaddr) as usize;
    if size == 0 || size > (1usize << 31) {
        return Err("the ELF size is not sensible".into());
    }
    let mut out = vec![0u8; size];
    let mut skipped = 0u64;

    // Each segment, copied from memory to the file offset we are about to declare for it.
    for l in &loads {
        let file_off = (l.vaddr - min_vaddr) as usize;
        let mem_at = base + (l.vaddr - min_vaddr);
        let want = l.memsz as usize;
        if file_off + want > out.len() {
            continue;
        }
        skipped += read_over_holes(reader, mem_at, &mut out[file_off..file_off + want]);
    }

    // The header and program headers are inside the first segment (file offset 0); rewrite the
    // program headers there so file offset = memory offset and the whole segment is "in the file".
    let put_u64 = |out: &mut [u8], at: usize, v: u64, little: bool| {
        let bytes = if little { v.to_le_bytes() } else { v.to_be_bytes() };
        out[at..at + 8].copy_from_slice(&bytes);
    };
    let put_u32 = |out: &mut [u8], at: usize, v: u32, little: bool| {
        let bytes = if little { v.to_le_bytes() } else { v.to_be_bytes() };
        out[at..at + 4].copy_from_slice(&bytes);
    };
    let ph_base = elf.phoff as usize;
    if ph_base + ph_bytes <= out.len() {
        for l in &loads {
            let at = ph_base + l.phdr_at;
            let new_off = l.vaddr - min_vaddr;
            if elf.is64 {
                put_u64(&mut out, at + 0x08, new_off, elf.little); // p_offset
                put_u64(&mut out, at + 0x20, l.memsz, elf.little); // p_filesz = p_memsz
            } else {
                put_u32(&mut out, at + 0x04, new_off as u32, elf.little); // p_offset
                put_u32(&mut out, at + 0x10, l.memsz as u32, elf.little); // p_filesz
            }
        }
    }

    // A dump has no section headers: drop them so tools read the segments instead.
    if elf.is64 && out.len() >= elf.header_len {
        put_u64(&mut out, 0x28, 0, elf.little); // e_shoff
        put_u16(&mut out, 0x3c, 0, elf.little); // e_shnum
        put_u16(&mut out, 0x3e, 0, elf.little); // e_shstrndx
    } else if out.len() >= elf.header_len {
        put_u32(&mut out, 0x20, 0, elf.little);
        put_u16(&mut out, 0x30, 0, elf.little);
        put_u16(&mut out, 0x32, 0, elf.little);
    }

    Ok(Dump { bytes: out, skipped })
}

fn put_u16(out: &mut [u8], at: usize, v: u16, little: bool) {
    let bytes = if little { v.to_le_bytes() } else { v.to_be_bytes() };
    out[at..at + 2].copy_from_slice(&bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The same, but some of its bytes are not there: a read stops where they begin.
    struct Holed {
        inner: Fake,
        hole: std::ops::Range<u64>,
    }
    impl MemReader for Holed {
        fn read_at(&self, address: u64, buf: &mut [u8]) -> usize {
            if self.hole.contains(&address) {
                return 0;
            }
            let until = if address < self.hole.start { (self.hole.start - address) as usize } else { usize::MAX };
            let n = buf.len().min(until);
            self.inner.read_at(address, &mut buf[..n])
        }
        fn how(&self) -> &'static str {
            "holed"
        }
    }

    const PHOFF: usize = 64;

    /// A minimal ELF64 with one PT_LOAD covering the whole image, as it looks in memory.
    fn small_elf64(memsz: u64) -> Vec<u8> {
        let phoff = PHOFF as u64;
        let phentsize = 56usize;
        let mut img = vec![0u8; memsz as usize];
        img[..4].copy_from_slice(b"\x7fELF");
        img[4] = 2; // 64-bit
        img[5] = 1; // little endian
        img[0x20..0x28].copy_from_slice(&phoff.to_le_bytes()); // e_phoff
        img[0x28..0x30].copy_from_slice(&0x1234u64.to_le_bytes()); // e_shoff (to be cleared)
        img[0x36..0x38].copy_from_slice(&(phentsize as u16).to_le_bytes());
        img[0x38..0x3a].copy_from_slice(&1u16.to_le_bytes()); // e_phnum
        img[0x3c..0x3e].copy_from_slice(&7u16.to_le_bytes()); // e_shnum (to be cleared)
        // One PT_LOAD at vaddr 0, memsz 0x2000, but p_filesz smaller as if on disk.
        let at = PHOFF;
        img[at..at + 4].copy_from_slice(&1u32.to_le_bytes()); // p_type = PT_LOAD
        img[at + 0x08..at + 0x10].copy_from_slice(&0u64.to_le_bytes()); // p_offset
        img[at + 0x10..at + 0x18].copy_from_slice(&0u64.to_le_bytes()); // p_vaddr
        img[at + 0x20..at + 0x28].copy_from_slice(&0x40u64.to_le_bytes()); // p_filesz (wrong on purpose)
        img[at + 0x28..at + 0x30].copy_from_slice(&memsz.to_le_bytes()); // p_memsz
        img
    }

    /// One byte of "code" past the headers. The dump must come back a valid ELF with e_shoff cleared.
    #[test]
    fn repairs_a_small_elf64() {
        let little = true;
        let at = PHOFF;
        let memsz = 0x2000u64;
        let mut img = small_elf64(memsz);
        img[0x1fff] = 0xAB; // a byte near the end, only present in memory

        let fake = Fake { base: 0x7f0000000000, bytes: img };
        let Dump { bytes: out, skipped } = dump(&fake, fake.base).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(out.len(), memsz as usize);
        assert_eq!(&out[..4], b"\x7fELF");
        // Section headers dropped.
        assert_eq!(u64v(&out, 0x28, little), 0);
        assert_eq!(u16(&out, 0x3c, little), 0);
        // p_filesz repaired to p_memsz, so the whole segment is in the file.
        assert_eq!(u64v(&out, at + 0x20, little), memsz);
        // The late byte made it into the dump.
        assert_eq!(out[0x1fff], 0xAB);
    }

    /// Two pages in the middle are not there: they are zeros and counted, and what follows is not lost.
    #[test]
    fn counts_the_pages_that_could_not_be_read() {
        let mut img = small_elf64(0x5000);
        img[0x1000..].fill(0xAB);
        let base = 0x7f0000000000u64;
        let holed = Holed { inner: Fake { base, bytes: img }, hole: base + 0x2000..base + 0x4000 };
        let d = dump(&holed, base).unwrap();
        assert_eq!(d.skipped, 0x2000);
        assert_eq!(d.bytes.len(), 0x5000);
        assert!(d.bytes[0x1000..0x2000].iter().all(|b| *b == 0xAB));
        assert!(d.bytes[0x2000..0x4000].iter().all(|b| *b == 0));
        assert!(d.bytes[0x4000..].iter().all(|b| *b == 0xAB));
    }

    /// The memory ends before the segment does, and not at the end of a page.
    #[test]
    fn counts_what_is_missing_at_the_end() {
        let mut img = small_elf64(0x3000);
        img.truncate(0x1800);
        let fake = Fake { base: 0x10000, bytes: img };
        let d = dump(&fake, fake.base).unwrap();
        assert_eq!(d.skipped, 0x1800);
        assert_eq!(d.bytes.len(), 0x3000);
    }

    #[test]
    fn rejects_what_is_not_an_elf() {
        let fake = Fake { base: 0x1000, bytes: vec![0u8; 64] };
        assert!(dump(&fake, 0x1000).is_err());
    }
}
