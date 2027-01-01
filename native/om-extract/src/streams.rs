//! tar and compressed tar, streamed: the archive is read once with a 512 KB read-ahead and each
//! entry copied through a 256 KB buffer; nothing is held whole in memory.

use crate::safe::{self, DirCache};
use crate::volumes::VolumeReader;
use crate::{read_error, run_workers, write_error, Ctx, ExtractError, Format, Progress, BUF_SIZE, STREAM_BUF_SIZE};
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};

/// Counts the archive bytes consumed: the visible progress of a stream whose unpacked size is
/// unknown.
struct Counting<'a, R> {
    inner: R,
    counter: &'a AtomicU64,
}

impl<R: Read> Read for Counting<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.counter.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// The decompressor for `format` over `inner` (the tar bytes come out).
pub fn decoder<'a>(format: Format, inner: Box<dyn Read + Send + 'a>) -> io::Result<Box<dyn Read + Send + 'a>> {
    Ok(match format {
        Format::Tar => inner,
        Format::TarGz => Box::new(flate2::read::MultiGzDecoder::new(inner)),
        Format::TarBz2 => Box::new(bzip2::read::MultiBzDecoder::new(inner)),
        Format::TarXz => Box::new(lzma_rust2::XzReader::new(inner, true)),
        Format::TarZst => Box::new(
            ruzstd::decoding::StreamingDecoder::new(inner)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?,
        ),
        Format::Zip | Format::SevenZ | Format::Mdx | Format::Mdd => {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a stream format"))
        }
    })
}

/// gzip keeps the unpacked size (mod 4 GB) in its last 4 bytes: a better estimate for the
/// free space check than the archive size.
fn gzip_size_hint(file: &VolumeReader) -> u64 {
    let len = file.len();
    let mut b = [0u8; 4];
    if len < 18 || file.read_exact_at(&mut b, len - 4).is_err() {
        return len;
    }
    plausible_tar_size(u32::from_le_bytes(b), len)
}

/// The size of a tar from the trailer of its `len` bytes long gzip, or `len` when those bytes
/// cannot be one (cut or padded file): a tar is made of 512-byte blocks, and so is its size
/// mod 4 GB, and deflate never packs better than 1032:1.
fn plausible_tar_size(trailer: u32, len: u64) -> u64 {
    let size = trailer as u64;
    if size % 512 == 0 && size <= len.saturating_mul(1032) { size.max(len) } else { len }
}

pub fn extract_tar(format: Format, src: &Path, ctx: &Ctx, on_tick: &mut dyn FnMut(&Progress) -> bool) -> Result<(), ExtractError> {
    let file = VolumeReader::open(src).map_err(read_error)?;
    let len = file.len();
    ctx.progress.total_bytes.store(len, Ordering::Relaxed);
    // The unpacked size is unknown before reading: plain tar is its own size, gzip says it,
    // the others are at least as big as the archive.
    let estimate = match format {
        Format::TarGz => gzip_size_hint(&file),
        _ => len,
    };
    ctx.check_space(estimate)?;
    ctx.make_dest()?;

    let counting = Counting { inner: BufReader::with_capacity(STREAM_BUF_SIZE, file), counter: &ctx.progress.bytes_done };
    let reader = decoder(format, Box::new(counting)).map_err(read_error)?;
    let reader = Mutex::new(Some(BufReader::with_capacity(BUF_SIZE, reader)));
    run_workers(
        1,
        ctx,
        |_| {
            let reader = reader.lock().unwrap_or_else(|p| p.into_inner()).take().expect("one worker");
            unpack(reader, ctx)
        },
        on_tick,
    );
    Ok(())
}

fn unpack(reader: impl Read, ctx: &Ctx) -> Result<(), ExtractError> {
    let mut archive = tar::Archive::new(reader);
    let mut dirs = DirCache::new(ctx.dest);
    let mut links: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut hard_links: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut buf = vec![0u8; BUF_SIZE];
    for entry in archive.entries().map_err(read_error)? {
        if ctx.stopped() {
            return Err(ctx.stop_error());
        }
        let mut entry = entry.map_err(read_error)?;
        // The app's extractor tells the encoding (GBK…) from all the names (#50). What came out
        // before this one is deleted with the destination.
        if std::str::from_utf8(&entry.path_bytes()).is_err() {
            return Err(ExtractError::Unsupported("names not in UTF-8".into()));
        }
        let rel = match safe::sanitize(&entry.path_bytes()) {
            Some(r) => r,
            None => {
                ctx.skip_unsafe();
                continue;
            }
        };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            if !dirs.ensure(&rel).map_err(write_error)? {
                ctx.skip_unsafe();
            }
            continue;
        }
        if kind.is_symlink() {
            let target = entry.link_name_bytes().map(|t| t.into_owned()).unwrap_or_default();
            links.push((rel, target));
            continue;
        }
        if kind.is_hard_link() {
            match entry.link_name_bytes().and_then(|t| safe::sanitize(&t)) {
                Some(t) if !t.as_os_str().is_empty() => hard_links.push((rel, t)),
                _ => ctx.skip_unsafe(),
            }
            continue;
        }
        if !(kind.is_file() || kind.is_contiguous()) {
            // Devices, FIFOs, sockets: never created.
            ctx.skip_conflict();
            continue;
        }
        if !dirs.ensure_parent(&rel).map_err(write_error)? {
            ctx.skip_unsafe();
            continue;
        }
        if dirs.contains(&rel) {
            ctx.skip_conflict();
            continue;
        }
        let path = ctx.dest.join(&rel);
        let mut out = match safe::create_file(&path) {
            Ok(f) => f,
            Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
                ctx.skip_unsafe();
                continue;
            }
            Err(e) if e.raw_os_error() == Some(libc::EISDIR) => {
                ctx.skip_conflict();
                continue;
            }
            Err(e) => return Err(write_error(e)),
        };
        if let Err(e) = ctx.copy(&mut entry, &mut out, &mut buf, false) {
            drop(out);
            let _ = fs::remove_file(&path);
            return Err(e);
        }
        let mode = entry.header().mode().ok();
        let mtime = entry.header().mtime().ok().map(|s| UNIX_EPOCH + Duration::from_secs(s));
        ctx.finish_file(&out, mode, mtime);
    }
    ctx.counts.dirs.store(dirs.created, Ordering::Relaxed);

    // Hard links point at a file of this archive: linked when the storage allows it, copied
    // otherwise (FUSE storage has no hard links).
    for (rel, target_rel) in hard_links {
        let target = ctx.dest.join(&target_rel);
        match fs::symlink_metadata(&target) {
            Ok(m) if m.file_type().is_file() => {}
            _ => {
                ctx.skip_unsafe();
                continue;
            }
        }
        if !dirs.ensure_parent(&rel).map_err(write_error)? {
            ctx.skip_unsafe();
            continue;
        }
        let path = ctx.dest.join(&rel);
        if fs::symlink_metadata(&path).is_ok() {
            ctx.skip_conflict();
            continue;
        }
        if fs::hard_link(&target, &path).is_err() {
            let mut from = File::open(&target).map_err(ExtractError::Io)?;
            let mut out = safe::create_file(&path).map_err(write_error)?;
            ctx.copy(&mut from, &mut out, &mut buf, false)?;
        }
        ctx.counts.files.fetch_add(1, Ordering::Relaxed);
        ctx.progress.files_done.fetch_add(1, Ordering::Relaxed);
    }
    ctx.make_links(&mut dirs, links)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gzip_trailer_is_believed_only_when_it_can_be_true() {
        // 1 MB that unpacks to 20 MB, and the best ratio deflate has.
        assert_eq!(plausible_tar_size(20 << 20, 1 << 20), 20 << 20);
        assert_eq!(plausible_tar_size(1032 << 20, 1 << 20), 1032 << 20);
        // Bytes of a cut file: not whole blocks, or beyond any ratio.
        assert_eq!(plausible_tar_size(0xAB4A_7013, 5 << 20), 5 << 20);
        assert_eq!(plausible_tar_size(0xF000_0000, 1 << 20), 1 << 20);
        // Past 4 GB the size has wrapped: never less than the archive itself.
        assert_eq!(plausible_tar_size(512, 3 << 30), 3 << 30);
        assert_eq!(plausible_tar_size(0xFFFF_FE00, u64::MAX), u64::MAX);
    }
}
