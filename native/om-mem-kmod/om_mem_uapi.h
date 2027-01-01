/* SPDX-License-Identifier: GPL-2.0 WITH Linux-syscall-note */
/*
 * Stable binary UAPI for the read-only OpenManager GKI memory & process reader (om_mem_kmod).
 *
 * Strictly read-only: there are NO write, patch, inject, or hook commands.
 */
#ifndef _OM_MEM_UAPI_H
#define _OM_MEM_UAPI_H

#ifdef __KERNEL__
#include <linux/types.h>
#include <linux/ioctl.h>
#else
#include <stdint.h>
#include <sys/ioctl.h>
typedef uint8_t  __u8;
typedef int32_t  __s32;
typedef uint32_t __u32;
typedef uint64_t __u64;
#endif

#define OM_MEM_DEVICE_NAME   "om_mem"
#define OM_MEM_ABI_VERSION   2U

/* Hard safety caps to prevent watchdog stalls or unbounded kernel memory use. */
#define OM_MEM_MAX_READ      (4U * 1024U * 1024U)   /* 4 MiB per read ioctl */
#define OM_MEM_MAX_MAPS      8192U                  /* VMA entries per call */
#define OM_MEM_MAX_DEPTH     32U                    /* pointer chain hops   */
#define OM_MEM_MAX_PAT       256U                   /* AOB pattern length   */
#define OM_MEM_MAX_HITS      4096U                  /* matches per scan     */
#define OM_MEM_MAX_SCAN      (256ULL * 1024ULL * 1024ULL) /* 256 MiB per scan */
#define OM_MEM_PATH_MAX      192U
#define OM_MEM_COMM_LEN      16U
#define OM_MEM_MAX_PROCS     4096U
#define OM_MEM_MAX_THREADS   4096U
#define OM_MEM_MAX_FDS       4096U
#define OM_MEM_UTS_LEN       65U

/* VMA permission flags (mirrors VM_READ/WRITE/EXEC/MAYSHARE). */
#define OM_VMA_READ          (1U << 0)
#define OM_VMA_WRITE         (1U << 1)
#define OM_VMA_EXEC          (1U << 2)
#define OM_VMA_SHARED        (1U << 3)
#define OM_VMA_ANON          (1U << 4)

/* File descriptor type codes. */
#define OM_FD_UNKNOWN        0U
#define OM_FD_REG            1U
#define OM_FD_DIR            2U
#define OM_FD_CHR            3U
#define OM_FD_BLK            4U
#define OM_FD_FIFO           5U
#define OM_FD_SOCK           6U
#define OM_FD_LINK           7U

/* Info flags. */
#define OM_INFO_READ_ONLY    (1U << 0)
#define OM_INFO_GUP_ZEROCOPY (1U << 1)
#define OM_INFO_ARM64_UNTAG  (1U << 2)
#define OM_INFO_PROC_INSPECT (1U << 3)

/* Fixed-size structs: natural 8-byte alignment, no pointers in ABI. */

struct om_mem_info {
	__u32 abi_version;
	__u32 flags;
	__u32 page_size;
	__u32 max_pattern;
	__u32 max_hits;
	__u32 max_depth;
	__u64 max_read_bytes;
	__u64 max_scan_bytes;
};

struct om_mem_vma {
	__u64 start;
	__u64 end;
	__u64 offset;
	__u32 perms;
	__u32 reserved;
	char  path[OM_MEM_PATH_MAX];
};

struct om_mem_maps_req {
	__u32 pid;
	__u32 max_entries;
	__u64 start_addr;   /* cursor for pagination (0 = beginning) */
	__u64 out_vmas;     /* user pointer to struct om_mem_vma[max_entries] */
	__u32 out_count;    /* kernel writes number of entries copied */
	__u32 truncated;    /* 1 if more VMAs exist past out_vmas */
};

struct om_mem_read_req {
	__u32 pid;
	__u32 len;          /* <= OM_MEM_MAX_READ */
	__u64 addr;
	__u64 out_buf;      /* user pointer to u8[len] */
	__u64 out_read;     /* kernel writes exact bytes read */
};

struct om_mem_chain_req {
	__u32 pid;
	__u32 depth;        /* 0..OM_MEM_MAX_DEPTH */
	__u32 ptr_size;     /* 4 or 8 */
	__u32 reserved;
	__u64 base;
	__u64 offsets[OM_MEM_MAX_DEPTH]; /* signed int64 stored as u64 */
	__u64 out_addr;     /* final resolved address */
	__u32 out_steps;    /* hops completed before error/end */
	__u32 out_ok;       /* 1 if full chain resolved */
};

struct om_mem_scan_req {
	__u32 pid;
	__u32 pat_len;      /* 1..OM_MEM_MAX_PAT */
	__u32 max_hits;     /* 1..OM_MEM_MAX_HITS */
	__u32 required_perms; /* e.g. OM_VMA_READ (0 = all readable) */
	__u64 start_addr;
	__u64 end_addr;     /* 0 = end of user address space */
	__u8  pattern[OM_MEM_MAX_PAT];
	__u8  mask[OM_MEM_MAX_PAT]; /* 0xFF = exact byte, 0x00 = wildcard */
	__u64 out_hits;     /* user pointer to u64[max_hits] */
	__u32 out_count;    /* kernel writes hit count */
	__u32 truncated;    /* 1 if stopped at max_hits or OM_MEM_MAX_SCAN */
	__u64 out_bytes_scanned;
	__u64 out_pages_skipped;
};

/* v0.2.0: Process list, threads, open FDs, atomic process info, and global sysinfo. */

struct om_mem_proc_entry {
	__u32 pid;
	__u32 ppid;
	__u32 tgid;
	__u32 uid;
	__u32 gid;
	__u32 nr_threads;
	__s32 prio;
	__s32 nice;
	__s32 oom_score_adj;
	__u32 state;        /* ASCII state char: 'R', 'S', 'D', 'Z', 'T', ... */
	__u64 utime_ns;
	__u64 stime_ns;
	__u64 rss_bytes;
	__u64 cap_eff;
	char  comm[OM_MEM_COMM_LEN];
};

struct om_mem_procs_req {
	__u32 max_entries;  /* 1..OM_MEM_MAX_PROCS */
	__u32 out_count;
	__u64 out_procs;    /* user pointer to struct om_mem_proc_entry[max_entries] */
	__u32 truncated;
	__u32 reserved;
};

struct om_mem_thread_entry {
	__u32 tid;
	__s32 prio;
	__s32 nice;
	__u32 state;        /* ASCII state char */
	__u32 last_cpu;
	__u32 reserved;
	__u64 utime_ns;
	__u64 stime_ns;
	char  comm[OM_MEM_COMM_LEN];
};

struct om_mem_threads_req {
	__u32 pid;
	__u32 max_entries;  /* 1..OM_MEM_MAX_THREADS */
	__u64 out_threads;  /* user pointer to struct om_mem_thread_entry[max_entries] */
	__u32 out_count;
	__u32 truncated;
};

struct om_mem_fd_entry {
	__u32 fd;
	__u32 fd_type;      /* OM_FD_* */
	__u32 flags;        /* f_flags */
	__u32 mode;         /* f_mode */
	__u64 pos;          /* f_pos */
	__u64 inode;        /* i_ino */
	char  path[OM_MEM_PATH_MAX];
};

struct om_mem_fds_req {
	__u32 pid;
	__u32 max_entries;  /* 1..OM_MEM_MAX_FDS */
	__u32 start_fd;     /* cursor for pagination (0 = beginning) */
	__u32 out_count;
	__u64 out_fds;      /* user pointer to struct om_mem_fd_entry[max_entries] */
	__u32 truncated;
	__u32 reserved;
};

struct om_mem_proc_info {
	__u32 pid;
	__u32 ppid;
	__u32 tgid;
	__u32 uid;
	__u32 gid;
	__u32 nr_threads;
	__s32 prio;
	__s32 nice;
	__s32 oom_score_adj;
	__u32 state;
	__u64 cap_eff;
	__u64 utime_ns;
	__u64 stime_ns;
	__u64 start_boottime_ns;
	__u64 rss_anon_bytes;
	__u64 rss_file_bytes;
	__u64 rss_shmem_bytes;
	__u64 swap_bytes;
	__u64 min_flt;
	__u64 maj_flt;
	__u64 io_rchar;
	__u64 io_wchar;
	__u64 io_read_bytes;
	__u64 io_write_bytes;
	__u32 ns_uts;
	__u32 ns_ipc;
	__u32 ns_pid;
	__u32 ns_net;
	__u32 ns_cgroup;
	__u32 reserved;
	char  comm[OM_MEM_COMM_LEN];
};

struct om_mem_sysinfo {
	__u64 uptime_sec;
	__u64 total_ram_bytes;
	__u64 free_ram_bytes;
	__u64 shared_ram_bytes;
	__u64 buffer_ram_bytes;
	__u64 total_swap_bytes;
	__u64 free_swap_bytes;
	__u32 page_size;
	__u32 num_cpus;
	char  release[OM_MEM_UTS_LEN];
	char  machine[OM_MEM_UTS_LEN];
	char  reserved[6];  /* pad to multiple of 8 bytes */
};

#define OM_MEM_IOC_MAGIC     'O'
#define OM_MEM_IOC_INFO      _IOR(OM_MEM_IOC_MAGIC,  0x01, struct om_mem_info)
#define OM_MEM_IOC_MAPS      _IOWR(OM_MEM_IOC_MAGIC, 0x02, struct om_mem_maps_req)
#define OM_MEM_IOC_READ      _IOWR(OM_MEM_IOC_MAGIC, 0x03, struct om_mem_read_req)
#define OM_MEM_IOC_CHAIN     _IOWR(OM_MEM_IOC_MAGIC, 0x04, struct om_mem_chain_req)
#define OM_MEM_IOC_SCAN      _IOWR(OM_MEM_IOC_MAGIC, 0x05, struct om_mem_scan_req)
#define OM_MEM_IOC_PROCS     _IOWR(OM_MEM_IOC_MAGIC, 0x06, struct om_mem_procs_req)
#define OM_MEM_IOC_THREADS   _IOWR(OM_MEM_IOC_MAGIC, 0x07, struct om_mem_threads_req)
#define OM_MEM_IOC_FDS       _IOWR(OM_MEM_IOC_MAGIC, 0x08, struct om_mem_fds_req)
#define OM_MEM_IOC_PROC_INFO _IOWR(OM_MEM_IOC_MAGIC, 0x09, struct om_mem_proc_info)
#define OM_MEM_IOC_SYSINFO   _IOR(OM_MEM_IOC_MAGIC,  0x0A, struct om_mem_sysinfo)

#endif /* _OM_MEM_UAPI_H */
