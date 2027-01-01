//! Reading the memory of another process. Read only.
//!
//! The way with the least cost per call is process_vm_readv: one system call copies straight from
//! the other process to ours, with no file in between and no stop of the app. When the kernel
//! refuses it (some have it turned off), we fall back to pread on /proc/<pid>/mem, which root can
//! always open. A kernel module, when there is one, is another MemReader plugged in here.

use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;

/// A source of the bytes of a process. Only reads.
pub trait MemReader {
    /// Fills `buf` from `address`. Returns how many bytes were really read (0 if the page is not
    /// there). Never reads past a hole: a short read is normal, not an error.
    fn read_at(&self, address: u64, buf: &mut [u8]) -> usize;

    /// How it reads, for the report.
    fn how(&self) -> &'static str;
}

pub struct ProcReader {
    pid: i32,
    mem: Option<File>,
    vm: bool,
}

impl ProcReader {
    pub fn open(pid: i32) -> std::io::Result<ProcReader> {
        // The process has to exist; a stat of its folder says so with a clear error.
        std::fs::metadata(format!("/proc/{pid}"))?;
        let mem = File::open(format!("/proc/{pid}/mem")).ok();
        Ok(ProcReader { pid, mem, vm: process_vm_works(pid) })
    }

    fn vm_read(&self, address: u64, buf: &mut [u8]) -> Option<usize> {
        let local = libc::iovec { iov_base: buf.as_mut_ptr() as *mut libc::c_void, iov_len: buf.len() };
        let remote = libc::iovec { iov_base: address as *mut libc::c_void, iov_len: buf.len() };
        let n = unsafe { libc::process_vm_readv(self.pid, &local, 1, &remote, 1, 0) };
        if n < 0 {
            None
        } else {
            Some(n as usize)
        }
    }
}

impl MemReader for ProcReader {
    fn read_at(&self, address: u64, buf: &mut [u8]) -> usize {
        if self.vm {
            if let Some(n) = self.vm_read(address, buf) {
                return n;
            }
        }
        match &self.mem {
            Some(f) => f.read_at(buf, address).unwrap_or(0),
            None => 0,
        }
    }

    fn how(&self) -> &'static str {
        if self.vm {
            "process_vm_readv"
        } else if self.mem.is_some() {
            "/proc/pid/mem"
        } else {
            "none"
        }
    }
}

/// Tries process_vm_readv once against the process's own first mapped page: if the kernel has it
/// off it says ENOSYS here instead of failing on every read later.
fn process_vm_works(pid: i32) -> bool {
    let mut byte = [0u8; 1];
    // Any page: the one at the start of the first region. Read its address from maps cheaply.
    let maps = match std::fs::read_to_string(format!("/proc/{pid}/maps")) {
        Ok(m) => m,
        Err(_) => return false,
    };
    let address = maps
        .lines()
        .find_map(|l| l.split('-').next().and_then(|a| u64::from_str_radix(a, 16).ok()))
        .unwrap_or(0);
    let local = libc::iovec { iov_base: byte.as_mut_ptr() as *mut libc::c_void, iov_len: 1 };
    let remote = libc::iovec { iov_base: address as *mut libc::c_void, iov_len: 1 };
    let n = unsafe { libc::process_vm_readv(pid, &local, 1, &remote, 1, 0) };
    // ENOSYS means the call is not there at all; any other outcome means it works (a page may
    // just be absent). EPERM would mean no root, which is caught earlier.
    n >= 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ENOSYS)
}

/// Which pages of a range are really in RAM, from /proc/<pid>/pagemap. Reading only those, and
/// skipping the great empty holes a process leaves, is what makes a scan fast instead of touching
/// terabytes of nothing. Without pagemap (older or locked kernels) we say every page is present,
/// which is correct, only slower.
pub struct Pagemap {
    file: Option<File>,
    page: u64,
}

impl Pagemap {
    pub fn open(pid: i32) -> Pagemap {
        Pagemap {
            file: File::open(format!("/proc/{pid}/pagemap")).ok(),
            page: unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64,
        }
    }

    pub fn page_size(&self) -> u64 {
        self.page
    }

    /// The present pages of [start, end) as (address, length) runs, joined when next to each other.
    /// On any trouble, the whole range as one run: never miss memory, only read more of it.
    pub fn present_runs(&self, start: u64, end: u64) -> Vec<(u64, u64)> {
        let whole = vec![(start, end - start)];
        let file = match &self.file {
            Some(f) => f,
            None => return whole,
        };
        let pages = ((end - start) / self.page) as usize;
        if pages == 0 {
            return whole;
        }
        let mut raw = vec![0u8; pages * 8];
        // Each page is 8 bytes at (vaddr / page_size) * 8.
        if file.read_exact_at(&mut raw, start / self.page * 8).is_err() {
            return whole;
        }
        let mut runs: Vec<(u64, u64)> = Vec::new();
        for (i, chunk) in raw.chunks_exact(8).enumerate() {
            let entry = u64::from_ne_bytes(chunk.try_into().unwrap());
            // Bit 63: the page is present in RAM. Bit 62: it is swapped (still real memory).
            if entry & (1 << 63) == 0 && entry & (1 << 62) == 0 {
                continue;
            }
            let at = start + i as u64 * self.page;
            match runs.last_mut() {
                Some(last) if last.0 + last.1 == at => last.1 += self.page,
                _ => runs.push((at, self.page)),
            }
        }
        runs
    }
}

/// Reads up to `max` bytes from `address` into a new buffer, stopping at the first hole.
pub fn read_vec(reader: &dyn MemReader, address: u64, max: usize) -> Vec<u8> {
    let mut buf = vec![0u8; max];
    let n = reader.read_at(address, &mut buf);
    buf.truncate(n);
    buf
}

/// A C string from the process: bytes up to the first 0, at most `max`.
pub fn read_cstring(reader: &dyn MemReader, address: u64, max: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = address;
    // In steps, so a very long cap does not force one huge read.
    while out.len() < max {
        let want = (max - out.len()).min(256);
        let mut buf = vec![0u8; want];
        let n = reader.read_at(at, &mut buf);
        if n == 0 {
            break;
        }
        if let Some(end) = buf[..n].iter().position(|b| *b == 0) {
            out.extend_from_slice(&buf[..end]);
            return out;
        }
        out.extend_from_slice(&buf[..n]);
        at += n as u64;
    }
    out
}

/// Reads the file descriptor so the import is used even when nothing else needs it (keeps the mem
/// file open for the life of the reader). Not part of the public surface.
#[allow(dead_code)]
fn _keep(f: &File) -> i32 {
    f.as_raw_fd()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Our own memory, read from here, is the simplest honest test on any Linux.
    #[test]
    fn reads_our_own_memory() {
        let pid = std::process::id() as i32;
        let reader = ProcReader::open(pid).unwrap();
        let marker: [u8; 8] = [0xDE, 0xAD, 0xBE, 0xEF, 0x11, 0x22, 0x33, 0x44];
        let mut got = [0u8; 8];
        let n = reader.read_at(marker.as_ptr() as u64, &mut got);
        assert_eq!(n, 8, "how={}", reader.how());
        assert_eq!(got, marker);
    }

    #[test]
    fn a_missing_page_is_a_short_read_not_a_crash() {
        let reader = ProcReader::open(std::process::id() as i32).unwrap();
        let mut buf = [0u8; 16];
        // An address almost certainly not mapped.
        assert_eq!(reader.read_at(0x10, &mut buf), 0);
    }

    #[test]
    fn reads_a_string() {
        let reader = ProcReader::open(std::process::id() as i32).unwrap();
        let text = b"hello\0after";
        let got = read_cstring(&reader, text.as_ptr() as u64, 64);
        assert_eq!(got, b"hello");
    }
}
