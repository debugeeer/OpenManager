//! Optional client for the strictly read-only GKI kernel module (`/dev/om_mem`).
//!
//! If `/dev/om_mem` is loaded and reports matching `OM_MEM_ABI_VERSION`, `om-mem`
//! uses kernel-side zero-copy AOB scanning (`kmap_local_page` + rare-byte anchor
//! + asm `memchr`), direct VMA tree walks, and single-ioctl pointer chains.
//! Otherwise, callers fall back cleanly to `process_vm_readv` + `pagemap`.

use crate::maps::Region;
use std::fs::File;
use std::mem::size_of;
use std::os::unix::io::AsRawFd;

pub const DEVICE_PATH: &str = "/dev/om_mem";
pub const ABI_VERSION: u32 = 2;

pub const MAX_READ: usize = 4 * 1024 * 1024;
pub const MAX_MAPS: usize = 8192;
pub const MAX_DEPTH: usize = 32;
pub const MAX_PAT: usize = 256;
pub const MAX_HITS: usize = 4096;
pub const PATH_MAX: usize = 192;
pub const COMM_LEN: usize = 16;
pub const MAX_PROCS: usize = 4096;
pub const MAX_THREADS: usize = 4096;
pub const MAX_FDS: usize = 4096;
pub const UTS_LEN: usize = 65;

pub const VMA_READ: u32 = 1 << 0;
pub const VMA_WRITE: u32 = 1 << 1;
pub const VMA_EXEC: u32 = 1 << 2;
pub const VMA_SHARED: u32 = 1 << 3;
#[allow(dead_code)]
pub const VMA_ANON: u32 = 1 << 4;

const IOC_MAGIC: u64 = b'O' as u64;
const IOC_READ: u64 = 2;
const IOC_WRITE: u64 = 1;

const fn ioc(dir: u64, ty: u64, nr: u64, size: usize) -> libc::c_ulong {
    ((dir << 30) | ((size as u64) << 16) | (ty << 8) | nr) as libc::c_ulong
}

const IOC_INFO: libc::c_ulong = ioc(IOC_READ, IOC_MAGIC, 0x01, size_of::<Info>());
const IOC_MAPS: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, IOC_MAGIC, 0x02, size_of::<MapsReq>());
const IOC_READ_MEM: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, IOC_MAGIC, 0x03, size_of::<ReadReq>());
const IOC_CHAIN: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, IOC_MAGIC, 0x04, size_of::<ChainReq>());
const IOC_SCAN: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, IOC_MAGIC, 0x05, size_of::<ScanReq>());
const IOC_PROCS: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, IOC_MAGIC, 0x06, size_of::<ProcsReq>());
const IOC_THREADS: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, IOC_MAGIC, 0x07, size_of::<ThreadsReq>());
const IOC_FDS: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, IOC_MAGIC, 0x08, size_of::<FdsReq>());
const IOC_PROC_INFO: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, IOC_MAGIC, 0x09, size_of::<ProcInfo>());
const IOC_SYSINFO: libc::c_ulong = ioc(IOC_READ, IOC_MAGIC, 0x0A, size_of::<SysInfo>());

#[repr(C)]
#[derive(Default)]
pub struct Info {
    pub abi_version: u32,
    pub flags: u32,
    pub page_size: u32,
    pub max_pattern: u32,
    pub max_hits: u32,
    pub max_depth: u32,
    pub max_read_bytes: u64,
    pub max_scan_bytes: u64,
}

#[repr(C)]
#[derive(Clone)]
struct RawVma {
    start: u64,
    end: u64,
    offset: u64,
    perms: u32,
    reserved: u32,
    path: [u8; PATH_MAX],
}

impl Default for RawVma {
    fn default() -> Self {
        Self {
            start: 0,
            end: 0,
            offset: 0,
            perms: 0,
            reserved: 0,
            path: [0u8; PATH_MAX],
        }
    }
}

#[repr(C)]
struct MapsReq {
    pid: u32,
    max_entries: u32,
    start_addr: u64,
    out_vmas: u64,
    out_count: u32,
    truncated: u32,
}

#[repr(C)]
struct ReadReq {
    pid: u32,
    len: u32,
    addr: u64,
    out_buf: u64,
    out_read: u64,
}

#[repr(C)]
struct ChainReq {
    pid: u32,
    depth: u32,
    ptr_size: u32,
    reserved: u32,
    base: u64,
    offsets: [u64; MAX_DEPTH],
    out_addr: u64,
    out_steps: u32,
    out_ok: u32,
}

#[repr(C)]
struct ScanReq {
    pid: u32,
    pat_len: u32,
    max_hits: u32,
    required_perms: u32,
    start_addr: u64,
    end_addr: u64,
    pattern: [u8; MAX_PAT],
    mask: [u8; MAX_PAT],
    out_hits: u64,
    out_count: u32,
    truncated: u32,
    out_bytes_scanned: u64,
    out_pages_skipped: u64,
}

#[repr(C)]
#[derive(Clone, Default)]
pub struct ProcEntry {
    pub pid: u32,
    pub ppid: u32,
    pub tgid: u32,
    pub uid: u32,
    pub gid: u32,
    pub nr_threads: u32,
    pub prio: i32,
    pub nice: i32,
    pub oom_score_adj: i32,
    pub state: u32,
    pub utime_ns: u64,
    pub stime_ns: u64,
    pub rss_bytes: u64,
    pub cap_eff: u64,
    pub comm: [u8; COMM_LEN],
}

#[repr(C)]
struct ProcsReq {
    max_entries: u32,
    out_count: u32,
    out_procs: u64,
    truncated: u32,
    reserved: u32,
}

#[repr(C)]
#[derive(Clone, Default)]
pub struct ThreadEntry {
    pub tid: u32,
    pub prio: i32,
    pub nice: i32,
    pub state: u32,
    pub last_cpu: u32,
    pub reserved: u32,
    pub utime_ns: u64,
    pub stime_ns: u64,
    pub comm: [u8; COMM_LEN],
}

#[repr(C)]
struct ThreadsReq {
    pid: u32,
    max_entries: u32,
    out_threads: u64,
    out_count: u32,
    truncated: u32,
}

#[repr(C)]
#[derive(Clone)]
pub struct FdEntry {
    pub fd: u32,
    pub fd_type: u32,
    pub flags: u32,
    pub mode: u32,
    pub pos: u64,
    pub inode: u64,
    pub path: [u8; PATH_MAX],
}

impl Default for FdEntry {
    fn default() -> Self {
        Self {
            fd: 0,
            fd_type: 0,
            flags: 0,
            mode: 0,
            pos: 0,
            inode: 0,
            path: [0u8; PATH_MAX],
        }
    }
}

#[repr(C)]
struct FdsReq {
    pid: u32,
    max_entries: u32,
    start_fd: u32,
    out_count: u32,
    out_fds: u64,
    truncated: u32,
    reserved: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct ProcInfo {
    pub pid: u32,
    pub ppid: u32,
    pub tgid: u32,
    pub uid: u32,
    pub gid: u32,
    pub nr_threads: u32,
    pub prio: i32,
    pub nice: i32,
    pub oom_score_adj: i32,
    pub state: u32,
    pub cap_eff: u64,
    pub utime_ns: u64,
    pub stime_ns: u64,
    pub start_boottime_ns: u64,
    pub rss_anon_bytes: u64,
    pub rss_file_bytes: u64,
    pub rss_shmem_bytes: u64,
    pub swap_bytes: u64,
    pub min_flt: u64,
    pub maj_flt: u64,
    pub io_rchar: u64,
    pub io_wchar: u64,
    pub io_read_bytes: u64,
    pub io_write_bytes: u64,
    pub ns_uts: u32,
    pub ns_ipc: u32,
    pub ns_pid: u32,
    pub ns_net: u32,
    pub ns_cgroup: u32,
    pub reserved: u32,
    pub comm: [u8; COMM_LEN],
}

#[repr(C)]
#[derive(Clone)]
pub struct SysInfo {
    pub uptime_sec: u64,
    pub total_ram_bytes: u64,
    pub free_ram_bytes: u64,
    pub shared_ram_bytes: u64,
    pub buffer_ram_bytes: u64,
    pub total_swap_bytes: u64,
    pub free_swap_bytes: u64,
    pub page_size: u32,
    pub num_cpus: u32,
    pub release: [u8; UTS_LEN],
    pub machine: [u8; UTS_LEN],
    pub reserved: [u8; 6],
}

impl Default for SysInfo {
    fn default() -> Self {
        Self {
            uptime_sec: 0,
            total_ram_bytes: 0,
            free_ram_bytes: 0,
            shared_ram_bytes: 0,
            buffer_ram_bytes: 0,
            total_swap_bytes: 0,
            free_swap_bytes: 0,
            page_size: 0,
            num_cpus: 0,
            release: [0u8; UTS_LEN],
            machine: [0u8; UTS_LEN],
            reserved: [0u8; 6],
        }
    }
}

pub fn cstr(buf: &[u8]) -> String {
    let nul = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..nul]).to_string()
}

pub fn fd_type_name(ty: u32) -> &'static str {
    match ty {
        1 => "reg",
        2 => "dir",
        3 => "chr",
        4 => "blk",
        5 => "pipe",
        6 => "socket",
        7 => "link",
        _ => "unknown",
    }
}

pub struct KmodClient {
    file: File,
    #[allow(dead_code)]
    pub info: Info,
}

impl KmodClient {
    /// Open `/dev/om_mem` strictly read-only if the module is loaded and ABI-compatible.
    pub fn open_if_available() -> Option<Self> {
        let file = File::open(DEVICE_PATH).ok()?;
        let mut info = Info::default();
        let rc = unsafe { libc::ioctl(file.as_raw_fd(), IOC_INFO as _, &mut info) };
        if rc != 0 || info.abi_version != ABI_VERSION {
            return None;
        }
        Some(Self { file, info })
    }

    /// Walk VMAs directly inside the kernel (`maple_tree` on 6.1+, list on 5.10/5.15).
    pub fn maps(&self, pid: i32) -> Option<Vec<Region>> {
        if pid <= 0 {
            return None;
        }
        let mut out = Vec::new();
        let mut buf = vec![RawVma::default(); MAX_MAPS];
        let mut cursor = 0u64;
        for _ in 0..16 {
            let mut req = MapsReq {
                pid: pid as u32,
                max_entries: MAX_MAPS as u32,
                start_addr: cursor,
                out_vmas: buf.as_mut_ptr() as u64,
                out_count: 0,
                truncated: 0,
            };
            let rc = unsafe { libc::ioctl(self.file.as_raw_fd(), IOC_MAPS as _, &mut req) };
            if rc != 0 {
                return None;
            }
            let count = (req.out_count as usize).min(MAX_MAPS);
            for raw in &buf[..count] {
                if raw.end <= raw.start {
                    continue;
                }
                let nul = raw.path.iter().position(|&b| b == 0).unwrap_or(PATH_MAX);
                let path = String::from_utf8_lossy(&raw.path[..nul]).to_string();
                out.push(Region {
                    start: raw.start,
                    end: raw.end,
                    read: (raw.perms & VMA_READ) != 0,
                    write: (raw.perms & VMA_WRITE) != 0,
                    exec: (raw.perms & VMA_EXEC) != 0,
                    private: (raw.perms & VMA_SHARED) == 0,
                    offset: raw.offset,
                    path,
                });
            }
            if req.truncated == 0 || count == 0 {
                break;
            }
            cursor = buf[count - 1].end;
        }
        Some(out)
    }

    /// Read memory via `OM_MEM_IOC_READ` (handles chunking if `dst.len() > MAX_READ`).
    pub fn read_at(&self, pid: i32, addr: u64, dst: &mut [u8]) -> Option<usize> {
        if pid <= 0 {
            return None;
        }
        let mut total = 0usize;
        while total < dst.len() {
            let chunk = (dst.len() - total).min(MAX_READ);
            let mut req = ReadReq {
                pid: pid as u32,
                len: chunk as u32,
                addr: addr.wrapping_add(total as u64),
                out_buf: dst[total..].as_mut_ptr() as u64,
                out_read: 0,
            };
            let rc = unsafe { libc::ioctl(self.file.as_raw_fd(), IOC_READ_MEM as _, &mut req) };
            if rc != 0 {
                return if total > 0 { Some(total) } else { None };
            }
            let got = (req.out_read as usize).min(chunk);
            total += got;
            if got < chunk {
                break;
            }
        }
        Some(total)
    }

    /// Resolve a pointer chain in a single user<->kernel ioctl transition.
    pub fn chain(&self, pid: i32, base: u64, offsets: &[i64], ptr_size: u32) -> Option<(bool, u64, usize)> {
        if pid <= 0 || offsets.len() > MAX_DEPTH || (ptr_size != 4 && ptr_size != 8) {
            return None;
        }
        let mut raw_offsets = [0u64; MAX_DEPTH];
        for (i, &o) in offsets.iter().enumerate() {
            raw_offsets[i] = o as u64;
        }
        let mut req = ChainReq {
            pid: pid as u32,
            depth: offsets.len() as u32,
            ptr_size,
            reserved: 0,
            base,
            offsets: raw_offsets,
            out_addr: 0,
            out_steps: 0,
            out_ok: 0,
        };
        let rc = unsafe { libc::ioctl(self.file.as_raw_fd(), IOC_CHAIN as _, &mut req) };
        if rc != 0 {
            return None;
        }
        Some((req.out_ok != 0, req.out_addr, req.out_steps as usize))
    }

    /// Zero-copy kernel AOB scan returning only matching virtual addresses.
    pub fn scan(
        &self,
        pid: i32,
        bytes: &[u8],
        mask: &[bool],
        required_perms: u32,
        limit: usize,
    ) -> Option<Vec<u64>> {
        if pid <= 0 || bytes.is_empty() || bytes.len() > MAX_PAT || bytes.len() != mask.len() {
            return None;
        }
        let max_hits = limit.clamp(1, MAX_HITS);
        let mut hits = vec![0u64; max_hits];
        let mut pat_buf = [0u8; MAX_PAT];
        let mut mask_buf = [0u8; MAX_PAT];
        for i in 0..bytes.len() {
            pat_buf[i] = bytes[i];
            mask_buf[i] = if mask[i] { 0xFF } else { 0x00 };
        }
        let mut req = ScanReq {
            pid: pid as u32,
            pat_len: bytes.len() as u32,
            max_hits: max_hits as u32,
            required_perms,
            start_addr: 0,
            end_addr: 0,
            pattern: pat_buf,
            mask: mask_buf,
            out_hits: hits.as_mut_ptr() as u64,
            out_count: 0,
            truncated: 0,
            out_bytes_scanned: 0,
            out_pages_skipped: 0,
        };
        let rc = unsafe { libc::ioctl(self.file.as_raw_fd(), IOC_SCAN as _, &mut req) };
        if rc != 0 {
            return None;
        }
        hits.truncate((req.out_count as usize).min(max_hits));
        Some(hits)
    }

    pub fn procs(&self, limit: usize) -> Option<(Vec<ProcEntry>, bool)> {
        let cap = limit.clamp(1, MAX_PROCS);
        let mut buf = vec![ProcEntry::default(); cap];
        let mut req = ProcsReq {
            max_entries: cap as u32,
            out_count: 0,
            out_procs: buf.as_mut_ptr() as u64,
            truncated: 0,
            reserved: 0,
        };
        let rc = unsafe { libc::ioctl(self.file.as_raw_fd(), IOC_PROCS as _, &mut req) };
        if rc != 0 {
            return None;
        }
        buf.truncate((req.out_count as usize).min(cap));
        Some((buf, req.truncated != 0))
    }

    pub fn threads(&self, pid: i32, limit: usize) -> Option<(Vec<ThreadEntry>, bool)> {
        if pid <= 0 {
            return None;
        }
        let cap = limit.clamp(1, MAX_THREADS);
        let mut buf = vec![ThreadEntry::default(); cap];
        let mut req = ThreadsReq {
            pid: pid as u32,
            max_entries: cap as u32,
            out_threads: buf.as_mut_ptr() as u64,
            out_count: 0,
            truncated: 0,
        };
        let rc = unsafe { libc::ioctl(self.file.as_raw_fd(), IOC_THREADS as _, &mut req) };
        if rc != 0 {
            return None;
        }
        buf.truncate((req.out_count as usize).min(cap));
        Some((buf, req.truncated != 0))
    }

    pub fn fds(&self, pid: i32, limit: usize) -> Option<(Vec<FdEntry>, bool)> {
        if pid <= 0 {
            return None;
        }
        let cap = limit.clamp(1, MAX_FDS);
        let mut out = Vec::new();
        let mut buf = vec![FdEntry::default(); cap.min(512)];
        let mut cursor = 0u32;
        let mut truncated = false;
        while out.len() < cap {
            let want = (cap - out.len()).min(buf.len()) as u32;
            let mut req = FdsReq {
                pid: pid as u32,
                max_entries: want,
                start_fd: cursor,
                out_count: 0,
                out_fds: buf.as_mut_ptr() as u64,
                truncated: 0,
                reserved: 0,
            };
            let rc = unsafe { libc::ioctl(self.file.as_raw_fd(), IOC_FDS as _, &mut req) };
            if rc != 0 {
                return if out.is_empty() { None } else { Some((out, true)) };
            }
            let got = (req.out_count as usize).min(want as usize);
            if got == 0 {
                break;
            }
            out.extend_from_slice(&buf[..got]);
            cursor = buf[got - 1].fd.saturating_add(1);
            truncated = req.truncated != 0;
            if !truncated {
                break;
            }
        }
        Some((out, truncated))
    }

    pub fn proc_info(&self, pid: i32) -> Option<ProcInfo> {
        if pid <= 0 {
            return None;
        }
        let mut info = ProcInfo {
            pid: pid as u32,
            ..ProcInfo::default()
        };
        let rc = unsafe { libc::ioctl(self.file.as_raw_fd(), IOC_PROC_INFO as _, &mut info) };
        if rc != 0 {
            return None;
        }
        Some(info)
    }

    pub fn sysinfo(&self) -> Option<SysInfo> {
        let mut info = SysInfo::default();
        let rc = unsafe { libc::ioctl(self.file.as_raw_fd(), IOC_SYSINFO as _, &mut info) };
        if rc != 0 {
            return None;
        }
        Some(info)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uapi_struct_sizes_match_c_header() {
        assert_eq!(size_of::<Info>(), 40);
        assert_eq!(size_of::<RawVma>(), 224);
        assert_eq!(size_of::<MapsReq>(), 32);
        assert_eq!(size_of::<ReadReq>(), 32);
        assert_eq!(size_of::<ChainReq>(), 296);
        assert_eq!(size_of::<ScanReq>(), 576);
        assert_eq!(size_of::<ProcEntry>(), 88);
        assert_eq!(size_of::<ProcsReq>(), 24);
        assert_eq!(size_of::<ThreadEntry>(), 56);
        assert_eq!(size_of::<ThreadsReq>(), 24);
        assert_eq!(size_of::<FdEntry>(), 224);
        assert_eq!(size_of::<FdsReq>(), 32);
        assert_eq!(size_of::<ProcInfo>(), 192);
        assert_eq!(size_of::<SysInfo>(), 200);
    }

    #[test]
    fn ioctl_numbers_encode_expected_magic_and_direction() {
        assert_eq!(IOC_INFO, 0x8028_4f01);
        assert_eq!(IOC_MAPS, 0xc020_4f02);
        assert_eq!(IOC_READ_MEM, 0xc020_4f03);
        assert_eq!(IOC_CHAIN, 0xc128_4f04);
        assert_eq!(IOC_SCAN, 0xc240_4f05);
        assert_eq!(IOC_PROCS, 0xc018_4f06);
        assert_eq!(IOC_THREADS, 0xc018_4f07);
        assert_eq!(IOC_FDS, 0xc020_4f08);
        assert_eq!(IOC_PROC_INFO, 0xc0c0_4f09);
        assert_eq!(IOC_SYSINFO, 0x80c8_4f0a);
    }
}
