//! om-mem: reading the memory of a process, with quality. Read only. Needs root.
//!
//!   om-mem maps    --pid N [--limit N]
//!   om-mem modules --pid N
//!   om-mem read    --pid N --addr A --size N
//!   om-mem value   --pid N --addr A --type i32|u32|i64|u64|i16|u16|i8|u8|f32|f64|ptr
//!   om-mem string  --pid N --addr A [--max N]
//!   om-mem scan    --pid N --pattern "48 8B ?? C0" [--writable 0|1] [--files 0|1] [--limit N]
//!   om-mem chain   --pid N --base A --offsets 0x10,0x20,0x8
//!   om-mem dump    --pid N --base A --out FILE   (a library from memory, repaired to a valid ELF)
//!   om-mem sockets [--pid N]
//!   om-mem mounts  [--pid N]
//!   om-mem kmsg    [--pid N] [--filter TEXT] [--limit N]
//!   om-mem selinux [--pid N] [--limit N]
//!   om-mem cgroups --pid N
//!   om-mem sensors                          (also "hw")
//!
//! A is a number (0x.. hex or decimal) or module!offset / module+offset, e.g. libil2cpp.so+0x1234.
//! Every answer is one JSON object. There is no writing here: this engine only looks.

mod chain;
mod dump;
mod json;
mod kmod;
mod maps;
mod reader;
mod scan;
mod sysread;

use json::{hex, quote};
use reader::{MemReader, Pagemap, ProcReader};
use std::collections::HashMap;

fn fail(message: &str) -> ! {
    println!("{{\"error\":{}}}", quote(message));
    std::process::exit(1)
}

fn usage() -> ! {
    eprintln!(
        "om-mem maps|modules|read|value|string|scan|chain|cgroups --pid N ...\n\
         om-mem sockets|mounts|kmsg|selinux [--pid N] ... | sensors\n\
         (read only; addresses are 0x.. or module+0x.., needs root)"
    );
    std::process::exit(2)
}

struct Args {
    map: HashMap<String, String>,
}

impl Args {
    fn parse(rest: &[String]) -> Args {
        let mut map = HashMap::new();
        let mut it = rest.iter();
        while let Some(a) = it.next() {
            let key = a.strip_prefix("--").unwrap_or_else(|| usage());
            let value = it.next().unwrap_or_else(|| usage());
            map.insert(key.to_string(), value.clone());
        }
        Args { map }
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.map.get(name).map(String::as_str)
    }

    fn need(&self, name: &str) -> &str {
        self.get(name).unwrap_or_else(|| fail(&format!("missing --{name}")))
    }

    fn pid(&self) -> i32 {
        self.need("pid").parse().unwrap_or_else(|_| fail("--pid is not a number"))
    }

    fn pid_if_any(&self) -> Option<i32> {
        self.get("pid").map(|_| self.pid())
    }

    fn num(&self, name: &str, default: u64) -> u64 {
        match self.get(name) {
            Some(v) => parse_u64(v).unwrap_or_else(|| fail(&format!("--{name} is not a number"))),
            None => default,
        }
    }
}

/// A number: hex with 0x, otherwise decimal, otherwise hex as a last try.
fn parse_u64(s: &str) -> Option<u64> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(h, 16).ok()
    } else {
        s.parse().ok().or_else(|| u64::from_str_radix(s, 16).ok())
    }
}

fn parse_i64(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Some(rest) = s.strip_prefix('-') {
        parse_u64(rest).map(|v| -(v as i64))
    } else {
        parse_u64(s).map(|v| v as i64)
    }
}

/// An address, or module+offset / module!offset against the process's own map.
fn address(spec: &str, modules: &[maps::Module]) -> u64 {
    let split = spec.find(['+', '!']);
    match split {
        Some(i) => {
            let name = &spec[..i];
            let off = parse_i64(&spec[i + 1..]).unwrap_or_else(|| fail("the offset after the module is not a number"));
            let module = modules
                .iter()
                .find(|m| m.name() == name || m.path == name || m.name().contains(name))
                .unwrap_or_else(|| fail(&format!("the process has no module like \"{name}\"")));
            module.base.wrapping_add(off as u64)
        }
        None => parse_u64(spec).unwrap_or_else(|| fail("the address is not a number")),
    }
}

fn open(pid: i32) -> (ProcReader, Vec<maps::Region>) {
    if let Some(km) = kmod::KmodClient::open_if_available() {
        if let Some(regions) = km.maps(pid) {
            if let Ok(reader) = ProcReader::open(pid) {
                return (reader, regions);
            }
        }
    }
    let reader = ProcReader::open(pid).unwrap_or_else(|e| fail(&format!("process {pid}: {e}")));
    if reader.how() == "none" {
        fail("the memory of that process cannot be read (no root?)");
    }
    let regions = maps::read(pid).unwrap_or_else(|e| fail(&format!("its map could not be read: {e}")));
    (reader, regions)
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let command = argv.first().map(String::as_str).unwrap_or_else(|| usage());
    let args = Args::parse(&argv[1..]);
    match command {
        "maps" => cmd_maps(&args),
        "modules" => cmd_modules(&args),
        "read" => cmd_read(&args),
        "value" => cmd_value(&args),
        "string" => cmd_string(&args),
        "scan" => cmd_scan(&args),
        "chain" => cmd_chain(&args),
        "dump" => cmd_dump(&args),
        "procs" => cmd_procs(&args),
        "threads" => cmd_threads(&args),
        "fds" => cmd_fds(&args),
        "info" => cmd_info(&args),
        "sysinfo" => cmd_sysinfo(),
        "sockets" => cmd_sockets(&args),
        "mounts" => cmd_mounts(&args),
        "kmsg" => cmd_kmsg(&args),
        "selinux" => cmd_selinux(&args),
        "cgroups" => cmd_cgroups(&args),
        "sensors" | "hw" => cmd_sensors(),
        _ => usage(),
    }
}

fn cmd_maps(args: &Args) {
    let (_reader, regions) = open(args.pid());
    let limit = args.num("limit", 2000) as usize;
    let list: Vec<String> = regions.iter().take(limit).map(|r| r.to_json()).collect();
    println!(
        "{{\"summary\":{},\"shown\":{},\"regions\":[{}]}}",
        maps::summary(&regions),
        list.len(),
        list.join(",")
    );
}

fn cmd_modules(args: &Args) {
    let (_reader, regions) = open(args.pid());
    let modules = maps::modules(&regions);
    let list: Vec<String> = modules.iter().map(|m| m.to_json()).collect();
    println!("{{\"count\":{},\"modules\":[{}]}}", list.len(), list.join(","));
}

fn cmd_read(args: &Args) {
    let pid = args.pid();
    let (reader, regions) = open(pid);
    let modules = maps::modules(&regions);
    let at = address(args.need("addr"), &modules);
    let size = args.num("size", 64).min(1 << 20) as usize;
    let (bytes, how) = match kmod::KmodClient::open_if_available().and_then(|km| {
        let mut buf = vec![0u8; size];
        km.read_at(pid, at, &mut buf).map(|n| {
            buf.truncate(n);
            buf
        })
    }) {
        Some(b) => (b, "kmod"),
        None => (reader::read_vec(&reader, at, size), reader.how()),
    };
    if bytes.is_empty() {
        fail("nothing could be read there (the page is not present)");
    }
    println!(
        "{{\"address\":{at},\"read\":{},\"hex\":{},\"how\":{}}}",
        bytes.len(),
        quote(&hex(&bytes)),
        quote(how)
    );
}

fn cmd_value(args: &Args) {
    let (reader, regions) = open(args.pid());
    let modules = maps::modules(&regions);
    let at = address(args.need("addr"), &modules);
    let kind = args.need("type");
    let size = match kind {
        "i8" | "u8" => 1,
        "i16" | "u16" => 2,
        "i32" | "u32" | "f32" => 4,
        "i64" | "u64" | "f64" => 8,
        "ptr" => maps::pointer_size(&regions),
        _ => fail("--type is one of i8 u8 i16 u16 i32 u32 i64 u64 f32 f64 ptr"),
    };
    // A pointer of 4 bytes leaves zeros in the other 4, so it is the same number read as a u64.
    let mut b = [0u8; 8];
    if reader.read_at(at, &mut b[..size]) < size {
        fail("the value could not be read there");
    }
    // Android is little-endian on every supported CPU.
    let value = match kind {
        "i8" => (b[0] as i8).to_string(),
        "u8" => b[0].to_string(),
        "i16" => i16::from_le_bytes([b[0], b[1]]).to_string(),
        "u16" => u16::from_le_bytes([b[0], b[1]]).to_string(),
        "i32" => i32::from_le_bytes(b[..4].try_into().unwrap()).to_string(),
        "u32" => u32::from_le_bytes(b[..4].try_into().unwrap()).to_string(),
        "f32" => format!("{}", f32::from_le_bytes(b[..4].try_into().unwrap())),
        "i64" => i64::from_le_bytes(b).to_string(),
        "u64" | "ptr" => u64::from_le_bytes(b).to_string(),
        "f64" => format!("{}", f64::from_le_bytes(b)),
        _ => unreachable!(),
    };
    // f32/f64 printed as a JSON number only when finite; otherwise as text to stay valid JSON.
    let is_number = !matches!(kind, "f32" | "f64") || value.parse::<f64>().map(|f| f.is_finite()).unwrap_or(false);
    let shown = if is_number { value.clone() } else { quote(&value) };
    println!(
        "{{\"address\":{at},\"type\":{},\"value\":{shown},\"hex\":{}}}",
        quote(kind),
        quote(&hex(&b[..size]))
    );
}

fn cmd_string(args: &Args) {
    let (reader, regions) = open(args.pid());
    let modules = maps::modules(&regions);
    let at = address(args.need("addr"), &modules);
    let max = args.num("max", 256).min(64 << 10) as usize;
    let bytes = reader::read_cstring(&reader, at, max);
    let text = String::from_utf8_lossy(&bytes);
    println!(
        "{{\"address\":{at},\"length\":{},\"text\":{},\"hex\":{}}}",
        bytes.len(),
        quote(&text),
        quote(&hex(&bytes))
    );
}

fn cmd_scan(args: &Args) {
    let pid = args.pid();
    let (reader, regions) = open(pid);
    let pagemap = Pagemap::open(pid);
    let pattern = scan::Pattern::parse(args.need("pattern")).unwrap_or_else(|e| fail(&e));
    let sel = scan::Where {
        writable_only: args.num("writable", 1) != 0,
        include_file_backed: args.num("files", 0) != 0,
    };
    let limit = args.num("limit", 1000).min(100_000) as usize;
    let kmod_hits = if !sel.include_file_backed && pattern.len() <= kmod::MAX_PAT {
        let perms = kmod::VMA_READ | if sel.writable_only { kmod::VMA_WRITE } else { 0 };
        kmod::KmodClient::open_if_available()
            .and_then(|km| km.scan(pid, pattern.raw_bytes(), pattern.raw_mask(), perms, limit))
    } else {
        None
    };
    let (hits, how) = match kmod_hits {
        Some(h) => (h, "kmod"),
        None => (scan::scan(&reader, &pagemap, &regions, &pattern, &sel, limit), reader.how()),
    };
    let modules = maps::modules(&regions);
    let list: Vec<String> = hits
        .iter()
        .map(|a| match maps::module_at(&modules, *a) {
            Some(m) => format!("{{\"address\":{a},\"module\":{},\"offset\":{}}}", quote(m.name()), a - m.base),
            None => format!("{{\"address\":{a}}}"),
        })
        .collect();
    println!("{{\"found\":{},\"hits\":[{}],\"how\":{}}}", hits.len(), list.join(","), quote(how));
}

fn cmd_chain(args: &Args) {
    let pid = args.pid();
    let (reader, regions) = open(pid);
    let modules = maps::modules(&regions);
    let base = address(args.need("base"), &modules);
    let offsets: Vec<i64> = args
        .need("offsets")
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|s| parse_i64(s).unwrap_or_else(|| fail(&format!("offset \"{s}\" is not a number"))))
        .collect();
    let ptr_size = maps::pointer_size(&regions);
    if let Some((ok, final_addr, done)) = kmod::KmodClient::open_if_available()
        .and_then(|km| km.chain(pid, base, &offsets, ptr_size as u32))
    {
        if ok {
            let in_module = maps::module_at(&modules, final_addr)
                .map(|m| format!(",\"module\":{},\"offset\":{}", quote(m.name()), final_addr - m.base))
                .unwrap_or_default();
            println!(
                "{{\"resolved\":true,\"address\":{final_addr}{in_module},\"steps_done\":{done},\"how\":\"kmod\"}}"
            );
        } else {
            println!("{{\"resolved\":false,\"steps_done\":{done},\"how\":\"kmod\"}}");
        }
        return;
    }
    let r = chain::resolve(&reader, base, &offsets, ptr_size);
    let steps: Vec<String> = r
        .steps
        .iter()
        .map(|s| format!("{{\"read_at\":{},\"pointer\":{}}}", s.read_at, s.pointer.map(|p| p.to_string()).unwrap_or("null".into())))
        .collect();
    match r.address {
        Some(a) => {
            let in_module = maps::module_at(&modules, a)
                .map(|m| format!(",\"module\":{},\"offset\":{}", quote(m.name()), a - m.base))
                .unwrap_or_default();
            println!("{{\"resolved\":true,\"address\":{a}{in_module},\"steps\":[{}]}}", steps.join(","));
        }
        None => println!("{{\"resolved\":false,\"steps\":[{}]}}", steps.join(",")),
    }
}

fn cmd_dump(args: &Args) {
    let (reader, regions) = open(args.pid());
    let modules = maps::modules(&regions);
    let base = address(args.need("base"), &modules);
    let out = args.need("out");
    let dump::Dump { bytes, skipped } = dump::dump(&reader, base).unwrap_or_else(|e| fail(&e));
    // O_NOFOLLOW: never write through a link planted in our place.
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(out)
        .unwrap_or_else(|e| fail(&format!("{out}: {e}")));
    use std::io::Write;
    file.write_all(&bytes).unwrap_or_else(|e| fail(&format!("{out}: {e}")));
    let module = maps::module_at(&modules, base).map(|m| m.name().to_string()).unwrap_or_default();
    println!(
        "{{\"base\":{base},\"module\":{},\"size\":{},\"skipped_bytes\":{skipped},\"out\":{}}}",
        quote(&module),
        bytes.len(),
        quote(out)
    );
}

fn state_str(code: u32) -> String {
    char::from_u32(code).filter(|c| c.is_ascii_graphic()).unwrap_or('?').to_string()
}

fn cmd_procs(args: &Args) {
    let limit = args.num("limit", 1024) as usize;
    if let Some(km) = kmod::KmodClient::open_if_available() {
        if let Some((list, truncated)) = km.procs(limit) {
            let items: Vec<String> = list
                .iter()
                .map(|p| {
                    format!(
                        "{{\"pid\":{},\"ppid\":{},\"tgid\":{},\"uid\":{},\"gid\":{},\"comm\":{},\"state\":{},\"prio\":{},\"nice\":{},\"threads\":{},\"oom_score_adj\":{},\"utime_ns\":{},\"stime_ns\":{},\"rss_bytes\":{},\"cap_eff\":{}}}",
                        p.pid, p.ppid, p.tgid, p.uid, p.gid,
                        quote(&kmod::cstr(&p.comm)), quote(&state_str(p.state)),
                        p.prio, p.nice, p.nr_threads, p.oom_score_adj,
                        p.utime_ns, p.stime_ns, p.rss_bytes, quote(&format!("0x{:x}", p.cap_eff))
                    )
                })
                .collect();
            println!("{{\"count\":{},\"truncated\":{truncated},\"how\":\"kmod\",\"processes\":[{}]}}", items.len(), items.join(","));
            return;
        }
    }
    fail("procs requires /dev/om_mem (om_mem_kmod v0.2.0+)");
}

fn cmd_threads(args: &Args) {
    let pid = args.pid();
    let limit = args.num("limit", 1024) as usize;
    if let Some(km) = kmod::KmodClient::open_if_available() {
        if let Some((list, truncated)) = km.threads(pid, limit) {
            let items: Vec<String> = list
                .iter()
                .map(|t| {
                    format!(
                        "{{\"tid\":{},\"comm\":{},\"state\":{},\"prio\":{},\"nice\":{},\"last_cpu\":{},\"utime_ns\":{},\"stime_ns\":{}}}",
                        t.tid, quote(&kmod::cstr(&t.comm)), quote(&state_str(t.state)),
                        t.prio, t.nice, t.last_cpu, t.utime_ns, t.stime_ns
                    )
                })
                .collect();
            println!("{{\"pid\":{pid},\"count\":{},\"truncated\":{truncated},\"how\":\"kmod\",\"threads\":[{}]}}", items.len(), items.join(","));
            return;
        }
    }
    fail("threads requires /dev/om_mem (om_mem_kmod v0.2.0+)");
}

fn cmd_fds(args: &Args) {
    let pid = args.pid();
    let limit = args.num("limit", 1024) as usize;
    if let Some(km) = kmod::KmodClient::open_if_available() {
        if let Some((list, truncated)) = km.fds(pid, limit) {
            let items: Vec<String> = list
                .iter()
                .map(|f| {
                    format!(
                        "{{\"fd\":{},\"type\":{},\"flags\":{},\"mode\":{},\"pos\":{},\"inode\":{},\"path\":{}}}",
                        f.fd, quote(kmod::fd_type_name(f.fd_type)),
                        f.flags, f.mode, f.pos, f.inode, quote(&kmod::cstr(&f.path))
                    )
                })
                .collect();
            println!("{{\"pid\":{pid},\"count\":{},\"truncated\":{truncated},\"how\":\"kmod\",\"fds\":[{}]}}", items.len(), items.join(","));
            return;
        }
    }
    fail("fds requires /dev/om_mem (om_mem_kmod v0.2.0+)");
}

fn cmd_info(args: &Args) {
    let pid = args.pid();
    if let Some(km) = kmod::KmodClient::open_if_available() {
        if let Some(i) = km.proc_info(pid) {
            println!(
                "{{\"pid\":{},\"ppid\":{},\"tgid\":{},\"uid\":{},\"gid\":{},\"comm\":{},\"state\":{},\"prio\":{},\"nice\":{},\"threads\":{},\"oom_score_adj\":{},\"cap_eff\":{},\"utime_ns\":{},\"stime_ns\":{},\"start_boottime_ns\":{},\"rss_anon_bytes\":{},\"rss_file_bytes\":{},\"rss_shmem_bytes\":{},\"swap_bytes\":{},\"min_flt\":{},\"maj_flt\":{},\"io_rchar\":{},\"io_wchar\":{},\"io_read_bytes\":{},\"io_write_bytes\":{},\"ns\":{{\"uts\":{},\"ipc\":{},\"pid\":{},\"net\":{},\"cgroup\":{}}},\"how\":\"kmod\"}}",
                i.pid, i.ppid, i.tgid, i.uid, i.gid,
                quote(&kmod::cstr(&i.comm)), quote(&state_str(i.state)),
                i.prio, i.nice, i.nr_threads, i.oom_score_adj,
                quote(&format!("0x{:x}", i.cap_eff)),
                i.utime_ns, i.stime_ns, i.start_boottime_ns,
                i.rss_anon_bytes, i.rss_file_bytes, i.rss_shmem_bytes, i.swap_bytes,
                i.min_flt, i.maj_flt,
                i.io_rchar, i.io_wchar, i.io_read_bytes, i.io_write_bytes,
                i.ns_uts, i.ns_ipc, i.ns_pid, i.ns_net, i.ns_cgroup
            );
            return;
        }
    }
    fail("info requires /dev/om_mem (om_mem_kmod v0.2.0+)");
}

fn cmd_sysinfo() {
    if let Some(km) = kmod::KmodClient::open_if_available() {
        if let Some(s) = km.sysinfo() {
            println!(
                "{{\"uptime_sec\":{},\"total_ram_bytes\":{},\"free_ram_bytes\":{},\"shared_ram_bytes\":{},\"buffer_ram_bytes\":{},\"total_swap_bytes\":{},\"free_swap_bytes\":{},\"page_size\":{},\"num_cpus\":{},\"release\":{},\"machine\":{},\"how\":\"kmod\"}}",
                s.uptime_sec, s.total_ram_bytes, s.free_ram_bytes,
                s.shared_ram_bytes, s.buffer_ram_bytes,
                s.total_swap_bytes, s.free_swap_bytes,
                s.page_size, s.num_cpus,
                quote(&kmod::cstr(&s.release)), quote(&kmod::cstr(&s.machine))
            );
            return;
        }
    }
    fail("sysinfo requires /dev/om_mem (om_mem_kmod v0.2.0+)");
}

fn cmd_sockets(args: &Args) {
    let (items, how) = sysread::read_sockets(args.pid_if_any()).unwrap_or_else(|e| fail(&e));
    println!("{{\"count\":{},\"how\":{},\"sockets\":[{}]}}", items.len(), quote(how), items.join(","));
}

fn cmd_mounts(args: &Args) {
    let items = sysread::read_mounts(args.pid_if_any()).unwrap_or_else(|e| fail(&e));
    println!("{{\"count\":{},\"mounts\":[{}]}}", items.len(), items.join(","));
}

fn cmd_kmsg(args: &Args) {
    let limit = args.num("limit", 100) as usize;
    let pid = args.pid_if_any();
    let text = args.get("filter");
    let entries = sysread::read_kmsg(limit, |e| {
        pid.map_or(true, |p| sysread::mentions_pid(&e.message, p)) && text.map_or(true, |t| e.message.contains(t))
    })
    .unwrap_or_else(|e| fail(&e));
    let items = sysread::kmsg_to_json(&entries);
    println!("{{\"count\":{},\"entries\":[{}]}}", items.len(), items.join(","));
}

fn cmd_selinux(args: &Args) {
    let limit = args.num("limit", 50) as usize;
    println!("{}", sysread::read_selinux(args.pid_if_any(), limit));
}

fn cmd_cgroups(args: &Args) {
    println!("{}", sysread::read_cgroups(args.pid()).unwrap_or_else(|e| fail(&e)));
}

fn cmd_sensors() {
    println!("{}", sysread::read_sensors());
}
