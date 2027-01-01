# om-mem-kmod v0.2.0 (Strictly Read-Only GKI Memory & Process Reader)

Optional Linux/Android GKI kernel module accelerating `native/om-mem` on rooted devices whose kernel allows loading matching modules (e.g. KernelSU / custom GKI kernels).

## Security & Scope
- **Strictly read-only:** no write, patch, inject, or hooking ioctls (`FOLL_WRITE` is never used).
- **Access control:** `/dev/om_mem` (`0600`, `root:root`), `CAP_SYS_PTRACE` checked on `open()` and every `ioctl()`.
- **No exploit loaders / no evasion:** must be built cleanly against the matching official GKI KMI branch (`vermagic` + `MODVERSIONS`).

## 10 Read-Only IOCTLs (ABI v2)
1. `OM_MEM_IOC_INFO` — ABI version, flags, `page_size`, safety caps.
2. `OM_MEM_IOC_MAPS` — direct VMA walk (`maple_tree` 6.1+ / list 5.15) into binary structs.
3. `OM_MEM_IOC_READ` — bounded read-only copy via `get_user_pages_remote` + ARM64 TBI untag.
4. `OM_MEM_IOC_CHAIN` — single-ioctl pointer chain resolution (up to 32 hops).
5. `OM_MEM_IOC_SCAN` — zero-copy AOB scanner (`kmap_local_page` + rare-byte anchor + asm `memchr`).
6. `OM_MEM_IOC_PROCS` — process list (`PID`, `PPID`, `TGID`, `UID/GID`, `comm`, state, `prio/nice`, threads, `oom_score_adj`, CPU time, `RSS`, `CapEff`).
7. `OM_MEM_IOC_THREADS` — per-process thread list (`TID`, `comm`, state, `prio/nice`, `last_cpu`, CPU time).
8. `OM_MEM_IOC_FDS` — open file descriptors (`fd`, type, `flags`, `mode`, `pos`, `inode`, `d_path`).
9. `OM_MEM_IOC_PROC_INFO` — atomic snapshot of `RSS` (anon/file/shmem), `swap`, page faults, `CapEff`, I/O counters, and namespace inodes.
10. `OM_MEM_IOC_SYSINFO` — `utsname`, uptime, RAM/buffer metrics, `page_size`, online CPUs.

## Build (out-of-tree)
```sh
make KDIR=/path/to/gki-kernel-build
```
Validated in CI (`om-mem-kmod.yml`) across:
- `android13-5.15`, `android14-6.1`, `android15-6.6`, `android16-6.12`, `android17-6.18` (ARM64)
- Host Linux `7.0` (`ubuntu-24.04`)
