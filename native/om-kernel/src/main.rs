//! om-kernel: what an app does, seen from inside the kernel. Needs root.
//!
//! om-kernel check                          what this phone lets us see, as JSON
//! om-kernel watch --uid N [--uid N]...     events as JSON lines, until --seconds or a closed pipe
mod event;
mod probes;
mod selftest;

use std::io::Write;
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn usage() -> ! {
    eprintln!("om-kernel check\nom-kernel watch --uid N [--uid N]... [--seconds S] [--kinds open,connect,...] [--out FILE] [--max-mb M]");
    std::process::exit(2)
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_: i32) {
    STOP.store(true, Ordering::Relaxed);
}

fn main() {
    // A reader that leaves ends the watch: writing then fails instead of killing us in the middle.
    // And being asked to stop ends it with its summary and without leaving probes.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::signal(s, stop as extern "C" fn(i32) as usize);
        }
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("check") => check(),
        Some("watch") => watch(&args[1..]),
        _ => usage(),
    };
    if let Err(e) = result {
        println!("{{\"error\":{}}}", event::quote(&probes::chain(&*e)));
        std::process::exit(1);
    }
}

fn check() -> probes::Result<()> {
    let mut engine = probes::Engine::new()?;
    let seen = engine.start(probes::KINDS)?;
    println!("{}", probes::report(&seen));
    Ok(())
}

struct Options {
    uids: Vec<u32>,
    kinds: Vec<probes::Kind>,
    seconds: u64,
    out: Option<String>,
    max_bytes: u64,
}

fn options(args: &[String]) -> Options {
    let mut o = Options { uids: Vec::new(), kinds: probes::KINDS.to_vec(), seconds: u64::MAX, out: None, max_bytes: u64::MAX };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let value = it.next().unwrap_or_else(|| usage());
        let number = || value.parse::<u64>().unwrap_or_else(|_| usage());
        match a.as_str() {
            "--uid" => o.uids.push(value.parse().unwrap_or_else(|_| usage())),
            "--seconds" => o.seconds = number(),
            "--kinds" => o.kinds.retain(|k| value.split(',').any(|v| v == k.name())),
            "--out" => o.out = Some(value.clone()),
            "--max-mb" => o.max_bytes = number().saturating_mul(1 << 20),
            _ => usage(),
        }
    }
    if o.uids.is_empty() || o.uids.len() > 1000 || o.kinds.is_empty() {
        usage()
    }
    o
}

/// With --out it goes on by itself, whatever happens to who started it, and tells its number. The
/// file has to exist: it keeps its owner, and a link in its place is refused.
fn detach(path: &str) -> probes::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new().append(true).custom_flags(libc::O_NOFOLLOW).open(path)?;
    if !file.metadata()?.is_file() {
        return Err("not a file".into());
    }
    file.set_len(0)?;
    unsafe {
        match libc::fork() {
            -1 => return Err(std::io::Error::last_os_error().into()),
            0 => {}
            child => {
                println!("{{\"kind\":\"started\",\"pid\":{child}}}");
                std::process::exit(0)
            }
        }
        libc::setsid();
        let nothing = libc::open(c"/dev/null".as_ptr(), libc::O_RDWR);
        libc::dup2(nothing, 0);
        libc::dup2(file.as_raw_fd(), 1);
        libc::dup2(nothing, 2);
        if nothing > 2 {
            libc::close(nothing);
        }
    }
    Ok(())
}

fn watch(args: &[String]) -> probes::Result<()> {
    let o = options(args);
    if let Some(path) = &o.out {
        detach(path)?;
    }
    let mut engine = probes::Engine::new()?;
    let seen = engine.start(&o.kinds)?;
    let mut out = Output { to: std::io::BufWriter::new(std::io::stdout().lock()), left: o.max_bytes };
    out.line(&probes::report(&seen))?;
    out.to.flush()?;
    for uid in &o.uids {
        engine.follow(*uid)?;
    }
    let (began, mut told) = (Instant::now(), Instant::now());
    let mut calls = std::collections::HashMap::new();
    let mut closed = libc::pollfd { fd: std::io::stdout().as_raw_fd(), events: 0, revents: 0 };
    let mut why = "time";
    while began.elapsed().as_secs() < o.seconds {
        let mut failed = false;
        let lost = engine.poll(Duration::from_millis(200), |e| failed |= out.line(&e.to_json()).is_err())?;
        if lost > 0 {
            out.line(&format!("{{\"kind\":\"lost\",\"count\":{lost}}}"))?;
        }
        // How often it has called each method so far, when that changed.
        if told.elapsed() >= Duration::from_secs(1) {
            told = Instant::now();
            tell_calls(&mut engine, &mut calls, &mut out)?;
        }
        let gone = unsafe { libc::poll(&mut closed, 1, 0) } > 0 && closed.revents & libc::POLLERR != 0;
        if gone || failed || out.to.flush().is_err() {
            return Ok(());
        }
        if STOP.load(Ordering::Relaxed) {
            why = "asked";
            break;
        }
        if out.left == 0 {
            why = "size";
            break;
        }
    }
    for uid in &o.uids {
        engine.unfollow(*uid);
    }
    out.left = out.left.max(1 << 20);
    tell_calls(&mut engine, &mut calls, &mut out)?;
    out.line(&format!("{{\"kind\":\"end\",\"why\":\"{why}\"}}"))?;
    out.to.flush()?;
    Ok(())
}

struct Output<W: Write> {
    to: W,
    left: u64,
}

impl<W: Write> Output<W> {
    /// A whole line or none: what does not fit any more is not told.
    fn line(&mut self, line: &str) -> std::io::Result<()> {
        let size = line.len() as u64 + 1;
        if size > self.left {
            self.left = 0;
            return Ok(());
        }
        self.left -= size;
        writeln!(self.to, "{line}")
    }
}

fn tell_calls<W: Write>(
    engine: &mut probes::Engine,
    told: &mut std::collections::HashMap<(u32, u32, String), u64>,
    out: &mut Output<W>,
) -> probes::Result<()> {
    for call in engine.binder()? {
        let last = told.entry((call.uid, call.code, call.interface.clone())).or_insert(0);
        // The table forgets what is not used, and then it counts from 0 again.
        if *last != call.count {
            *last = call.count;
            out.line(&call.to_json())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_lines_within_the_limit() {
        let mut o = Output { to: Vec::new(), left: 8 };
        for l in ["abc", "de", "too long", "f"] {
            o.line(l).unwrap();
        }
        assert_eq!((o.to, o.left), (b"abc\nde\n".to_vec(), 0));
    }
}
