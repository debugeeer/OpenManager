//! Read-only system and process inspectors complementing the GKI kernel module.
//! Uses standard `/proc`, `/sys`, and non-blocking `/dev/kmsg` (zero external crates).

use crate::json::quote;
use crate::kmod;
use std::collections::{HashSet, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;

/// Text of a proc file. Socket names and paths come from the apps and may not be UTF-8:
/// one odd name must not hide the whole file.
fn read_lossy(path: &str) -> std::io::Result<String> {
    fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// The sockets a process holds, and whether the kernel module was who told us.
fn socket_inodes(pid: i32) -> Result<(HashSet<u64>, bool), String> {
    if let Some(km) = kmod::KmodClient::open_if_available() {
        // A truncated list would hide sockets: then /proc, which has no limit, answers.
        if let Some((fds, false)) = km.fds(pid, kmod::MAX_FDS) {
            let set: HashSet<u64> = fds
                .into_iter()
                .filter(|f| f.fd_type == 6 && f.inode != 0)
                .map(|f| f.inode)
                .collect();
            if !set.is_empty() {
                return Ok((set, true));
            }
        }
    }
    let mut set = HashSet::new();
    let dir = format!("/proc/{pid}/fd");
    let entries = fs::read_dir(&dir).map_err(|e| format!("{dir}: {e}"))?;
    for entry in entries.flatten() {
        if let Ok(target) = fs::read_link(entry.path()) {
            let s = target.to_string_lossy();
            if let Some(rest) = s.strip_prefix("socket:[").and_then(|x| x.strip_suffix(']')) {
                if let Ok(ino) = rest.parse::<u64>() {
                    set.insert(ino);
                }
            }
        }
    }
    Ok((set, false))
}

fn tcp_state_name(code: &str) -> &'static str {
    match code {
        "01" => "ESTABLISHED",
        "02" => "SYN_SENT",
        "03" => "SYN_RECV",
        "04" => "FIN_WAIT1",
        "05" => "FIN_WAIT2",
        "06" => "TIME_WAIT",
        "07" => "CLOSE",
        "08" => "CLOSE_WAIT",
        "09" => "LAST_ACK",
        "0A" => "LISTEN",
        "0B" => "CLOSING",
        "0C" => "NEW_SYN_RECV",
        _ => "UNKNOWN",
    }
}

fn parse_hex_ip_port(spec: &str, ipv6: bool) -> (String, u16) {
    let (ip_hex, port_hex) = match spec.split_once(':') {
        Some(pair) => pair,
        None => return (spec.to_string(), 0),
    };
    let port = u16::from_str_radix(port_hex, 16).unwrap_or(0);
    if !ipv6 && ip_hex.len() == 8 {
        if let Ok(v) = u32::from_str_radix(ip_hex, 16) {
            // /proc/net/tcp stores IPv4 in host byte order (little-endian on ARM64/x86_64).
            let b = v.to_ne_bytes();
            return (format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3]), port);
        }
    } else if ipv6 && ip_hex.len() == 32 && ip_hex.is_ascii() {
        let mut bytes = [0u8; 16];
        let mut ok = true;
        for word in 0..4 {
            let chunk = &ip_hex[word * 8..(word + 1) * 8];
            match u32::from_str_radix(chunk, 16) {
                Ok(v) => {
                    let b = v.to_ne_bytes();
                    bytes[word * 4..word * 4 + 4].copy_from_slice(&b);
                }
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            let ip = std::net::Ipv6Addr::from(bytes);
            if let Some(v4) = ip.to_ipv4_mapped() {
                return (v4.to_string(), port);
            }
            return (ip.to_string(), port);
        }
    }
    (ip_hex.to_string(), port)
}

pub fn parse_inet_sockets(proto: &str, text: &str, ipv6: bool, filter: Option<&HashSet<u64>>) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 10 {
            continue;
        }
        let inode = cols[9].parse::<u64>().unwrap_or(0);
        if let Some(set) = filter {
            if !set.contains(&inode) {
                continue;
            }
        }
        let (lip, lport) = parse_hex_ip_port(cols[1], ipv6);
        let (rip, rport) = parse_hex_ip_port(cols[2], ipv6);
        // UDP borrows the TCP numbers: its "CLOSE" only means that it has no peer.
        let state = match cols[3] {
            "07" if proto.starts_with("udp") => "UNCONNECTED",
            code => tcp_state_name(code),
        };
        let uid = cols[7].parse::<u32>().unwrap_or(0);
        out.push(format!(
            "{{\"proto\":{},\"local_ip\":{},\"local_port\":{lport},\"remote_ip\":{},\"remote_port\":{rport},\"state\":{},\"uid\":{uid},\"inode\":{inode}}}",
            quote(proto),
            quote(&lip),
            quote(&rip),
            quote(state)
        ));
    }
    out
}

/// What follows the first `n` columns, with its own spaces kept.
fn after_columns(line: &str, n: usize) -> &str {
    let mut rest = line.trim_start();
    for i in 0..n {
        rest = match rest.find(' ') {
            Some(at) => &rest[at + 1..],
            None => return "",
        };
        if i + 1 < n {
            rest = rest.trim_start();
        }
    }
    rest
}

pub fn parse_unix_sockets(text: &str, filter: Option<&HashSet<u64>>) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 7 {
            continue;
        }
        let inode = cols[6].parse::<u64>().unwrap_or(0);
        if let Some(set) = filter {
            if !set.contains(&inode) {
                continue;
            }
        }
        // The kernel's SS_* numbers; who listens is told by the __SO_ACCEPTCON flag.
        let accepts = u32::from_str_radix(cols[3], 16).unwrap_or(0) & 0x10000 != 0;
        let state = match cols[5] {
            "01" if accepts => "LISTENING",
            "01" => "UNCONNECTED",
            "02" => "CONNECTING",
            "03" => "CONNECTED",
            "04" => "DISCONNECTING",
            _ => "UNKNOWN",
        };
        let path = after_columns(line, 7);
        out.push(format!(
            "{{\"proto\":\"unix\",\"state\":{},\"inode\":{inode},\"path\":{}}}",
            quote(state),
            quote(path)
        ));
    }
    out
}

pub fn read_sockets(pid: Option<i32>) -> Result<(Vec<String>, &'static str), String> {
    let base = match pid {
        Some(p) => format!("/proc/{p}/net"),
        None => "/proc/net".to_string(),
    };
    let owned = pid.map(socket_inodes).transpose()?;
    let filter = owned.as_ref().map(|(set, _)| set);
    let mut items = Vec::new();
    for (name, ipv6) in [("tcp", false), ("tcp6", true), ("udp", false), ("udp6", true)] {
        if let Ok(text) = read_lossy(&format!("{base}/{name}")) {
            items.extend(parse_inet_sockets(name, &text, ipv6, filter));
        }
    }
    if let Ok(text) = read_lossy(&format!("{base}/unix")) {
        items.extend(parse_unix_sockets(&text, filter));
    }
    let how = if matches!(owned, Some((_, true))) { "kmod+proc" } else { "proc" };
    Ok((items, how))
}

fn unescape_mount_field(s: &str) -> String {
    s.replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\043", "#")
        .replace("\\134", "\\")
}

pub fn parse_mountinfo(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let (left, right) = match line.split_once(" - ") {
            Some(p) => p,
            None => continue,
        };
        let lc: Vec<&str> = left.split_whitespace().collect();
        // An empty source leaves two spaces in a row: it is still a column.
        let rc: Vec<&str> = right.split(' ').collect();
        if lc.len() < 6 || rc.len() < 3 {
            continue;
        }
        let id = lc[0].parse::<u32>().unwrap_or(0);
        let parent_id = lc[1].parse::<u32>().unwrap_or(0);
        let dev = lc[2];
        let root = unescape_mount_field(lc[3]);
        let target = unescape_mount_field(lc[4]);
        let opts = lc[5];
        let propagation = lc[6..].join(" ");
        let fs_type = rc[0];
        let source = unescape_mount_field(rc[1]);
        let super_opts = rc[2];
        let is_ro = opts.split(',').any(|o| o == "ro") || super_opts.split(',').any(|o| o == "ro");
        let nosuid = opts.split(',').any(|o| o == "nosuid");
        let noexec = opts.split(',').any(|o| o == "noexec");
        out.push(format!(
            "{{\"id\":{id},\"parent_id\":{parent_id},\"dev\":{},\"root\":{},\"mount_point\":{},\"fs_type\":{},\"source\":{},\"options\":{},\"super_options\":{},\"propagation\":{},\"ro\":{is_ro},\"nosuid\":{nosuid},\"noexec\":{noexec}}}",
            quote(dev), quote(&root), quote(&target), quote(fs_type),
            quote(&source), quote(opts), quote(super_opts), quote(&propagation)
        ));
    }
    out
}

pub fn read_mounts(pid: Option<i32>) -> Result<Vec<String>, String> {
    let path = match pid {
        Some(p) => format!("/proc/{p}/mountinfo"),
        None => "/proc/self/mountinfo".to_string(),
    };
    let text = read_lossy(&path).map_err(|e| format!("{path}: {e}"))?;
    Ok(parse_mountinfo(&text))
}

fn kmsg_level_name(level: u32) -> &'static str {
    match level {
        0 => "emerg",
        1 => "alert",
        2 => "crit",
        3 => "err",
        4 => "warn",
        5 => "notice",
        6 => "info",
        7 => "debug",
        _ => "unknown",
    }
}

pub struct KmsgEntry {
    pub level: u32,
    pub seq: u64,
    pub ts_us: u64,
    pub message: String,
}

pub fn parse_kmsg_record(raw: &str) -> Option<KmsgEntry> {
    // Format: "<prio>,<seq>,<ts_us>,<flags>;<message>\n..."
    let (header, rest) = raw.split_once(';')?;
    let mut parts = header.split(',');
    let prio = parts.next()?.trim().parse::<u32>().ok()?;
    let seq = parts.next()?.trim().parse::<u64>().ok()?;
    let ts_us = parts.next()?.trim().parse::<u64>().ok()?;
    let msg = rest.lines().next().unwrap_or("").trim_end().to_string();
    Some(KmsgEntry {
        level: prio & 0x7,
        seq,
        ts_us,
        message: msg,
    })
}

/// More records than the largest kernel log holds: a busy log cannot keep us here forever.
const KMSG_MAX_READS: usize = 1 << 18;

/// The newest `max_records` that pass `wanted`, oldest first. The device always starts at the
/// oldest record, so the whole log is walked and only the tail is kept.
pub fn read_kmsg(max_records: usize, wanted: impl Fn(&KmsgEntry) -> bool) -> Result<Vec<KmsgEntry>, String> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open("/dev/kmsg")
        .map_err(|e| format!("/dev/kmsg: {e}"))?;
    let cap = max_records.clamp(1, 4096);
    let mut out = VecDeque::new();
    let mut buf = [0u8; 8192];
    for _ in 0..KMSG_MAX_READS {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let s = String::from_utf8_lossy(&buf[..n]);
                if let Some(entry) = parse_kmsg_record(&s).filter(&wanted) {
                    if out.len() == cap {
                        out.pop_front();
                    }
                    out.push_back(entry);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            // EPIPE: the record was overwritten before we got to it; the next read goes on.
            Err(e) if e.raw_os_error() == Some(libc::EPIPE) || e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("/dev/kmsg: {e}")),
        }
    }
    Ok(out.into())
}

pub fn kmsg_to_json(entries: &[KmsgEntry]) -> Vec<String> {
    entries
        .iter()
        .map(|e| {
            format!(
                "{{\"seq\":{},\"ts_us\":{},\"level\":{},\"message\":{}}}",
                e.seq,
                e.ts_us,
                quote(kmsg_level_name(e.level)),
                quote(&e.message)
            )
        })
        .collect()
}

/// Every text that follows `key=`, where `key` is the whole name ("pid" is not "ppid").
fn values_of<'a>(msg: &'a str, key: &'a str) -> impl Iterator<Item = &'a str> {
    msg.match_indices(key).filter_map(move |(at, _)| {
        let whole = !msg[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        msg[at + key.len()..].strip_prefix('=').filter(|_| whole)
    })
}

fn kv_field<'a>(msg: &'a str, key: &'a str) -> Option<&'a str> {
    let tail = values_of(msg, key).next()?;
    if let Some(inner) = tail.strip_prefix('"') {
        inner.split_once('"').map(|(v, _)| v)
    } else {
        tail.split_whitespace().next()
    }
}

/// Whether the message names exactly this process: pid=12 is not pid=1234.
pub fn mentions_pid(msg: &str, pid: i32) -> bool {
    values_of(msg, "pid").any(|v| {
        let end = v.find(|c: char| !c.is_ascii_digit()).unwrap_or(v.len());
        v[..end].parse() == Ok(pid)
    })
}

pub fn parse_avc_line(msg: &str) -> Option<String> {
    if !msg.contains("avc:") {
        return None;
    }
    let perm = msg
        .split("avc:")
        .nth(1)
        .and_then(|s| s.split('{').nth(1))
        .and_then(|s| s.split('}').next())
        .map(str::trim)
        .unwrap_or("");
    let scontext = kv_field(msg, "scontext").unwrap_or("");
    let tcontext = kv_field(msg, "tcontext").unwrap_or("");
    let tclass = kv_field(msg, "tclass").unwrap_or("");
    let pid = kv_field(msg, "pid").and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let comm = kv_field(msg, "comm").unwrap_or("");
    Some(format!(
        "{{\"pid\":{pid},\"comm\":{},\"perm\":{},\"scontext\":{},\"tcontext\":{},\"tclass\":{},\"raw\":{}}}",
        quote(comm), quote(perm), quote(scontext), quote(tcontext), quote(tclass), quote(msg)
    ))
}

pub fn read_selinux(pid: Option<i32>, limit: usize) -> String {
    let mode = match fs::read_to_string("/sys/fs/selinux/enforce") {
        Ok(s) => match s.trim() {
            "1" => "Enforcing",
            "0" => "Permissive",
            _ => "Unknown",
        },
        Err(_) => "Unavailable",
    };
    let proc_context = pid
        .and_then(|p| read_lossy(&format!("/proc/{p}/attr/current")).ok())
        .map(|s| s.trim_end_matches('\0').trim().to_string())
        .unwrap_or_default();
    // Without the log there is no way to know about denials: say so instead of "none".
    let (entries, avc_error) = match read_kmsg(limit.min(200), |e| {
        e.message.contains("avc:") && pid.map_or(true, |p| mentions_pid(&e.message, p))
    }) {
        Ok(entries) => (entries, "null".to_string()),
        Err(e) => (Vec::new(), quote(&e)),
    };
    let avcs: Vec<String> = entries.iter().filter_map(|e| parse_avc_line(&e.message)).collect();
    format!(
        "{{\"mode\":{},\"process_context\":{},\"avc_count\":{},\"avc_error\":{avc_error},\"avc\":[{}]}}",
        quote(mode),
        quote(&proc_context),
        avcs.len(),
        avcs.join(",")
    )
}

/// The folder of a cgroup inside its mount. From another cgroup namespace the kernel writes
/// "/../..": that is outside of the mount and would lead to files that are not of a cgroup.
fn cgroup_dir(mount: &str, path: &str) -> Option<String> {
    let outside = path.split('/').any(|part| part == "..");
    (path.starts_with('/') && !outside).then(|| format!("{mount}{}", path.trim_end_matches('/')))
}

pub fn read_cgroups(pid: i32) -> Result<String, String> {
    let oom_score = fs::read_to_string(format!("/proc/{pid}/oom_score"))
        .ok()
        .and_then(|s| s.trim().parse::<i32>().ok());
    let oom_score_adj = fs::read_to_string(format!("/proc/{pid}/oom_score_adj"))
        .ok()
        .and_then(|s| s.trim().parse::<i32>().ok());
    let raw = read_lossy(&format!("/proc/{pid}/cgroup"))
        .map_err(|e| format!("/proc/{pid}/cgroup: {e}"))?;
    let mut entries = Vec::new();
    let mut mem_limit = String::new();
    let mut cpu_max = String::new();
    for line in raw.lines() {
        let mut parts = line.splitn(3, ':');
        let hid = parts.next().unwrap_or("");
        let ctrls = parts.next().unwrap_or("");
        let path = parts.next().unwrap_or("");
        if path.is_empty() {
            continue;
        }
        entries.push(format!(
            "{{\"id\":{},\"controllers\":{},\"path\":{}}}",
            quote(hid), quote(ctrls), quote(path)
        ));
        let read_in = |mount: &str, file: &str| cgroup_dir(mount, path).and_then(|d| read_trim(&format!("{d}/{file}")));
        // The line without controllers is v2; each v1 hierarchy has a mount of its own
        // (Android's memory one is /dev/memcg), and its path means nothing in the v2 tree.
        if ctrls.is_empty() {
            if let Some(v) = read_in("/sys/fs/cgroup", "memory.max") {
                mem_limit = v;
            }
            cpu_max = read_in("/sys/fs/cgroup", "cpu.max").unwrap_or_default();
        } else if mem_limit.is_empty() && ctrls.split(',').any(|c| c == "memory") {
            mem_limit = ["/dev/memcg", "/sys/fs/cgroup/memory"]
                .iter()
                .find_map(|m| read_in(m, "memory.limit_in_bytes"))
                .unwrap_or_default();
        }
    }
    Ok(format!(
        "{{\"pid\":{pid},\"oom_score\":{},\"oom_score_adj\":{},\"memory_limit\":{},\"cpu_max\":{},\"cgroups\":[{}]}}",
        oom_score.map(|v| v.to_string()).unwrap_or_else(|| "null".into()),
        oom_score_adj.map(|v| v.to_string()).unwrap_or_else(|| "null".into()),
        quote(&mem_limit),
        quote(&cpu_max),
        entries.join(",")
    ))
}

pub fn parse_proc_modules(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 5 {
            continue;
        }
        let name = cols[0];
        let size = cols[1].parse::<u64>().unwrap_or(0);
        let refcount = cols[2].parse::<i32>().unwrap_or(0);
        let state = cols[4];
        out.push(format!(
            "{{\"name\":{},\"size_bytes\":{size},\"refcount\":{refcount},\"state\":{}}}",
            quote(name), quote(state)
        ));
    }
    out
}

fn read_trim(path: &str) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

pub fn read_sensors() -> String {
    // CPU frequencies
    let mut cpus = Vec::new();
    for i in 0..64 {
        let base = format!("/sys/devices/system/cpu/cpu{i}/cpufreq");
        let cur = read_trim(&format!("{base}/scaling_cur_freq"))
            .and_then(|s| s.parse::<u64>().ok());
        let max = read_trim(&format!("{base}/cpuinfo_max_freq"))
            .and_then(|s| s.parse::<u64>().ok());
        if cur.is_some() || max.is_some() {
            cpus.push(format!(
                "{{\"cpu\":{i},\"cur_khz\":{},\"max_khz\":{}}}",
                cur.map(|v| v.to_string()).unwrap_or_else(|| "null".into()),
                max.map(|v| v.to_string()).unwrap_or_else(|| "null".into())
            ));
        }
    }

    // Thermal zones
    let mut thermals = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/class/thermal") {
        let mut zones: Vec<String> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with("thermal_zone") { Some(name) } else { None }
            })
            .collect();
        // By number, and with room for all: a recent Snapdragon has around a hundred.
        zones.sort_by_key(|z| z["thermal_zone".len()..].parse::<u32>().unwrap_or(u32::MAX));
        for zone in zones.into_iter().take(256) {
            let zdir = format!("/sys/class/thermal/{zone}");
            let ty = read_trim(&format!("{zdir}/type")).unwrap_or_default();
            let raw_t = read_trim(&format!("{zdir}/temp")).and_then(|s| s.parse::<i64>().ok());
            if let Some(t) = raw_t {
                let temp_c = if t.unsigned_abs() > 1000 { t as f64 / 1000.0 } else { t as f64 };
                thermals.push(format!(
                    "{{\"zone\":{},\"type\":{},\"temp_c\":{temp_c:.1}}}",
                    quote(&zone), quote(&ty)
                ));
            }
        }
    }

    // Battery
    let bdir = "/sys/class/power_supply/battery";
    let b_status = read_trim(&format!("{bdir}/status")).unwrap_or_default();
    let b_cap = read_trim(&format!("{bdir}/capacity")).and_then(|s| s.parse::<i32>().ok());
    let b_temp = read_trim(&format!("{bdir}/temp"))
        .and_then(|s| s.parse::<i64>().ok())
        .map(|t| t as f64 / 10.0);
    let b_volt = read_trim(&format!("{bdir}/voltage_now")).and_then(|s| s.parse::<i64>().ok());
    let b_curr = read_trim(&format!("{bdir}/current_now")).and_then(|s| s.parse::<i64>().ok());

    // Loaded kernel modules
    let mods = fs::read_to_string("/proc/modules")
        .map(|t| parse_proc_modules(&t))
        .unwrap_or_default();

    format!(
        "{{\"cpus\":[{}],\"thermal\":[{}],\"battery\":{{\"status\":{},\"capacity_pct\":{},\"temp_c\":{},\"voltage_uv\":{},\"current_ua\":{}}},\"modules_count\":{},\"modules\":[{}]}}",
        cpus.join(","),
        thermals.join(","),
        quote(&b_status),
        b_cap.map(|v| v.to_string()).unwrap_or_else(|| "null".into()),
        b_temp.map(|v| format!("{v:.1}")).unwrap_or_else(|| "null".into()),
        b_volt.map(|v| v.to_string()).unwrap_or_else(|| "null".into()),
        b_curr.map(|v| v.to_string()).unwrap_or_else(|| "null".into()),
        mods.len(),
        mods.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ipv4_and_unix_sockets() {
        let tcp = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
                    0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000 1000 0 12345 1 0\n\
                    1: 0100007F:9C40 0100007F:1F90 01 00000000:00000000 00:00000000 00000000 1000 0 99999 1 0\n";
        let mut only = HashSet::new();
        only.insert(12345u64);
        let list = parse_inet_sockets("tcp", tcp, false, Some(&only));
        assert_eq!(list.len(), 1);
        assert!(list[0].contains("\"local_ip\":\"127.0.0.1\""));
        assert!(list[0].contains("\"local_port\":8080"));
        assert!(list[0].contains("\"state\":\"LISTEN\""));

        let unix = "Num RefCount Protocol Flags Type St Inode Path\n\
                    0: 00000002 00000000 00010000 0001 01 55555 /dev/socket/logdw\n";
        let ulist = parse_unix_sockets(unix, None);
        assert_eq!(ulist.len(), 1);
        assert!(ulist[0].contains("\"/dev/socket/logdw\""));
    }

    #[test]
    fn parses_mountinfo_flags() {
        let sample = "36 25 259:2 / /system ro,relatime shared:1 - ext4 /dev/block/dm-0 ro,seclabel\n";
        let list = parse_mountinfo(sample);
        assert_eq!(list.len(), 1);
        assert!(list[0].contains("\"mount_point\":\"/system\""));
        assert!(list[0].contains("\"fs_type\":\"ext4\""));
        assert!(list[0].contains("\"ro\":true"));
    }

    #[test]
    fn parses_kmsg_and_avc_denial() {
        let rec = parse_kmsg_record("4,100,12345678,-;audit: type=1400 avc: denied { read } for pid=4321 comm=\"demo\" scontext=u:r:untrusted_app:s0 tcontext=u:object_r:system_file:s0 tclass=file permissive=0\n").unwrap();
        assert_eq!(rec.level, 4);
        assert_eq!(rec.seq, 100);
        assert_eq!(rec.ts_us, 12345678);
        let avc = parse_avc_line(&rec.message).unwrap();
        assert!(avc.contains("\"pid\":4321"));
        assert!(avc.contains("\"perm\":\"read\""));
        assert!(avc.contains("\"tclass\":\"file\""));
    }

    #[test]
    fn parses_proc_modules() {
        let text = "om_mem_kmod 16384 0 - Live 0x0000000000000000 (O)\n";
        let list = parse_proc_modules(text);
        assert_eq!(list.len(), 1);
        assert!(list[0].contains("\"name\":\"om_mem_kmod\""));
        assert!(list[0].contains("\"size_bytes\":16384"));
    }

    #[test]
    fn ipv6_and_udp_states() {
        assert_eq!(parse_hex_ip_port("00000000000000000000000001000000:0050", true), ("::1".into(), 80));
        assert_eq!(parse_hex_ip_port("B80D0120000000000000000001000000:01BB", true), ("2001:db8::1".into(), 443));
        assert_eq!(parse_hex_ip_port("0000000000000000FFFF00000100007F:0035", true), ("127.0.0.1".into(), 53));
        // Not ASCII but 32 bytes long: no cut in the middle of a character.
        parse_hex_ip_port(&format!("{}:0", "\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}ab"), true);
        let udp = "header\n9: 00000000:14E9 00000000:0000 07 00000000:00000000 00:00000000 00000000 1001 0 843370 2 0 0\n";
        assert!(parse_inet_sockets("udp", udp, false, None)[0].contains("\"state\":\"UNCONNECTED\""));
    }

    #[test]
    fn unix_states_and_paths_with_spaces() {
        let unix = "Num RefCount Protocol Flags Type St Inode Path\n\
                    0: 00000002 00000000 00010000 0001 01  2167 @a  b \"c\"\n\
                    0: 00000002 00000000 00000000 0002 01 5\n";
        let list = parse_unix_sockets(unix, None);
        assert!(list[0].contains("\"state\":\"LISTENING\",\"inode\":2167,\"path\":\"@a  b \\\"c\\\"\""));
        assert!(list[1].contains("\"state\":\"UNCONNECTED\",\"inode\":5,\"path\":\"\""));
    }

    #[test]
    fn mount_with_empty_source_and_escapes() {
        let list = parse_mountinfo("36 25 0:9 / /mnt/a\\040b\\134040 rw - tmpfs  rw,size=1k\n");
        assert_eq!(list.len(), 1);
        assert!(list[0].contains("\"mount_point\":\"/mnt/a b\\\\040\""));
        assert!(list[0].contains("\"source\":\"\"") && list[0].contains("\"super_options\":\"rw,size=1k\""));
    }

    #[test]
    fn a_pid_matches_whole() {
        assert!(mentions_pid("avc: denied for ppid=9 pid=12 comm=\"x\"", 12));
        assert!(mentions_pid("oom-kill:task=x,pid=12,uid=0", 12));
        assert!(!mentions_pid("for pid=1234", 12));
        assert!(!mentions_pid("for ppid=12", 12));
        assert_eq!(kv_field("ppid=9 pid=12", "pid"), Some("12"));
    }

    #[test]
    fn a_cgroup_stays_in_its_mount() {
        assert_eq!(cgroup_dir("/m", "/uid_0/pid_1").as_deref(), Some("/m/uid_0/pid_1"));
        assert_eq!(cgroup_dir("/m", "/").as_deref(), Some("/m"));
        assert_eq!(cgroup_dir("/m", "/a..b").as_deref(), Some("/m/a..b"));
        assert_eq!(cgroup_dir("/m", "/../../etc"), None);
        assert_eq!(cgroup_dir("/m", "/a/.."), None);
    }
}
