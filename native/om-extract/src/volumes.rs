//! Split archives: the volumes on disk are read as one file, without joining them first.
//!
//! * `name.7z.001`, `.002`, … (7-Zip, also `.om.001`, `.zip.001`, `.tar.gz.001`): the plain bytes
//!   cut in pieces.
//! * `name.z01`, `.z02`, …, `name.zip` (Info-ZIP, WinZip, WinRAR): offsets are counted inside
//!   each volume, so the central directory is rewritten in memory with offsets over the whole.
//!
//! The same rules are in SplitVolumes.kt, for the formats that libarchive reads.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// More volumes than this is not an archive, it is a folder with numbered files.
const MAX_VOLUMES: usize = 10_000;
/// A central directory above this is not read (as many as 2 million entries fit).
const MAX_CENTRAL: u64 = 256 * 1024 * 1024;

const U32_MAX: u64 = 0xFFFF_FFFF;

/// The volumes of the archive `path` is part of, in reading order; `true` for .z01 volumes.
/// Just `path` when it is not split.
pub fn volumes_of(path: &Path) -> (Vec<PathBuf>, bool) {
    let single = (vec![path.to_path_buf()], false);
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return single };
    let Some((stem, ext)) = name.rsplit_once('.') else { return single };
    let lower = ext.to_ascii_lowercase();
    if ext.len() >= 3 && ext.bytes().all(|b| b.is_ascii_digit()) {
        let volume = |i: usize, width: usize| path.with_file_name(format!("{stem}.{i:0width$}"));
        // ".1000" comes after ".999": it does not tell how many digits the first one has.
        let shortest = if ext.starts_with('0') { ext.len() } else { 3 };
        let width = (shortest..=ext.len()).rev().find(|&w| volume(1, w).is_file()).unwrap_or(3);
        let files: Vec<_> = (1..=MAX_VOLUMES).map(|i| volume(i, width)).take_while(|f| f.is_file()).collect();
        return if files.is_empty() { single } else { (files, false) };
    }
    let is_z_volume = lower.len() >= 3 && lower.starts_with('z') && lower[1..].bytes().all(|b| b.is_ascii_digit());
    if lower == "zip" || is_z_volume {
        let find = |ext: String| {
            [ext.clone(), ext.to_uppercase()].into_iter().map(|e| path.with_file_name(format!("{stem}.{e}"))).find(|f| f.is_file())
        };
        let mut files = Vec::new();
        for i in 1..=MAX_VOLUMES {
            match find(format!("z{i:02}")) {
                Some(f) => files.push(f),
                None => break,
            }
        }
        let last = if lower == "zip" { Some(path.to_path_buf()) } else { find("zip".into()) };
        if let (false, Some(last)) = (files.is_empty(), last) {
            files.push(last);
            return (files, true);
        }
    }
    single
}

struct Volume {
    file: File,
    start: u64,
    len: u64,
}

struct Shared {
    volumes: Vec<Volume>,
    /// Bytes that replace everything from this offset on (the rewritten central directory).
    tail: Option<(u64, Vec<u8>)>,
    len: u64,
}

impl Shared {
    fn read_at(&self, buf: &mut [u8], pos: u64) -> io::Result<usize> {
        if pos >= self.len || buf.is_empty() {
            return Ok(0);
        }
        let mut end = self.len;
        if let Some((start, tail)) = &self.tail {
            if pos >= *start {
                let from = (pos - start) as usize;
                let n = buf.len().min(tail.len() - from);
                buf[..n].copy_from_slice(&tail[from..from + n]);
                return Ok(n);
            }
            end = *start;
        }
        // The last volume that starts at or before pos.
        let i = self.volumes.partition_point(|v| v.start <= pos) - 1;
        let v = &self.volumes[i];
        let n = (buf.len() as u64).min(v.start + v.len - pos).min(end - pos) as usize;
        let read = v.file.read_at(&mut buf[..n], pos - v.start)?;
        if read == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "a volume got shorter"));
        }
        Ok(read)
    }

    fn read_exact_at(&self, buf: &mut [u8], pos: u64) -> io::Result<()> {
        let mut done = 0;
        while done < buf.len() {
            match self.read_at(&mut buf[done..], pos + done as u64)? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                n => done += n,
            }
        }
        Ok(())
    }
}

/// One archive, whatever the number of files it is in. Reads with pread: clones share the
/// descriptors but each keeps its own position, so workers never contend for a seek + read.
#[derive(Clone)]
pub struct VolumeReader {
    shared: Arc<Shared>,
    pos: u64,
}

impl VolumeReader {
    pub fn open(path: &Path) -> io::Result<Self> {
        let (paths, zip_disks) = volumes_of(path);
        let mut volumes = Vec::with_capacity(paths.len());
        let mut len = 0;
        for p in &paths {
            let file = File::open(p)?;
            let size = file.metadata()?.len();
            // An empty volume has no byte to be found by.
            if size > 0 {
                volumes.push(Volume { file, start: len, len: size });
                len += size;
            } else if zip_disks {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "an empty volume"));
            }
        }
        let mut shared = Shared { volumes, tail: None, len };
        if zip_disks {
            let (start, tail) = join_zip_disks(&shared)?;
            shared.len = start + tail.len() as u64;
            shared.tail = Some((start, tail));
        }
        Ok(VolumeReader { shared: Arc::new(shared), pos: 0 })
    }

    pub fn len(&self) -> u64 {
        self.shared.len
    }

    pub fn is_empty(&self) -> bool {
        self.shared.len == 0
    }

    pub fn read_exact_at(&self, buf: &mut [u8], pos: u64) -> io::Result<()> {
        self.shared.read_exact_at(buf, pos)
    }
}

impl Read for VolumeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.shared.read_at(buf, self.pos)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for VolumeReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let next = match to {
            SeekFrom::Start(p) => p as i128,
            SeekFrom::End(d) => self.shared.len as i128 + d as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
        };
        if next < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before start"));
        }
        self.pos = next as u64;
        Ok(self.pos)
    }
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("split zip: {what}"))
}

fn u16_at(b: &[u8], i: usize) -> u64 {
    u16::from_le_bytes([b[i], b[i + 1]]) as u64
}

fn u32_at(b: &[u8], i: usize) -> u64 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as u64
}

fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}

/// Where the central directory starts, and a new one (with its end records) that says where each
/// entry is counting from the first byte of the first volume, as in a ZIP that was never split.
fn join_zip_disks(shared: &Shared) -> io::Result<(u64, Vec<u8>)> {
    let absolute = |disk: u64, offset: u64| -> io::Result<u64> {
        let v = shared.volumes.get(disk as usize).ok_or_else(|| bad("a volume is missing"))?;
        v.start.checked_add(offset).filter(|&p| p < shared.len).ok_or_else(|| bad("offset out of the volumes"))
    };
    let tail_len = shared.len.min(22 + 0xFFFF);
    let mut tail = vec![0u8; tail_len as usize];
    shared.read_exact_at(&mut tail, shared.len - tail_len)?;
    let end = (0..=tail.len().saturating_sub(22))
        .rev()
        .find(|&i| tail.len() >= 22 && tail[i..].starts_with(b"PK\x05\x06"))
        .ok_or_else(|| bad("no end record (the last volume is missing?)"))?;
    let eocd = &tail[end..];
    let mut disks = u16_at(eocd, 4) + 1;
    let (mut cd_disk, mut entries, mut cd_size, mut cd_offset) =
        (u16_at(eocd, 6), u16_at(eocd, 10), u32_at(eocd, 12), u32_at(eocd, 16));
    if end >= 20 && tail[end - 20..].starts_with(b"PK\x06\x07") {
        let locator = &tail[end - 20..end];
        let mut record = [0u8; 56];
        shared.read_exact_at(&mut record, absolute(u32_at(locator, 4), u64_at(locator, 8))?)?;
        if !record.starts_with(b"PK\x06\x06") {
            return Err(bad("damaged ZIP64 record"));
        }
        disks = u32_at(&record, 16) + 1;
        cd_disk = u32_at(&record, 20);
        entries = u64_at(&record, 32);
        cd_size = u64_at(&record, 40);
        cd_offset = u64_at(&record, 48);
    }
    if disks != shared.volumes.len() as u64 {
        return Err(bad(&format!("it has {disks} volumes, {} found", shared.volumes.len())));
    }
    if cd_size > MAX_CENTRAL {
        return Err(bad("central directory too large"));
    }
    let start = if entries == 0 { shared.len - tail_len + end as u64 } else { absolute(cd_disk, cd_offset)? };
    if cd_size > shared.len - start {
        return Err(bad("damaged central directory"));
    }
    let mut central = vec![0u8; if entries == 0 { 0 } else { cd_size as usize }];
    shared.read_exact_at(&mut central, start)?;

    let mut out = Vec::with_capacity(central.len() + 98);
    let mut at = 0;
    for _ in 0..entries {
        let record = central.get(at..).filter(|r| r.len() >= 46 && r.starts_with(b"PK\x01\x02")).ok_or_else(|| bad("damaged entry"))?;
        let (name, extra, comment) = (u16_at(record, 28) as usize, u16_at(record, 30) as usize, u16_at(record, 32) as usize);
        let record = record.get(..46 + name + extra + comment).ok_or_else(|| bad("damaged entry"))?;
        at += record.len();
        let extra = &record[46 + name..46 + name + extra];
        let (packed, size) = (u32_at(record, 20), u32_at(record, 24));
        let (mut disk, mut offset) = (u16_at(record, 34), u32_at(record, 42));
        let mut wide = Vec::new();
        let mut others = Vec::with_capacity(extra.len());
        let mut e = 0;
        while e + 4 <= extra.len() {
            let len = u16_at(extra, e + 2) as usize;
            let Some(field) = extra.get(e..e + 4 + len) else { break };
            e += field.len();
            if u16_at(field, 0) != 1 {
                others.extend_from_slice(field);
                continue;
            }
            // ZIP64: only the values that did not fit, in this order.
            let mut p = 4;
            for value in [size, packed] {
                if value == U32_MAX {
                    wide.extend_from_slice(field.get(p..p + 8).ok_or_else(|| bad("damaged ZIP64 field"))?);
                    p += 8;
                }
            }
            if offset == U32_MAX {
                offset = u64_at(field.get(p..p + 8).ok_or_else(|| bad("damaged ZIP64 field"))?, 0);
                p += 8;
            }
            if disk == 0xFFFF {
                disk = u32_at(field.get(p..p + 4).ok_or_else(|| bad("damaged ZIP64 field"))?, 0);
            }
        }
        let position = absolute(disk, offset)?;
        if position >= U32_MAX {
            wide.extend_from_slice(&position.to_le_bytes());
        }
        let mut new_extra = Vec::with_capacity(others.len() + wide.len() + 4);
        if !wide.is_empty() {
            new_extra.extend_from_slice(&1u16.to_le_bytes());
            new_extra.extend_from_slice(&(wide.len() as u16).to_le_bytes());
            new_extra.extend_from_slice(&wide);
        }
        new_extra.extend_from_slice(&others);
        let extra_len = u16::try_from(new_extra.len()).map_err(|_| bad("extra field too long"))?;
        let mut head = record[..46].to_vec();
        head[30..32].copy_from_slice(&extra_len.to_le_bytes());
        head[34..36].fill(0);
        head[42..46].copy_from_slice(&(position.min(U32_MAX) as u32).to_le_bytes());
        out.extend_from_slice(&head);
        out.extend_from_slice(&record[46..46 + name]);
        out.extend_from_slice(&new_extra);
        out.extend_from_slice(&record[record.len() - comment..]);
    }
    let size = out.len() as u64;
    if entries >= 0xFFFF || size >= U32_MAX || start >= U32_MAX {
        out.extend_from_slice(b"PK\x06\x06");
        out.extend_from_slice(&44u64.to_le_bytes());
        out.extend_from_slice(&[45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        for value in [entries, entries, size, start] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(b"PK\x06\x07\0\0\0\0");
        out.extend_from_slice(&(start + size).to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
    }
    out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    let count = (entries.min(0xFFFF) as u16).to_le_bytes();
    out.extend_from_slice(&count);
    out.extend_from_slice(&count);
    out.extend_from_slice(&(size.min(U32_MAX) as u32).to_le_bytes());
    out.extend_from_slice(&(start.min(U32_MAX) as u32).to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    Ok((start, out))
}
