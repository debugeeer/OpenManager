use std::fmt::Write;

pub const OPEN: u32 = 1;
pub const UNLINK: u32 = 2;
pub const RMDIR: u32 = 3;
pub const MKDIR: u32 = 4;
pub const RENAME: u32 = 5;
pub const CHMOD: u32 = 6;
pub const CONNECT: u32 = 7;
pub const SENDTO: u32 = 8;
pub const BIND: u32 = 9;
pub const CRED: u32 = 10;
pub const EXEC: u32 = 11;
pub const FORK: u32 = 12;
pub const EXIT: u32 = 13;
/// The first message of TLS, in a send and in a write. For who reads the events both are the same.
pub const TLS_SNI: u32 = 14;
pub const TLS_SNI_WRITE: u32 = 15;

/// The same as in om.bpf.c. Those with one text arrive without the last one. Of the first message
/// of TLS only the name that it asks for is kept, in `raw`: the message itself goes no further.
#[derive(Clone)]
pub struct Event {
    pub ns: u64,
    pub pid: u32,
    pub tid: u32,
    pub uid: u32,
    pub kind: u32,
    pub a: u64,
    pub b: u64,
    pub comm: String,
    pub raw: Vec<u8>,
    pub text2: String,
}

fn text(b: &[u8]) -> String {
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

impl Event {
    pub fn parse(b: &[u8]) -> Option<Event> {
        let u32_at = |i: usize| Some(u32::from_ne_bytes(b.get(i..i + 4)?.try_into().ok()?));
        let u64_at = |i: usize| Some(u64::from_ne_bytes(b.get(i..i + 8)?.try_into().ok()?));
        let kind = u32_at(20)?;
        let a = u64_at(24)?;
        let mut raw = b.get(56..312)?.to_vec();
        if kind == TLS_SNI || kind == TLS_SNI_WRITE {
            // After `a` there is what was left of another event.
            raw.truncate(usize::try_from(a).ok()?);
            raw = parse_tls_client_hello_sni(&raw)?.into_bytes();
        }
        Some(Event {
            ns: u64_at(0)?,
            pid: u32_at(8)?,
            tid: u32_at(12)?,
            uid: u32_at(16)?,
            kind,
            a,
            b: u64_at(32)?,
            comm: text(b.get(40..56)?),
            raw,
            // The perf buffer rounds sizes up, so only a rename is known to have a second text.
            text2: if kind == RENAME { b.get(312..568).map(text).unwrap_or_default() } else { String::new() },
        })
    }

    pub fn path(&self) -> String {
        text(&self.raw)
    }

    /// (family, address, port) of a connect, sendto or bind.
    pub fn address(&self) -> Option<(&'static str, String, u16)> {
        let r = &self.raw;
        let port = u16::from_be_bytes([r[2], r[3]]);
        match u16::from_ne_bytes([r[0], r[1]]) {
            2 => Some(("ipv4", std::net::Ipv4Addr::new(r[4], r[5], r[6], r[7]).to_string(), port)),
            10 => {
                let ip: [u8; 16] = r[8..24].try_into().ok()?;
                Some(("ipv6", std::net::Ipv6Addr::from(ip).to_string(), port))
            }
            1 => {
                let len = (self.a as usize).clamp(2, 110);
                let name = &r[2..len];
                Some(("unix", if name.first() == Some(&0) { format!("@{}", text(&name[1..])) } else { text(name) }, 0))
            }
            _ => None,
        }
    }

    pub fn to_json(&self) -> String {
        let mut s = format!(
            "{{\"ns\":{},\"pid\":{},\"tid\":{},\"uid\":{},\"thread\":{},\"kind\":\"{}\"",
            self.ns, self.pid, self.tid, self.uid, quote(&self.comm), name(if self.kind == TLS_SNI_WRITE { TLS_SNI } else { self.kind })
        );
        let _ = match self.kind {
            OPEN => {
                let mode = ["read", "write", "read_write", "path"][(self.a & 3) as usize];
                write!(s, ",\"path\":{},\"mode\":\"{mode}\",\"create\":{}", quote(&self.path()), self.a as i32 & libc::O_CREAT != 0)
            }
            MKDIR | CHMOD => write!(s, ",\"path\":{},\"permissions\":\"{:o}\"", quote(&self.path()), self.a & 0o7777),
            RENAME => write!(s, ",\"path\":{},\"to\":{}", quote(&self.path()), quote(&self.text2)),
            CONNECT | SENDTO | BIND => match self.address() {
                Some((family, address, port)) => write!(s, ",\"family\":\"{family}\",\"address\":{},\"port\":{port}", quote(&address)),
                None => write!(s, ",\"family\":\"{}\"", u16::from_ne_bytes([self.raw[0], self.raw[1]])),
            },
            CRED => write!(s, ",\"to_uid\":{},\"to_euid\":{}", self.a, self.b),
            FORK => write!(s, ",\"child\":{}", self.a),
            EXIT => Ok(()),
            TLS_SNI | TLS_SNI_WRITE => write!(s, ",\"host\":{}", quote(&self.path())),
            _ => write!(s, ",\"path\":{}", quote(&self.path())),
        };
        s.push('}');
        s
    }
}

/// How often an app called a method of another one through Binder.
pub struct Call {
    pub uid: u32,
    pub code: u32,
    pub interface: String,
    pub count: u64,
}

impl Call {
    pub fn parse(key: &[u8; 136], count: u64) -> Call {
        let units: Vec<u16> = key[8..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        Call {
            uid: u32::from_ne_bytes(key[..4].try_into().unwrap()),
            code: u32::from_ne_bytes(key[4..8].try_into().unwrap()),
            interface: String::from_utf16_lossy(&units),
            count,
        }
    }

    pub fn to_json(&self) -> String {
        format!("{{\"kind\":\"binder\",\"uid\":{},\"interface\":{},\"code\":{},\"count\":{}}}", self.uid, quote(&self.interface), self.code, self.count)
    }
}

pub fn name(kind: u32) -> &'static str {
    ["?", "open", "delete", "delete_folder", "create_folder", "rename", "permissions", "connect", "send", "listen", "change_user", "run", "new_process", "exit", "tls_sni", "tls_sni_write"]
        .get(kind as usize)
        .unwrap_or(&"?")
}

/// Goes forward through bytes that anyone may have written. What does not fit is None, never a panic.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let taken = self.0.get(..count)?;
        self.0 = &self.0[count..];
        Some(taken)
    }

    /// A number of 1 to 3 bytes, the biggest first.
    fn number(&mut self, bytes: usize) -> Option<usize> {
        Some(self.take(bytes)?.iter().fold(0, |n, b| n << 8 | *b as usize))
    }

    /// Something with its length before, that has to be whole.
    fn whole(&mut self, bytes: usize) -> Option<&'a [u8]> {
        let count = self.number(bytes)?;
        self.take(count)
    }

    /// The same, but the end may be missing: only the beginning of the message comes from the kernel.
    fn beginning(&mut self, bytes: usize) -> Option<&'a [u8]> {
        let count = self.number(bytes)?;
        self.take(count.min(self.0.len()))
    }
}

/// The server name (RFC 6066) in the ClientHello that `b` begins with. None if it is another thing,
/// has no name, is badly made, or the name is not whole in what came: then nothing of it is told.
pub fn parse_tls_client_hello_sni(b: &[u8]) -> Option<String> {
    let mut record = Reader(b);
    if record.number(1)? != 0x16 || record.number(1)? != 3 || record.number(1)? > 4 {
        return None;
    }
    let mut message = Reader(record.beginning(2)?);
    if message.number(1)? != 1 {
        return None;
    }
    let mut hello = Reader(message.beginning(3)?);
    // Its version, and 32 random bytes.
    if hello.number(1)? != 3 {
        return None;
    }
    hello.take(1 + 32)?;
    let session = hello.whole(1)?;
    let ciphers = hello.whole(2)?;
    let compressions = hello.whole(1)?;
    if session.len() > 32 || ciphers.is_empty() || ciphers.len() % 2 != 0 || compressions.is_empty() {
        return None;
    }
    let mut extensions = Reader(hello.beginning(2)?);
    loop {
        // Also those that mean nothing (GREASE, RFC 8701) have their length.
        let kind = extensions.number(2)?;
        let extension = extensions.whole(2)?;
        if kind == 0 {
            return server_name(extension);
        }
    }
}

fn server_name(extension: &[u8]) -> Option<String> {
    let mut all = Reader(extension);
    let mut names = Reader(all.whole(2)?);
    if !all.0.is_empty() {
        return None;
    }
    while !names.0.is_empty() {
        let kind = names.number(1)?;
        let name = names.whole(2)?;
        if kind == 0 {
            return host(name);
        }
    }
    None
}

/// Only what can be a name of the DNS. An address is not a name, by the RFC.
fn host(name: &[u8]) -> Option<String> {
    let good = |c: &u8| c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_';
    if name.len() > 253 || !name.split(|c| *c == b'.').all(|l| (1..=63).contains(&l.len()) && l.iter().all(good)) {
        return None;
    }
    let name = std::str::from_utf8(name).ok()?.to_ascii_lowercase();
    if name.parse::<std::net::Ipv4Addr>().is_ok() { None } else { Some(name) }
}

/// JSON text. Paths come from the apps, so any character may appear.
pub fn quote(t: &str) -> String {
    let mut s = String::with_capacity(t.len() + 2);
    s.push('"');
    for c in t.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(s, "\\u{:04x}", c as u32);
            }
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: u32, a: u64, texts: [&[u8]; 2]) -> Event {
        let mut b = vec![0u8; 568];
        b[8..12].copy_from_slice(&7u32.to_ne_bytes());
        b[16..20].copy_from_slice(&10123u32.to_ne_bytes());
        b[20..24].copy_from_slice(&kind.to_ne_bytes());
        b[24..32].copy_from_slice(&a.to_ne_bytes());
        b[40..43].copy_from_slice(b"app");
        b[56..56 + texts[0].len()].copy_from_slice(texts[0]);
        b[312..312 + texts[1].len()].copy_from_slice(texts[1]);
        Event::parse(&b).unwrap()
    }

    #[test]
    fn a_hostile_name_stays_one_json_text() {
        let e = event(OPEN, (libc::O_WRONLY | libc::O_CREAT) as u64, [b"/a\"},\n{\"x", b""]);
        assert!(e.to_json().ends_with(",\"path\":\"/a\\\"},\\u000a{\\\"x\",\"mode\":\"write\",\"create\":true}"), "{}", e.to_json());
    }

    #[test]
    fn addresses() {
        assert_eq!(event(CONNECT, 16, [&[2, 0, 1, 187, 1, 2, 3, 4], b""]).address(), Some(("ipv4", "1.2.3.4".into(), 443)));
        assert_eq!(event(CONNECT, 10, [b"\x01\0\0logdw_zzz", b""]).address(), Some(("unix", "@logdw_z".into(), 0)));
        let mut six = vec![10, 0, 0, 53, 0, 0, 0, 0];
        six.extend([0; 15]);
        six.push(1);
        assert_eq!(event(CONNECT, 28, [&six, b""]).address(), Some(("ipv6", "::1".into(), 53)));
        assert_eq!(event(CONNECT, 0, [&[1, 0], b""]).address(), Some(("unix", "".into(), 0)));
    }

    #[test]
    fn only_a_rename_has_two_paths() {
        assert_eq!(event(RENAME, 0, [b"/a", b"/b"]).text2, "/b");
        assert_eq!(event(OPEN, 0, [b"/a", b"left over"]).text2, "");
        assert!(Event::parse(&[0; 100]).is_none());
    }

    /// `value` with its length before, in `bytes` bytes.
    fn sized(bytes: usize, value: &[u8]) -> Vec<u8> {
        [&(value.len() as u32).to_be_bytes()[4 - bytes..], value].concat()
    }

    fn extension(kind: u16, value: &[u8]) -> Vec<u8> {
        [&kind.to_be_bytes()[..], &sized(2, value)].concat()
    }

    fn sni(name: &[u8]) -> Vec<u8> {
        extension(0, &sized(2, &[&[0], &sized(2, name)[..]].concat()))
    }

    fn hello(session: &[u8], extensions: &[Vec<u8>]) -> Vec<u8> {
        let body = [&[3, 3], &[7u8; 32][..], &sized(1, session), &sized(2, &[0x3a, 0x3a, 0x13, 1, 0xc0, 0x2f]), &sized(1, &[0]), &sized(2, &extensions.concat())].concat();
        [&[0x16, 3, 1], &sized(2, &[&[1], &sized(3, &body)[..]].concat())[..]].concat()
    }

    fn name_in(b: &[u8]) -> Option<String> {
        parse_tls_client_hello_sni(b)
    }

    #[test]
    fn tls_1_2_and_1_3_with_a_name() {
        // As openssl s_client -tls1_2 sends it: no session, and the name first.
        let old = hello(&[], &[sni(b"example.com"), extension(10, &[0, 2, 0, 29]), extension(13, &[0, 2, 4, 3])]);
        assert_eq!(name_in(&old).as_deref(), Some("example.com"));
        let new = hello(&[9; 32], &[extension(43, &[2, 3, 4]), extension(51, &[5; 38]), sni(b"Api.Example-1.co_m.UK")]);
        assert_eq!(name_in(&new).as_deref(), Some("api.example-1.co_m.uk"));
    }

    #[test]
    fn grease_and_other_extensions_are_skipped() {
        let h = hello(&[9; 32], &[extension(0x1a1a, &[]), extension(0xeaea, &[0]), extension(23, &[]), extension(16, b"\0\x0c\x02h2\x08http/1.1"), sni(b"a.b"), extension(0x2a2a, &[0])]);
        assert_eq!(name_in(&h).as_deref(), Some("a.b"));
        assert_eq!(name_in(&hello(&[], &[extension(0x1a1a, &[]), extension(23, &[])])), None);
        assert_eq!(name_in(&hello(&[], &[])), None);
        // Another kind of name before the one of the host.
        let two = [&[1u8][..], &sized(2, b"x"), &[0], &sized(2, b"host.net")].concat();
        assert_eq!(name_in(&hello(&[], &[extension(0, &sized(2, &two))])).as_deref(), Some("host.net"));
    }

    #[test]
    fn a_long_hello_of_which_only_the_beginning_comes() {
        let h = hello(&[9; 32], &[sni(b"www.example.org"), extension(51, &[5; 1216])]);
        assert!(h.len() > 1300);
        assert_eq!(name_in(&h[..256]).as_deref(), Some("www.example.org"));
        // The name after what came, or cut by it.
        assert_eq!(name_in(&hello(&[], &[extension(51, &[5; 1216]), sni(b"www.example.org")])[..256]), None);
        let whole = hello(&[], &[sni(b"www.example.org")]);
        for end in 0..whole.len() {
            assert_eq!(name_in(&whole[..end]), None, "{end}");
        }
        assert_eq!(name_in(&whole).as_deref(), Some("www.example.org"));
    }

    #[test]
    fn what_is_not_a_good_hello_says_nothing() {
        for other in [&b""[..], b"\x16", b"\x16\x03\x01", b"GET / HTTP/1.1\r\nHost: example.com\r\n\r\n and more so that it is long", &[0x17, 3, 3, 0, 60], &[0xff; 256], &[0; 256]] {
            assert_eq!(name_in(other), None);
        }
        let good = hello(&[], &[sni(b"example.com")]);
        // Another record, version or message; more session than there can be; half a cipher; no compression.
        for (at, value) in [(0, 0x17), (1, 2), (2, 9), (5, 2), (9, 2), (43, 33), (45, 5), (52, 0)] {
            let mut bad = good.clone();
            bad[at] = value;
            assert_eq!(name_in(&bad), None, "{at}");
        }
        for name in [&b""[..], b".", b"a..b", b"a.com.", b"a b.com", b"a\0b.com", b"a\".com", b"\xc3\xb1.com", b"1.2.3.4", b"[::1]", &[b'a'; 64], &[b"a.".repeat(127), b"a".to_vec()].concat()] {
            assert_eq!(name_in(&hello(&[], &[sni(name)])), None, "{name:?}");
        }
        // Lengths of the name that lie, up and down.
        let entry = |list: u16, name: u16| [&list.to_be_bytes()[..], &[0], &name.to_be_bytes(), b"example.com"].concat();
        assert_eq!(name_in(&hello(&[], &[extension(0, &entry(14, 11))])).as_deref(), Some("example.com"));
        for (list, name) in [(13, 11), (15, 11), (14, 12), (14, 0xffff), (0xffff, 11), (0, 11)] {
            assert_eq!(name_in(&hello(&[], &[extension(0, &entry(list, name))])), None, "{list} {name}");
        }
    }

    #[test]
    fn no_bytes_make_it_panic() {
        let good = hello(&[9; 32], &[extension(0x1a1a, &[]), sni(b"example.com"), extension(43, &[2, 3, 4])]);
        for at in 0..good.len() {
            for value in 0..=255 {
                let mut b = good.clone();
                b[at] = value;
                if let Some(name) = name_in(&b) {
                    assert!(name.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c)), "{name}");
                }
            }
        }
        let mut seed = 1u32;
        for len in 0..3000 {
            let b: Vec<u8> = (0..len % 257).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 24) as u8 }).collect();
            name_in(&b);
            name_in(&[&good[..len % good.len()], &b].concat());
        }
    }

    #[test]
    fn only_the_name_of_a_hello_is_kept() {
        let h = hello(&[9; 32], &[sni(b"example.com")]);
        for kind in [TLS_SNI, TLS_SNI_WRITE] {
            let e = event(kind, h.len() as u64, [&h, b""]);
            assert_eq!(e.raw, b"example.com");
            assert!(e.to_json().ends_with(",\"thread\":\"app\",\"kind\":\"tls_sni\",\"host\":\"example.com\"}"), "{}", e.to_json());
        }
        let mut b = vec![0u8; 568];
        b[20..24].copy_from_slice(&TLS_SNI.to_ne_bytes());
        b[56..56 + h.len()].copy_from_slice(&h);
        // A name that was left there by another event, after the length of this one.
        for a in [0, 43, h.len() as u64 - 1] {
            b[24..32].copy_from_slice(&a.to_ne_bytes());
            assert!(Event::parse(&b).is_none(), "{a}");
        }
        b[24..32].copy_from_slice(&u64::MAX.to_ne_bytes());
        assert!(Event::parse(&b).is_some());
        assert!(Event::parse(&b[..300]).is_none());
    }

    #[test]
    fn binder_names() {
        let mut k = [0u8; 136];
        k[4] = 3;
        for (i, c) in "a.IB".encode_utf16().enumerate() {
            k[8 + i * 2..10 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        assert_eq!(Call::parse(&k, 9).to_json(), "{\"kind\":\"binder\",\"uid\":0,\"interface\":\"a.IB\",\"code\":3,\"count\":9}");
    }
}
