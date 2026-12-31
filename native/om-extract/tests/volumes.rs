mod common;

use common::*;
use omextract::volumes::volumes_of;
use omextract::{ExtractError, Format, Options};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

/// name.001, name.002, … of `size` bytes each; returns how many.
fn cut(bytes: &[u8], base: &Path, size: usize) -> usize {
    for (i, part) in bytes.chunks(size).enumerate() {
        fs::write(format!("{}.{:03}", base.display(), i + 1), part).unwrap();
    }
    bytes.chunks(size).len()
}

/// The same ZIP as name.z01, …, name.zip: each entry counts its offset inside its volume.
fn cut_zip(bytes: &[u8], base: &Path, size: usize) -> usize {
    let mut bytes = bytes.to_vec();
    let end = bytes.len() - 22;
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize;
    let u16_at = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
    let disks = bytes.len().div_ceil(size);
    let set = |b: &mut Vec<u8>, disk_at: usize, offset_at: usize| {
        let p = u32_at(b, offset_at);
        b[disk_at..disk_at + 2].copy_from_slice(&((p / size) as u16).to_le_bytes());
        b[offset_at..offset_at + 4].copy_from_slice(&((p % size) as u32).to_le_bytes());
    };
    let mut at = u32_at(&bytes, end + 16);
    for _ in 0..u16_at(&bytes, end + 10) {
        let next = at + 46 + u16_at(&bytes, at + 28) + u16_at(&bytes, at + 30) + u16_at(&bytes, at + 32);
        set(&mut bytes, at + 34, at + 42);
        at = next;
    }
    set(&mut bytes, end + 6, end + 16);
    bytes[end + 4..end + 6].copy_from_slice(&((disks - 1) as u16).to_le_bytes());
    for (i, part) in bytes.chunks(size).enumerate() {
        let ext = if i + 1 == disks { "zip".into() } else { format!("z{:02}", i + 1) };
        fs::write(base.with_extension(ext), part).unwrap();
    }
    disks
}

fn check(src: PathBuf, out: PathBuf, format: Format, files: &[(&str, Vec<u8>)], password: Option<&str>) {
    let opts = Options { password: password.map(Into::into), ..Default::default() };
    let r = run(&src, &out, &opts).unwrap_or_else(|e| panic!("{}: {}", src.display(), e.message()));
    assert_eq!(r.format, Some(format));
    for (name, data) in files {
        assert_eq!(&fs::read(out.join(name)).unwrap(), data, "{name} of {}", src.display());
    }
    assert_eq!(tree(&out).len(), files.len());
}

fn sample() -> Vec<(&'static str, Vec<u8>)> {
    vec![("a/one.bin", noise(70_000, 1)), ("a/b/two.txt", b"two".to_vec()), ("three.bin", noise(200_000, 3)), ("empty", vec![])]
}

#[test]
fn numbered_volumes_of_every_format() {
    let dir = tmp("vol-num");
    let files = sample();
    make_zip(&dir.join("w.zip"), &ZipSpec { files: files.clone(), ..ZipSpec::new() });
    let mut sz = sevenz_rust2::ArchiveWriter::create(dir.join("w.7z")).unwrap();
    for (name, data) in &files {
        sz.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(&data[..])).unwrap();
    }
    sz.finish().unwrap();
    fs::copy(dir.join("w.7z"), dir.join("w.om")).unwrap();
    let entries: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (*n, &d[..])).collect();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&tar_bytes(&entries, &[])).unwrap();
    fs::write(dir.join("w.tar.gz"), gz.finish().unwrap()).unwrap();
    for (name, format) in [("w.zip", Format::Zip), ("w.7z", Format::SevenZ), ("w.om", Format::SevenZ), ("w.tar.gz", Format::TarGz)] {
        let bytes = fs::read(dir.join(name)).unwrap();
        // Tiny first (a header across volumes), then the usual, then one that holds it all.
        for size in [997, 65_536, bytes.len() + 1] {
            let base = dir.join(format!("{size}-{name}"));
            let count = cut(&bytes, &base, size);
            // Any volume opens the set, not only the first.
            let mut opened = vec![1, count.div_ceil(2), count];
            opened.dedup();
            for i in opened {
                let src = PathBuf::from(format!("{}.{i:03}", base.display()));
                check(src, dir.join(format!("out-{size}-{i}-{name}")), format, &files, None);
            }
        }
    }
}

#[test]
fn zip_disks_with_and_without_password() {
    let dir = tmp("vol-z01");
    let files = sample();
    for password in [None, Some("clave ñ")] {
        make_zip(&dir.join("w"), &ZipSpec { files: files.clone(), password, ..ZipSpec::new() });
        let bytes = fs::read(dir.join("w")).unwrap();
        for size in [1_000, 65_536] {
            let base = dir.join(format!("s{size}{}", password.is_some()));
            let disks = cut_zip(&bytes, &base, size);
            assert!(disks > 2);
            for ext in ["zip", "z01", "z02"] {
                check(base.with_extension(ext), dir.join(format!("out{size}{ext}{}", password.is_some())), Format::Zip, &files, password);
            }
        }
    }
}

#[test]
fn a_missing_volume_is_an_error_and_leaves_nothing() {
    let dir = tmp("vol-missing");
    make_zip(&dir.join("w"), &ZipSpec { files: sample(), ..ZipSpec::new() });
    let bytes = fs::read(dir.join("w")).unwrap();
    cut_zip(&bytes, &dir.join("s"), 60_000);
    fs::remove_file(dir.join("s.z02")).unwrap();
    let e = run(&dir.join("s.zip"), &dir.join("out"), &Options::default()).unwrap_err();
    assert!(matches!(e, ExtractError::Corrupt(_)), "{}", e.message());
    cut(&bytes, &dir.join("n.zip"), 60_000);
    fs::remove_file(dir.join("n.zip.003")).unwrap();
    assert!(run(&dir.join("n.zip.001"), &dir.join("out"), &Options::default()).is_err());
    assert!(!dir.join("out").exists());
}

#[test]
fn files_that_only_look_like_volumes() {
    let dir = tmp("vol-names");
    for n in ["a.zip", "a.7z", "b.001", "b.002", "b.004", "c.Z01", "c.ZIP", "d.z01", "e.zip2", "f"] {
        fs::write(dir.join(n), n).unwrap();
    }
    let names = |n: &str| -> (Vec<String>, bool) {
        let (v, z) = volumes_of(&dir.join(n));
        (v.iter().map(|p| p.file_name().unwrap().to_str().unwrap().to_string()).collect(), z)
    };
    assert_eq!(names("a.zip"), (vec!["a.zip".into()], false));
    assert_eq!(names("a.7z"), (vec!["a.7z".into()], false));
    assert_eq!(names("b.002"), (vec!["b.001".into(), "b.002".into()], false));
    assert_eq!(names("c.ZIP"), (vec!["c.Z01".into(), "c.ZIP".into()], true));
    assert_eq!(names("c.Z01"), (vec!["c.Z01".into(), "c.ZIP".into()], true));
    assert_eq!(names("d.z01"), (vec!["d.z01".into()], false));
    assert_eq!(names("f"), (vec!["f".into()], false));
    for i in 1..=1001 {
        fs::write(dir.join(format!("g.7z.{i:03}")), "g").unwrap();
    }
    for n in ["g.7z.001", "g.7z.1000"] {
        assert_eq!(names(n).0.len(), 1001, "{n}");
    }
}

/// An entry that starts after the first 4 GB of the set, but near the start of its volume.
#[test]
fn zip_disks_over_4_gb() {
    let dir = tmp("vol-4g");
    let data = b"after four gigabytes";
    let mut last = Vec::new();
    let crc = { let mut c = flate2::Crc::new(); c.update(data); c.sum() };
    let sizes = |out: &mut Vec<u8>| {
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    };
    last.extend_from_slice(b"PK\x03\x04\x14\0\0\0\0\0\0\0\x21\0");
    sizes(&mut last);
    last.extend_from_slice(&[5, 0, 0, 0]);
    last.extend_from_slice(b"f.txt");
    last.extend_from_slice(data);
    let cd = last.len() as u32;
    last.extend_from_slice(b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\x21\0");
    sizes(&mut last);
    last.extend_from_slice(&[5, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    last.extend_from_slice(b"f.txt");
    let size = last.len() as u32 - cd;
    last.extend_from_slice(b"PK\x05\x06\x01\0\x01\0\x01\0\x01\0");
    last.extend_from_slice(&size.to_le_bytes());
    last.extend_from_slice(&cd.to_le_bytes());
    last.extend_from_slice(&[0, 0]);
    // Sparse: it takes no space on the disk.
    let first = File::create(dir.join("s.z01")).unwrap();
    first.write_all_at(b"PK\x07\x08", 0).unwrap();
    first.set_len(4_400_000_000).unwrap();
    fs::write(dir.join("s.zip"), last).unwrap();
    check(dir.join("s.zip"), dir.join("out"), Format::Zip, &[("f.txt", data.to_vec())], None);
}
