# Integration classification (2026-12-21)

Every landed unit falls into exactly one
class. A host test passing does **not**
promote a unit to upstream equivalence, and
a matrix pass does **not** prove runtime
integration of the unit's semantics. This
document is the authoritative distinction;
`PROGRESS.md` entries are shorthand for it.

## Class A — runtime-integrated

Wired into the payload, boot-visible or
syscall-live, gated by the 20-boot matrix.

- F-era boot chain: initrd, printk, page/zone/
  sparsemem, buddy, initcalls, clocksource/
  timekeeping, IRQ substrate + live interrupts,
  kobject/driver model, resources/PCI, ACPI
  scan + `_CRS`, serial/8250 console lifecycle,
  i8042/serio/atkbd/psmouse, VT/vgacon,
  AHCI + scsi/sr/cdrom/sg, genl/taskstats,
  firmware search, initmem, `Run /init`,
  percpu, NODE_DATA, fixed events, GSIA/GSIG,
  timer wheel, loadavg, jiffies64, console
  blanking/switch, resource walk/adjust/
  split/seqdump, kbd ioctls, consolemap,
  faux device, devid-auto, cpu/memory↔node
  links, input repeat, selection, ACPI
  processor scan (proc-core/info/add/_PDC/_OSC/
  _CST, IOAPIC, shrinker, CPPC/perflib/
  throttling/tpc/FADT/PTC, C-state, `_LPI`,
  thermal, fan, battery, AC adapter,
  reeval/PPC/perf/bm-check/power-exit/cpuidle/
  hotplug/notify/soft-cpu/start/stop/
  driver-init/driver-exit/tsd-coord/hotadd/
  pblk/add-paths/throttle-init/ids-walk/
  cst-claim).
- `devtmpfs_init` (payload L153, `fs-core`).
- `kernel/syscall` dispatch for the init era
  (write, uname, getpid/gettid/getuid/getgid/
  geteuid/getegid/getppid/getsid/getpgid, iopl,
  reboot, exit→panic).

## Class B — host-tested upstream-equivalent models

Semantics verified against the pinned source
(and, where available, differential oracles),
but **not** wired into the payload runtime.
Valid host models; payload integration is a
separate, still-open obligation.

- `mm/mmap` VMA model: `do_mmap`, `do_mmap_file`,
  `do_munmap`, `do_mprotect`, `do_mremap`,
  `do_madvise`, `do_mlock`/`do_munlock`, `do_brk`,
  `remap_file_pages`, `vm_mmap`, `get_unmapped_area`
  (top-down, `MAP_32BIT`, `MAP_ABOVE4G`),
  `mmap_region` merge. *Below the 64-VMA cap
  only — see Class C.*
- `fs-core` syscall layer: open, dentry_open,
  filename_create, read/write, truncate,
  llseek, stat/statx/statfs, mknod, symlink,
  rename/rename_at2, link, access, chmod,
  chown, utimes/futimens, xattr, fcntl, dup,
  close/close_range, pipe, eventfd, timerfd,
  signalfd, epoll/epoll_ctl, inotify, readlink,
  readv, ioctl, ksys_*, fsync, fallocate,
  sync_file_range, attr_privs, notify,
  do_truncate, copy_file_range, sendfile,
  splice, fadvise, chdir/fchdir/getcwd,
  ksys_ftruncate/ksys_truncate/ksys_fsync.
- `lib/bitmap`: word ops, arr32, `bitmap_parse`,
  `bitmap_parselist`, `%*pb`/`%*pbl` formatters,
  shifts, replace/intersects/subset.
- `fs/binfmt-elf`: ELF parse + initial stack.
- `lib/rbtree`, `lib/list`, `lib/llist`,
  `lib/xarray` (model environment).

## Class C — host-tested partial models

Recorded deviations, seams, or structural
substitutes. **Not** upstream-equivalent
until the listed obligation lands.

| Area | Deviation / seam |
|---|---|
| fs-core tables | Fixed capacities: 64 inodes, 128 dentries, 16 superblocks, 16 mounts, 32 files, 64 fds. Exhaustion returns honest `-ENOMEM`/`-EMFILE` (tested). Upstream allocates dynamically (slab/kmalloc). |
| `mm/mmap` | 64-entry sorted VMA array instead of the dynamic Maple Tree; semantics identical below the cap. |
| Dentry names | Fixed `[u8; 256]` array; upstream uses inline/external `qstr` allocation. Capacity covers `NAME_MAX` (255). |
| Security / POSIX ACL | Hooks are 0-seams; ACL evaluation falls through to ugo bits (`-EAGAIN` model). |
| RCU / locking | No RCU read-side or lock ordering in host models; single-CPU era assumption. |
| Page cache / writeback | `WILLNEED`/`DONTNEED`, `fsync` hooks, `splice` blocking waits are seams. |
| `do_splice` | Blocking waits not modeled (empty/full → `-EAGAIN`). |
| `remap_file_pages` | Backing file assumed `FMODE_READ\|FMODE_WRITE`. |
| `do_getcwd` | Depth cap 32 → `-ENAMETOOLONG` (upstream `PATH_MAX`). |
| `ksys_truncate` | No userspace-string `filename_lookup` (hook); `-ESTALE` retry unreachable while `vfs_truncate` never returns `-ESTALE`. |
| `kernel/exit` | Stack-usage check only; no `do_exit` lifecycle. |
| `lib/xarray` | Model environment (`XaEnv`), not the full `xa_store`/`xa_load` node tree. |

## Foundational obligations (blocking for Class B → A)

1. **Dynamic allocation**: integrate the SLUB
   model into the payload and migrate fs-core
   tables and the VMA list off fixed arrays.
   Do not enlarge the arrays as a substitute.
2. **Security model**: LSM hook surface and
   POSIX ACL evaluation, replacing the
   fall-through seams.
3. **RCU/locking**: read-side protection and
   lock ordering for shared structures.
4. **Runtime integration**: wire Class B
   units into the payload behind the same
   matrix gates, one dependency-ready unit
   at a time.
