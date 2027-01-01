use crate::event::{self, Call, Event};
use crate::selftest;
use aya::maps::{perf::PerfEventArrayBuffer, Array, HashMap, MapData, PerfEventArray};
use aya::programs::{KProbe, TracePoint};
use aya::{include_bytes_aligned, Ebpf, Pod};
use bytes::BytesMut;
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const BINDER: u32 = 100;
const TRACEFS: [&str; 2] = ["/sys/kernel/tracing", "/sys/kernel/debug/tracing"];

#[derive(Clone, Copy, PartialEq)]
pub struct Kind(u32);

impl Kind {
    pub fn name(self) -> &'static str {
        if self.0 == BINDER { "binder" } else { event::name(self.0) }
    }
}

pub const KINDS: &[Kind] = &[
    Kind(event::OPEN), Kind(event::UNLINK), Kind(event::RMDIR), Kind(event::MKDIR), Kind(event::RENAME), Kind(event::CHMOD),
    Kind(event::CONNECT), Kind(event::SENDTO), Kind(event::BIND), Kind(event::CRED), Kind(event::EXEC), Kind(event::FORK),
    Kind(event::EXIT), Kind(event::TLS_SNI), Kind(event::TLS_SNI_WRITE), Kind(BINDER),
];

/// The ways to see each thing, the best first: (program, kernel function or tracepoint).
fn ways(kind: u32) -> &'static [(&'static str, &'static str)] {
    match kind {
        event::OPEN => &[("open_k", "do_filp_open")],
        event::UNLINK => &[("unlink_k", "do_unlinkat"), ("unlink_u", "do_unlinkat")],
        event::RMDIR => &[("rmdir_k", "do_rmdir"), ("rmdir_u", "do_rmdir")],
        event::MKDIR => &[("mkdir_k", "do_mkdirat"), ("mkdir_u", "do_mkdirat")],
        event::RENAME => &[("rename_k", "do_renameat2"), ("rename_u", "do_renameat2")],
        event::CHMOD => &[("chmod_u", "do_fchmodat")],
        event::CONNECT => &[("connect_u", "__sys_connect")],
        event::SENDTO => &[("sendto_u", "__sys_sendto")],
        event::BIND => &[("bind_u", "__sys_bind")],
        event::CRED => &[("cred_4", "commit_creds"), ("cred_8", "commit_creds")],
        event::EXEC => &[("exec_t", "sched/sched_process_exec")],
        event::FORK => &[("fork_t", "sched/sched_process_fork")],
        event::EXIT => &[("exit_t", "sched/sched_process_exit")],
        event::TLS_SNI => &[("tls_send_u", "__sys_sendto")],
        // Both have the bytes and how many in the same arguments.
        event::TLS_SNI_WRITE => &[("tls_write_u", "ksys_write"), ("tls_write_u", "vfs_write")],
        BINDER => &[("binder_k", "binder_transaction")],
        _ => &[],
    }
}

/// A call to watch when no function of the kernel shows it: which arguments hold what. Like `rule` in C.
/// `tls` is apart from the rest: the kind to tell if what is sent is the first message of TLS.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rule {
    kind: u32,
    first: u32,
    second: u32,
    form: u32,
    tls: u32,
}
unsafe impl Pod for Rule {}

impl Rule {
    /// With what `rule` watches, or without it. None when nothing is left: two kinds can share a call.
    fn with(self, rule: Rule, on: bool) -> Option<Rule> {
        // Files and folders: each one only adds or takes its own bit.
        let others = if rule.form == 3 && self.form == 3 { self.second & !rule.second } else { 0 };
        let now = match (rule.tls, on) {
            (0, true) => Rule { second: rule.second | others, tls: self.tls, ..rule },
            (0, false) if others != 0 => Rule { second: others, ..self },
            (0, false) => Rule { tls: self.tls, ..Rule::default() },
            (tls, true) => Rule { tls, ..self },
            (_, false) => Rule { tls: 0, ..self },
        };
        Some(now).filter(|r| *r != Rule::default())
    }
}

#[repr(transparent)]
#[derive(Clone, Copy)]
struct CallKey([u8; 136]);
unsafe impl Pod for CallKey {}

/// Only the calls of the programs of the phone's own 64 bits: the numbers of 32 bits are others.
fn calls(kind: u32) -> Vec<(i64, Rule)> {
    let rule = |first, second, form| Rule { kind, first, second, form, tls: 0 };
    let tls = Rule { tls: kind, ..Rule::default() };
    let mut v = match kind {
        event::OPEN => vec![(libc::SYS_openat, rule(1, 2, 0))],
        event::MKDIR => vec![(libc::SYS_mkdirat, rule(1, 2, 0))],
        event::RENAME => vec![(libc::SYS_renameat, rule(1, 3, 2)), (libc::SYS_renameat2, rule(1, 3, 2))],
        event::CHMOD => vec![(libc::SYS_fchmodat, rule(1, 2, 0))],
        event::CONNECT => vec![(libc::SYS_connect, rule(1, 2, 1))],
        event::BIND => vec![(libc::SYS_bind, rule(1, 2, 1))],
        event::SENDTO => vec![(libc::SYS_sendto, rule(4, 5, 1))],
        event::UNLINK => vec![(libc::SYS_unlinkat, rule(1, 1, 3))],
        event::RMDIR => vec![(libc::SYS_unlinkat, rule(1, 2, 3))],
        event::TLS_SNI => vec![(libc::SYS_sendto, tls)],
        event::TLS_SNI_WRITE => vec![(libc::SYS_write, tls)],
        _ => vec![],
    };
    #[cfg(target_arch = "x86_64")]
    v.extend(match kind {
        event::OPEN => vec![(libc::SYS_open, rule(0, 1, 0))],
        event::MKDIR => vec![(libc::SYS_mkdir, rule(0, 1, 0))],
        event::RENAME => vec![(libc::SYS_rename, rule(0, 1, 2))],
        event::CHMOD => vec![(libc::SYS_chmod, rule(0, 1, 0))],
        event::UNLINK => vec![(libc::SYS_unlink, rule(0, 1, 0))],
        event::RMDIR => vec![(libc::SYS_rmdir, rule(0, 1, 0))],
        _ => vec![],
    });
    v.retain(|c| c.0 >= 0);
    v
}

pub struct Seen {
    kind: Kind,
    how: Option<&'static str>,
    tried: Vec<String>,
}

pub fn report(seen: &[Seen]) -> String {
    let mut u: libc::utsname = unsafe { std::mem::zeroed() };
    unsafe { libc::uname(&mut u) };
    let release = unsafe { std::ffi::CStr::from_ptr(u.release.as_ptr()) }.to_string_lossy();
    let items: Vec<String> = seen
        .iter()
        .map(|s| {
            let tried = s.tried.iter().map(|t| event::quote(t)).collect::<Vec<_>>().join(",");
            format!("\"{}\":{{\"seen\":{},\"with\":{},\"tried\":[{tried}]}}", s.kind.name(), s.how.is_some(), event::quote(s.how.unwrap_or("")))
        })
        .collect();
    format!("{{\"kind\":\"ready\",\"kernel\":{},\"can_see\":{{{}}}}}", event::quote(&release), items.join(","))
}

enum Link {
    Probe(&'static str, aya::programs::kprobe::KProbeLinkId),
    Trace(&'static str, aya::programs::trace_point::TracePointLinkId),
}

pub struct Engine {
    bpf: Ebpf,
    uids: HashMap<MapData, u32, u32>,
    buffers: Vec<PerfEventArrayBuffer<MapData>>,
    room: Vec<BytesMut>,
    // The buffers write through it.
    _events: PerfEventArray<MapData>,
    // The last one: dropped when nothing uses the probes any more.
    _traces: Traces,
}

/// Before 4.17 a probe is a line in kprobe_events that outlives its program, and aya cannot delete
/// it while it is open. Ours, and those of a run that was killed, are deleted here.
struct Traces;

impl Traces {
    fn clean(ours: bool) {
        for file in TRACEFS.map(|t| format!("{t}/kprobe_events")) {
            for line in std::fs::read_to_string(&file).unwrap_or_default().lines() {
                // p:kprobes/aya_PID_p_FUNCTION_N FUNCTION
                let Some(name) = line.split_whitespace().next().and_then(|n| n.split_once(':')).map(|n| n.1) else { continue };
                let Some(pid) = name.split_once("/aya_").and_then(|n| n.1.split('_').next()).and_then(|p| p.parse::<u32>().ok()) else { continue };
                if if ours { pid == std::process::id() } else { !std::path::Path::new(&format!("/proc/{pid}")).exists() } {
                    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&file) {
                        let _ = std::io::Write::write_all(&mut f, format!("-:{name}\n").as_bytes());
                    }
                }
            }
        }
    }
}

impl Drop for Traces {
    fn drop(&mut self) {
        Traces::clean(true);
    }
}

impl Engine {
    pub fn new() -> Result<Engine> {
        if unsafe { libc::geteuid() } != 0 {
            return Err("needs root".into());
        }
        // Kernels before 5.11 count the maps as locked memory.
        let all = libc::rlimit { rlim_cur: libc::RLIM_INFINITY, rlim_max: libc::RLIM_INFINITY };
        unsafe { libc::setrlimit(libc::RLIMIT_MEMLOCK, &all) };
        if !TRACEFS.iter().any(|t| std::path::Path::new(t).join("events").exists()) {
            let t = c"tracefs";
            unsafe { libc::mount(t.as_ptr(), c"/sys/kernel/tracing".as_ptr(), t.as_ptr(), 0, std::ptr::null()) };
        }
        Traces::clean(false);
        let mut bpf = Ebpf::load(include_bytes_aligned!(env!("OM_BPF")))?;
        let mut offsets: Array<_, u32> = Array::try_from(bpf.map_mut("OFFSETS").ok_or("no OFFSETS")?)?;
        offsets.set(0, field("sched/sched_process_exec", "filename").unwrap_or(8), 0)?;
        offsets.set(1, field("sched/sched_process_fork", "child_pid").unwrap_or(44), 0)?;
        let uids = HashMap::try_from(bpf.take_map("UIDS").ok_or("no UIDS")?)?;
        let mut events = PerfEventArray::try_from(bpf.take_map("EVENTS").ok_or("no EVENTS")?)?;
        let mut buffers = Vec::new();
        for cpu in aya::util::online_cpus().map_err(|e| e.1)? {
            buffers.push(events.open(cpu, Some(128))?);
        }
        Ok(Engine { bpf, uids, buffers, room: vec![BytesMut::with_capacity(1024); 64], _events: events, _traces: Traces })
    }

    pub fn follow(&mut self, uid: u32) -> Result<()> {
        Ok(self.uids.insert(uid, 1, 0)?)
    }

    pub fn unfollow(&mut self, uid: u32) {
        let _ = self.uids.remove(&uid);
    }

    /// Waits for events up to `wait` and gives them in the order they happened. Returns how many were lost.
    pub fn poll(&mut self, wait: Duration, mut each: impl FnMut(&Event)) -> Result<usize> {
        let mut fds: Vec<libc::pollfd> =
            self.buffers.iter().map(|b| libc::pollfd { fd: b.as_raw_fd(), events: libc::POLLIN, revents: 0 }).collect();
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, wait.as_millis() as i32) };
        let (mut all, mut lost) = (Vec::new(), 0);
        for b in &mut self.buffers {
            // A CPU that never stops must not keep the others waiting.
            for _ in 0..64 {
                let n = b.read_events(&mut self.room)?;
                lost += n.lost;
                all.extend(self.room[..n.read].iter().filter_map(|b| Event::parse(b)));
                if n.read < self.room.len() {
                    break;
                }
            }
        }
        all.sort_by_key(|e| e.ns);
        all.iter().for_each(&mut each);
        Ok(lost)
    }

    pub fn binder(&mut self) -> Result<Vec<Call>> {
        let map: HashMap<_, CallKey, u64> = HashMap::try_from(self.bpf.map("BINDER").ok_or("no BINDER")?)?;
        let mut v: Vec<Call> = map.iter().flatten().map(|(k, n)| Call::parse(&k.0, n)).collect();
        v.retain(|c| c.uid != selftest::UID);
        v.sort_by(|a, b| b.count.cmp(&a.count));
        Ok(v)
    }

    /// Attaches the first way that really shows each kind.
    pub fn start(&mut self, kinds: &[Kind]) -> Result<Vec<Seen>> {
        let mut seen = Vec::new();
        for kind in kinds {
            let mut s = Seen { kind: *kind, how: None, tried: Vec::new() };
            for (program, target) in ways(kind.0) {
                match self.attach(program, target) {
                    Err(e) => s.tried.push(format!("{program} {target}: {}", chain(&*e))),
                    Ok(link) => {
                        if self.works(kind.0)? {
                            s.how = Some(target);
                            break;
                        }
                        s.tried.push(format!("{program} {target}: attached, but does not show it"));
                        self.detach(link)?;
                    }
                }
            }
            seen.push(s);
        }
        self.start_calls(&mut seen)?;
        Ok(seen)
    }

    /// The last resort for what is still unseen: the entry of the calls.
    fn start_calls(&mut self, seen: &mut [Seen]) -> Result<()> {
        let missing: Vec<u32> = seen.iter().filter(|s| s.how.is_none() && !calls(s.kind.0).is_empty()).map(|s| s.kind.0).collect();
        if missing.is_empty() {
            return Ok(());
        }
        let link = match self.attach("calls_t", "raw_syscalls/sys_enter") {
            Ok(l) => l,
            Err(e) => {
                seen.iter_mut().filter(|s| missing.contains(&s.kind.0)).for_each(|s| s.tried.push(chain(&*e)));
                return Ok(());
            }
        };
        let mut any = false;
        for kind in missing {
            self.rules(kind, true)?;
            let works = self.works(kind)?;
            let s = seen.iter_mut().find(|s| s.kind.0 == kind).unwrap();
            if works {
                s.how = Some("raw_syscalls/sys_enter");
                any = true;
            } else {
                s.tried.push("calls_t: does not show it".into());
                self.rules(kind, false)?;
            }
        }
        if !any {
            self.detach(link)?;
        }
        Ok(())
    }

    fn rules(&mut self, kind: u32, on: bool) -> Result<()> {
        let mut map: HashMap<_, u32, Rule> = HashMap::try_from(self.bpf.map_mut("CALLS").ok_or("no CALLS")?)?;
        for (n, rule) in calls(kind) {
            let n = n as u32;
            match map.get(&n, 0).unwrap_or_default().with(rule, on) {
                Some(r) => map.insert(n, r, 0)?,
                None => map.remove(&n)?,
            }
        }
        Ok(())
    }

    fn works(&mut self, kind: u32) -> Result<bool> {
        // The change of user of the check is made by root, before it is the other one.
        let watched = if kind == event::CRED { 0 } else { selftest::UID };
        self.follow(watched)?;
        let child = selftest::act(kind);
        let (mut found, until) = (false, Instant::now() + Duration::from_millis(400));
        while !found && Instant::now() < until {
            if kind == BINDER {
                let map: HashMap<_, CallKey, u64> = HashMap::try_from(self.bpf.map("BINDER").ok_or("no BINDER")?)?;
                found = map.keys().flatten().map(|k| Call::parse(&k.0, 0)).any(|c| c.uid == selftest::UID && c.interface == "android.os.IServiceManager");
                if !found {
                    std::thread::sleep(Duration::from_millis(50));
                }
            } else {
                self.poll(Duration::from_millis(50), |e| found |= selftest::matches(kind, child, e))?;
            }
        }
        self.unfollow(watched);
        self.poll(Duration::ZERO, |_| {})?;
        Ok(found)
    }

    fn attach(&mut self, program: &'static str, target: &str) -> Result<Link> {
        let p = self.bpf.program_mut(program).ok_or("no such program")?;
        if let Some((category, name)) = target.split_once('/') {
            let t: &mut TracePoint = p.try_into()?;
            if t.fd().is_err() {
                t.load()?;
            }
            Ok(Link::Trace(program, t.attach(category, name)?))
        } else {
            let k: &mut KProbe = p.try_into()?;
            if k.fd().is_err() {
                k.load()?;
            }
            Ok(Link::Probe(program, k.attach(target, 0)?))
        }
    }

    fn detach(&mut self, link: Link) -> Result<()> {
        match link {
            Link::Probe(p, id) => TryInto::<&mut KProbe>::try_into(self.bpf.program_mut(p).ok_or("no such program")?)?.detach(id)?,
            Link::Trace(p, id) => TryInto::<&mut TracePoint>::try_into(self.bpf.program_mut(p).ok_or("no such program")?)?.detach(id)?,
        }
        Ok(())
    }
}

/// Where a field of a tracepoint is, as this kernel tells it.
fn field(point: &str, name: &str) -> Option<u32> {
    let format = TRACEFS.iter().find_map(|t| std::fs::read_to_string(format!("{t}/events/{point}/format")).ok())?;
    let line = format.lines().find(|l| l.split(';').next().is_some_and(|f| f.trim_end().ends_with(&format!(" {name}"))))?;
    line.split("offset:").nth(1)?.split(';').next()?.parse().ok()
}

pub fn chain(e: &dyn std::error::Error) -> String {
    let (mut s, mut next) = (e.to_string(), e.source());
    while let Some(e) = next {
        s.push_str(": ");
        s.push_str(&e.to_string());
        next = e.source();
    }
    // The verifier tells everything it saw, and what it refused at the end.
    if s.chars().count() > 700 {
        let end: Vec<char> = s.chars().rev().take(450).collect();
        s = s.chars().take(200).chain(" ... ".chars()).chain(end.into_iter().rev()).collect();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(kind: u32, call: i64) -> Rule {
        calls(kind).into_iter().find(|c| c.0 == call).unwrap().1
    }

    #[test]
    fn two_kinds_share_a_call_and_leave_apart() {
        let (send, tls) = (rule(event::SENDTO, libc::SYS_sendto), rule(event::TLS_SNI, libc::SYS_sendto));
        let both = Rule { tls: event::TLS_SNI, ..send };
        assert_eq!(Rule::default().with(send, true).unwrap().with(tls, true), Some(both));
        assert_eq!(Rule::default().with(tls, true).unwrap().with(send, true), Some(both));
        assert_eq!(both.with(send, false), Some(tls));
        assert_eq!(both.with(tls, false), Some(send));
        assert_eq!(send.with(send, false), None);
        assert_eq!(tls.with(tls, false), None);
        // What only looks at the first message of TLS is nothing else for the program.
        assert_eq!((tls.kind, tls.tls), (0, event::TLS_SNI));
    }

    #[test]
    fn files_and_folders_share_a_call() {
        let (file, folder) = (rule(event::UNLINK, libc::SYS_unlinkat), rule(event::RMDIR, libc::SYS_unlinkat));
        let both = file.with(folder, true).unwrap();
        assert_eq!((both.second, both.form), (3, 3));
        assert_eq!(both.with(folder, false).unwrap().second, 1);
        assert_eq!(both.with(file, false).unwrap().second, 2);
        assert_eq!(folder.with(folder, false), None);
    }

    #[test]
    fn every_kind_has_a_name_and_a_way() {
        let mut names: Vec<_> = KINDS.iter().map(|k| k.name()).collect();
        assert!(KINDS.iter().all(|k| !ways(k.0).is_empty()));
        names.sort();
        names.dedup();
        assert_eq!((names.len(), names.contains(&"?")), (KINDS.len(), false));
    }
}
