//! Putting the rules in the kernel and taking them out, with the tools of the system.
//!
//! If anything fails the kernel keeps what it had, and what it had never blocks loopback or root.

use crate::exec;
use crate::policy::{Mode, Policy};
use crate::rules::{self, Current, Family, Logs};
use crate::sockets::{self, Addresses};
use crate::sys;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::IpAddr;

const FAMILIES: [Family; 2] = [Family::V4, Family::V6];
/// Somebody else (netd) may change the table between reading it and writing it: then the write
/// fails whole, and it is read again.
const ATTEMPTS: usize = 3;
/// The same, for each way of writing down what happens. A kernel that does not have it (xt_LOG,
/// xt_limit, xt_conntrack) refuses the script whole: then with less, and at last without any.
const LOG_ATTEMPTS: usize = 2;
const NO_BLOCKLIST: &str = "the addresses of blocked_cidrs_file are not blocked";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Backend {
    Iptables,
    Nft,
}

impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Backend::Iptables => "iptables",
            Backend::Nft => "nft",
        }
    }
}

pub struct Status {
    pub active: bool,
    pub backend: Option<Backend>,
    pub mode: Mode,
    pub rules: usize,
    pub logs: bool,
}

pub struct Applied {
    pub backend: Backend,
    pub rules: usize,
    /// What is blocked can be told later.
    pub logs: bool,
    pub ipv6: bool,
    /// Those with their blocked addresses in the kernel.
    blocklists: Vec<Family>,
    pub warnings: Vec<String>,
}

fn has_ipv6() -> bool {
    sys::exists("/proc/net/if_inet6")
}

fn read(family: Family) -> Result<Current, String> {
    let program = exec::find(family.save()).ok_or_else(|| format!("there is no {}", family.save()))?;
    Ok(Current::read(&exec::run(&program, &["-t", "filter"], "")?, family))
}

/// Gives a script to iptables-restore, waiting if another program is using the tables.
fn restore(family: Family, script: &str) -> Result<(), String> {
    let program = exec::find(family.restore()).ok_or_else(|| format!("there is no {}", family.restore()))?;
    let waiting = exec::run(&program, &["--noflush", "--wait=5"], script);
    let result = match waiting {
        // The oldest ones cannot wait.
        Err(e) if e.contains("option") => exec::run(&program, &["--noflush"], script),
        other => other,
    };
    result.map(|_| ())
}

/// Returns how many rules there are, and whether they write down what they block. With `blocklist`,
/// they also look at the set of blocked addresses.
fn install(policy: &Policy, family: Family, blocklist: bool) -> Result<(usize, bool), String> {
    install_with(policy, family, blocklist, || read(family), |script| restore(family, script))
}

fn install_with(
    policy: &Policy,
    family: Family,
    blocklist: bool,
    mut read: impl FnMut() -> Result<Current, String>,
    mut restore: impl FnMut(&str) -> Result<(), String>,
) -> Result<(usize, bool), String> {
    let mut failure = String::new();
    for logs in Logs::wanted(policy).and_less() {
        let attempts = if *logs == Logs::Off { ATTEMPTS } else { LOG_ATTEMPTS };
        for _ in 0..attempts {
            let (script, rules) = rules::apply_script(policy, family, &read()?, *logs, blocklist);
            match restore(&script) {
                Ok(()) => return Ok((rules, *logs != Logs::Off)),
                Err(e) => failure = e,
            }
        }
    }
    Err(failure)
}

/// The families that have some address to block.
fn with_blocklist(policy: &Policy) -> Vec<Family> {
    FAMILIES.into_iter().filter(|family| !rules::nets(policy, *family).is_empty()).collect()
}

/// Puts the blocked addresses in the sets of ipset, where the rules look for them.
fn load_sets(policy: &Policy, families: &[Family]) -> Result<(), String> {
    let program = exec::find("ipset").ok_or("there is no ipset")?;
    for family in families {
        exec::run(&program, &["restore", "-exist"], &rules::ipset_script(policy, *family))?;
    }
    Ok(())
}

/// Takes out our sets, except those of `used`. The kernel keeps the ones that some rule looks at.
fn remove_sets(used: &[Family]) -> Result<(), String> {
    let Some(program) = exec::find("ipset") else {
        return Ok(());
    };
    // A kernel without ipset has none.
    let names = exec::run(&program, &["list", "-n"], "").unwrap_or_default();
    for family in FAMILIES {
        for (name, is_used) in [(family.set(), used.contains(&family)), (family.spare_set(), false)] {
            if !is_used && names.lines().any(|line| line.trim() == name) {
                exec::run(&program, &["destroy", name], "")?;
            }
        }
    }
    Ok(())
}

fn remove(family: Family) -> Result<(), String> {
    if exec::find(family.restore()).is_none() {
        return Ok(());
    }
    // Almost always it is as we left it, and one step is enough.
    if restore(family, &rules::clear_script(family, &Current::hooked_once(family))).is_ok() {
        return Ok(());
    }
    let mut failure = String::new();
    for _ in 0..ATTEMPTS {
        let now = match read(family) {
            Ok(now) => now,
            Err(_) if family == Family::V6 && !has_ipv6() => return Ok(()),
            Err(e) => return Err(e),
        };
        if !now.exists {
            return Ok(());
        }
        match restore(family, &rules::clear_script(family, &now)) {
            Ok(()) => return Ok(()),
            Err(e) => failure = e,
        }
    }
    Err(failure)
}

fn nft() -> Option<String> {
    exec::find("nft")
}

fn nft_run(script: &str) -> Result<(), String> {
    let program = nft().ok_or("there is no nft")?;
    exec::run(&program, &["-f", "-"], script).map(|_| ())
}

fn nft_list() -> Option<String> {
    exec::run(&nft()?, &["list", "table", "inet", rules::NFT_TABLE], "").ok()
}

fn nft_remove() -> Result<(), String> {
    match nft_list() {
        Some(_) => nft_run(&rules::nft_clear_script()),
        None => Ok(()),
    }
}

/// Gives nft the whole policy, and with less each time if the kernel refuses it: first without what
/// writes down, and at last without the blocked addresses. nft reads and changes the table in one
/// step, so there is no reason to repeat the same.
fn nft_install(policy: &Policy, mut run: impl FnMut(&str) -> Result<(), String>) -> Result<Applied, String> {
    let blocklists = with_blocklist(policy);
    let mut failure = String::new();
    for blocklist in [true, false] {
        if blocklist && blocklists.is_empty() {
            continue;
        }
        let refused = core::mem::take(&mut failure);
        for logs in Logs::wanted_in_nft(policy).and_less() {
            let (script, rules) = rules::nft_script(policy, *logs, blocklist);
            if let Err(e) = run(&script) {
                failure = e;
                continue;
            }
            let mut warnings = Vec::new();
            if !blocklist && !blocklists.is_empty() {
                warnings.push(format!("{NO_BLOCKLIST}: {refused}"));
            }
            return Ok(Applied {
                backend: Backend::Nft,
                rules,
                logs: rules::nft_has_log(&script),
                ipv6: has_ipv6(),
                blocklists: if blocklist { blocklists } else { Vec::new() },
                warnings,
            });
        }
    }
    Err(failure)
}

fn apply_nft(policy: &Policy) -> Result<Applied, String> {
    let mut applied = nft_install(policy, nft_run)?;
    // The new rules are already there, so there was no gap.
    applied.warnings.extend(FAMILIES.iter().filter_map(|f| remove(*f).err()));
    applied.warnings.extend(remove_sets(&[]).err());
    Ok(applied)
}

fn apply_iptables(policy: &Policy) -> Result<Applied, String> {
    let mut warnings = Vec::new();
    let mut blocklists = with_blocklist(policy);
    if !blocklists.is_empty() {
        if let Err(e) = load_sets(policy, &blocklists) {
            warnings.push(format!("{NO_BLOCKLIST}: {e}"));
            blocklists.clear();
        }
    }
    // The set may be there and what looks at it (xt_set) not. The apps are blocked anyway.
    let mut install = |family: Family, warnings: &mut Vec<String>| {
        if blocklists.contains(&family) {
            let failure = match install(policy, family, true) {
                Err(failure) => failure,
                done => return done,
            };
            blocklists.retain(|f| *f != family);
            let done = install(policy, family, false)?;
            warnings.push(format!("{NO_BLOCKLIST}: {failure}"));
            return Ok(done);
        }
        install(policy, family, false)
    };
    let (mut rules, logs) = install(Family::V4, &mut warnings)?;
    let ipv6 = match install(Family::V6, &mut warnings) {
        Ok((n, _)) => {
            rules += n;
            true
        }
        Err(_) if !has_ipv6() => false,
        Err(e) => {
            warnings.push(format!("IPv6 is not filtered by these rules: {e}"));
            false
        }
    };
    warnings.extend(nft_remove().err());
    warnings.extend(remove_sets(&blocklists).err());
    Ok(Applied { backend: Backend::Iptables, rules, logs, ipv6, blocklists, warnings })
}

/// iptables goes first unless nft was asked for; whichever fails, the other one is tried.
pub fn apply(policy: &Policy, preferred: Backend) -> Result<Applied, String> {
    let engine = |backend| match backend {
        Backend::Iptables => apply_iptables(policy),
        Backend::Nft => apply_nft(policy),
    };
    let other = if preferred == Backend::Nft { Backend::Iptables } else { Backend::Nft };
    let mut applied = match engine(preferred) {
        Ok(applied) => applied,
        Err(first) => match engine(other) {
            Ok(mut applied) => {
                applied.warnings.insert(0, format!("{} was not used: {first}", preferred.name()));
                applied
            }
            Err(second) => return Err(format!("{first}; {second}")),
        },
    };
    applied.warnings.splice(0..0, policy.warnings.iter().cloned());
    // A connection that was already open would only stall: closed, the app knows at once.
    applied.warnings.extend(cut(policy, &applied.blocklists).err());
    Ok(applied)
}

/// Whether the rules of the kernel refuse that address to that UID.
fn is_refused(policy: &Policy, blocklists: &[Family], uid: u32, ip: IpAddr) -> bool {
    let family = if ip.to_canonical().is_ipv6() { Family::V6 } else { Family::V4 };
    blocklists.contains(&family) && policy.refuses(uid, ip)
}

/// Closes the connections that the policy does not let live.
fn cut(policy: &Policy, blocklists: &[Family]) -> Result<(), String> {
    let mut list = sockets::connections()?;
    let addresses = Addresses::read().ok();
    list.retain(|s| {
        policy.blocks(s.uid, addresses.as_ref().and_then(|a| a.iface(s.local.ip())))
            || is_refused(policy, blocklists, s.uid, s.remote.ip())
    });
    if list.is_empty() {
        return Ok(());
    }
    sockets::kill(&list).map(|_| ())
}

pub fn clear() -> Result<(), String> {
    // The sets at the end: they cannot go while a rule looks at them.
    let results = [remove(Family::V4), remove(Family::V6), nft_remove(), remove_sets(&[])];
    let failures: Vec<String> = results.into_iter().filter_map(Result::err).collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

pub fn status() -> Result<Status, String> {
    let mode = |allowlist| if allowlist { Mode::Allowlist } else { Mode::Denylist };
    if let Some(list) = nft_list() {
        let (rules, allowlist) = rules::read_nft(&list);
        let logs = rules::nft_has_log(&list);
        return Ok(Status { active: true, backend: Some(Backend::Nft), mode: mode(allowlist), rules, logs });
    }
    if exec::find(Family::V4.save()).is_none() {
        let backend = nft().map(|_| Backend::Nft);
        return Ok(Status { active: false, backend, mode: Mode::Denylist, rules: 0, logs: false });
    }
    let v4 = read(Family::V4)?;
    let mut rules = v4.rules;
    if let Ok(v6) = read(Family::V6) {
        rules += v6.rules;
    }
    let (active, mode) = (v4.active(), mode(v4.allowlist));
    Ok(Status { active, backend: Some(Backend::Iptables), mode, rules, logs: v4.logs })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;
    use crate::policy::Blocklist;

    fn policy(text: &str) -> Policy {
        Policy::from_json(&parse(text).unwrap()).unwrap()
    }

    const BLOCK: &str = r#"{"mode":"denylist","wifi_blocked":[10147],"mobile_blocked":[10147]}"#;

    #[test]
    fn a_kernel_without_the_log_gets_the_rules_without_it() {
        for family in FAMILIES {
            let mut last = String::new();
            let result = install_with(
                &policy(BLOCK),
                family,
                false,
                || Ok(Current::default()),
                |script| {
                    last = script.into();
                    // What iptables-restore says of xt_LOG or xt_limit when they are not there.
                    if script.contains("-j LOG") || script.contains("-m limit") {
                        return Err("No chain/target/match by that name".into());
                    }
                    Ok(())
                },
            );
            assert_eq!(result, Ok((2, false)));
            assert!(last.contains("--uid-owner 10147 -j REJECT"), "{last}");
        }
    }

    #[test]
    fn the_log_stays_when_the_kernel_has_it() {
        let after = |failures: usize| {
            let mut tries = 0;
            let restore = |_: &str| {
                tries += 1;
                if tries > failures { Ok(()) } else { Err(String::from("the table changed")) }
            };
            install_with(&policy(BLOCK), Family::V4, false, || Ok(Current::default()), restore)
        };
        assert_eq!(after(0), Ok((2, true)));
        // Somebody else changed the table once: that is not a kernel without the log.
        assert_eq!(after(1), Ok((2, true)));
        assert_eq!(after(2), Ok((2, false)));
        assert_eq!(after(LOG_ATTEMPTS + ATTEMPTS), Err("the table changed".into()));
    }

    const CONNECTIONS: &str = r#"{"mode":"denylist","log_connections":true,"wifi_blocked":[10147],"mobile_blocked":[10147]}"#;

    #[test]
    fn the_connections_are_written_down_as_the_kernel_can() {
        // What the kernel does not have, and what is left of the log then.
        for (missing, logs, left) in [
            ("nothing", true, "-m conntrack --ctstate NEW"),
            ("conntrack", true, "-p tcp --syn"),
            ("-j LOG", false, "-j REJECT"),
        ] {
            let mut last = String::new();
            let result = install_with(
                &policy(CONNECTIONS),
                Family::V4,
                false,
                || Ok(Current::default()),
                |script| {
                    last = script.into();
                    if script.contains(missing) { Err("No chain/target/match by that name".into()) } else { Ok(()) }
                },
            );
            assert_eq!(result, Ok((2, logs)), "{missing}");
            assert!(last.contains(left) && last.contains("--uid-owner 10147 -j REJECT"), "{last}");
            assert_eq!(last.contains("OMFW_CON"), logs, "{last}");
        }
    }

    fn with_addresses(text: &str) -> Policy {
        let mut p = policy(text);
        p.blocklist = Blocklist::parse("203.0.113.0/24\n2001:db8::/32", &mut Vec::new());
        p
    }

    #[test]
    fn nft_goes_with_less_when_the_kernel_refuses() {
        let p = with_addresses(CONNECTIONS);
        // What is refused, how many tries it takes, and what stays: the log and the addresses.
        for (missing, tries, logs, blocklist) in [
            ("nothing", 1, true, true),
            ("ct state", 2, true, true),
            ("log prefix", 3, false, true),
            ("flags interval", 4, true, false),
        ] {
            let mut count = 0;
            let applied = nft_install(&p, |script| {
                count += 1;
                if script.contains(missing) { Err(String::from("Operation not supported")) } else { Ok(()) }
            })
            .unwrap();
            assert_eq!((count, applied.logs), (tries, logs), "{missing}");
            assert_eq!(applied.blocklists, if blocklist { FAMILIES.to_vec() } else { Vec::new() }, "{missing}");
            let warnings = [format!("{NO_BLOCKLIST}: Operation not supported")];
            assert_eq!(applied.warnings, if blocklist { &[][..] } else { &warnings[..] }, "{missing}");
        }
        assert_eq!(nft_install(&p, |_| Err("no nf_tables".into())).err(), Some("no nf_tables".into()));
        // As always, when nothing new is asked: only once and without the log.
        let mut count = 0;
        let applied = nft_install(&policy(BLOCK), |_| {
            count += 1;
            Ok(())
        });
        assert!(applied.is_ok_and(|a| !a.logs && a.warnings.is_empty()) && count == 1);
    }

    #[test]
    fn only_what_the_kernel_blocks_is_cut() {
        let p = with_addresses(r#"{"mode":"denylist","self_uid":10123}"#);
        let (v4, mapped) = (IpAddr::from([203, 0, 113, 5]), "::ffff:203.0.113.5".parse().unwrap());
        for ip in [v4, mapped] {
            assert!(is_refused(&p, &FAMILIES, 10147, ip) && is_refused(&p, &[Family::V4], 0, ip));
            assert!(!is_refused(&p, &FAMILIES, 10123, ip) && !is_refused(&p, &[Family::V6], 10147, ip));
        }
        assert!(is_refused(&p, &[Family::V6], 10147, "2001:db8::9".parse().unwrap()));
        assert!(!is_refused(&p, &FAMILIES, 10147, IpAddr::from([1, 1, 1, 1])));
    }

    /// As the next one, with the blocked addresses and the log of the connections. The kernel of a
    /// computer has all of it, so what it refuses is badly written.
    #[test]
    #[ignore = "needs root"]
    #[allow(unsafe_code)]
    fn the_kernel_takes_the_addresses_and_the_connections() {
        // SAFETY: it only moves this thread, and what it starts, to an empty network.
        let alone = unsafe { libc::unshare(libc::CLONE_NEWNET) };
        assert_eq!(alone, 0, "without a network of its own it does not go on");

        let has_ipset = exec::find("ipset").is_some();
        for text in [CONNECTIONS, r#"{"mode":"allowlist","log_connections":true,"self_uid":10123,"wifi_allowed":[10180]}"#] {
            for backend in [Backend::Nft, Backend::Iptables, Backend::Iptables, Backend::Nft] {
                let applied = apply(&with_addresses(text), backend).unwrap();
                let now = status().unwrap();
                assert_eq!((applied.backend, now.backend, now.rules), (backend, Some(backend), applied.rules));
                if backend == Backend::Nft || has_ipset {
                    assert!(applied.warnings.is_empty(), "{:?}", applied.warnings);
                    assert_eq!(applied.blocklists, FAMILIES);
                } else {
                    assert_eq!(applied.warnings, [format!("{NO_BLOCKLIST}: there is no ipset")]);
                }
                assert!(now.active && now.logs && applied.logs);
                let written = match backend {
                    Backend::Nft => nft_list().unwrap(),
                    Backend::Iptables => exec::run(&exec::find("iptables-save").unwrap(), &["-t", "filter"], "").unwrap(),
                };
                assert!(written.contains("OMFW_CON "), "{written}");
                assert_eq!(written.contains("om_fw_blk4"), backend == Backend::Nft || has_ipset, "{written}");
            }
        }
        clear().unwrap();
        assert!(!status().unwrap().active);
        if let Some(ipset) = exec::find("ipset") {
            assert_eq!(exec::run(&ipset, &["list", "-n"], "").unwrap().trim(), "");
        }
    }

    /// The whole cycle with the real kernel. It needs root and iptables, and it runs in a network
    /// of its own that disappears with the test, so the one of the machine is never touched:
    /// sudo -E cargo test --locked -- --ignored
    #[test]
    #[ignore = "needs root"]
    #[allow(unsafe_code)]
    fn the_kernel_takes_the_rules_and_gives_them_back() {
        // SAFETY: it only moves this thread, and what it starts, to an empty network.
        let alone = unsafe { libc::unshare(libc::CLONE_NEWNET) };
        assert_eq!(alone, 0, "without a network of its own it does not go on");

        clear().unwrap();
        assert!(!status().unwrap().active);
        for backend in [Backend::Iptables, Backend::Nft, Backend::Iptables] {
            for (text, mode) in [
                (r#"{"mode":"denylist","wifi_blocked":[10147,10150],"mobile_blocked":[10147]}"#, Mode::Denylist),
                (r#"{"mode":"allowlist","wifi_allowed":[10180],"mobile_allowed":[10180,10181]}"#, Mode::Allowlist),
                (r#"{"mode":"denylist"}"#, Mode::Denylist),
            ] {
                // Twice: over nothing, or over the other engine, and over itself.
                for _ in 0..2 {
                    let applied = apply(&policy(text), backend).unwrap();
                    assert!(applied.warnings.is_empty(), "{:?}", applied.warnings);
                    assert_eq!(applied.backend, backend);
                    let now = status().unwrap();
                    assert!(now.active);
                    assert_eq!((now.backend, now.mode, now.rules), (Some(backend), mode, applied.rules));
                    // The kernel of a computer has the log: if it refuses our line, it is badly
                    // written, and in the phones nobody would notice because the rules go without it.
                    let has_log = backend == Backend::Iptables && text.contains('[');
                    assert_eq!(now.logs, has_log, "{text}");
                    if has_log {
                        assert!(applied.logs);
                        for family in FAMILIES {
                            assert!(read(family).unwrap().logs, "{text}");
                        }
                    }
                }
            }
        }
        // Somebody repeats our jump and puts a rule of theirs before it.
        restore(Family::V4, "*filter\n-A OUTPUT -j OM_FW_OUT\n-I OUTPUT 1 -p icmp -j ACCEPT\nCOMMIT\n").unwrap();
        apply(&policy(r#"{"mode":"denylist"}"#), Backend::Iptables).unwrap();
        let now = read(Family::V4).unwrap();
        let (script, _) = rules::apply_script(&policy(r#"{"mode":"denylist"}"#), Family::V4, &now, Logs::Blocked, false);
        assert!(!script.contains("OUTPUT"), "the jump is once and first: {script}");
        restore(Family::V4, "*filter\n-A OUTPUT -j OM_FW_OUT\nCOMMIT\n").unwrap();

        clear().unwrap();
        for family in FAMILIES {
            assert!(!read(family).unwrap().exists);
        }
        assert!(nft_list().is_none());
        clear().unwrap();
    }
}
