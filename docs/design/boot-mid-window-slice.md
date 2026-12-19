# Boot mid-window slice — start_kernel L104–L115 (M-B.24 design)

Frozen baseline: Linux v7.3.9 `d88db0afbbce` (all citations against the
read-only reference checkout). Golden target: `tests/golden/
reference-{defconfig,m256,m512}-boot.log` lines **104–115**
(`reference-m4096` : 109–120) — the 12-line window verified
byte-identical across all four goldens (message bodies after the
timestamp prefix; `cmp` at design time). The window sits between the
already-modeled SLUB banner (L103) and the Memory: line (L152, the M-B.5c
window) in golden order; chronologically it is the start_kernel stretch
`sched_init → rcu_init → init_IRQ → srcu_init → time_init`
(init/main.c:1075/1095/1107/1111/1116 at the pinned baseline).

## 1. The emission targets (exact bytes, message bodies)

```
L104 Dynamic Preempt: lazy
L105 rcu: Preemptible hierarchical RCU implementation.
L106 rcu: \tRCU event tracing is enabled.
L107 rcu: \tRCU restricting CPUs from NR_CPUS=64 to nr_cpu_ids=4.
L108 \tTrampoline variant of Tasks RCU enabled.
L109 \tTracing variant of Tasks RCU enabled.
L110 rcu: RCU calculated value of scheduler-enlistment delay is 100 jiffies.
L111 rcu: Adjusting geometry for rcu_fanout_leaf=16, nr_cpu_ids=4
L112 RCU Tasks: Setting shift to 2 and lim to 1 rcu_task_cb_adjust=1 rcu_task_cpu_ids=4.
L113 NR_IRQS: 4352, nr_irqs: 456, preallocated irqs: 16
L114 rcu: srcu_init: Setting srcu_struct sizes based on contention.
L115 clocksource: jiffies: mask: 0xffffffff max_cycles: 0xffffffff, max_idle_ns: 1911260446275000 ns
```

(`\t` = literal TAB; L108/109 bodies START with TAB and carry **no**
`rcu: ` prefix — tasks.h is compiled into update.c, which defines no
pr_fmt; L105–107/110/111/114 get `rcu: ` from tree.c/srcutree.c pr_fmt;
L115 gets `clocksource: ` = KBUILD_MODNAME, clocksource.c:8.)

## 2. Site map + derivations (pinned config: CONFIG_PREEMPT_DYNAMIC=y
PREEMPT_LAZY=y PREEMPT_RCU=y RCU_TRACE=y TASKS_RCU=y TASKS_TRACE_RCU=y
!TASKS_RUDE_RCU !RCU_BOOST !PROVE_RCU NR_CPUS=64 HZ=1000 RCU_FANOUT=64
(default, 64-bit) RCU_FANOUT_LEAF=16 (default) !SRCU_SMALL X86_IO_APIC=y
PCI_MSI=y; fixed VM: -smp 4 (nr_cpu_ids=4), q35 IOAPIC 24 pins,
QEMU 11.1.4)

### L104 — sched/core.c `__sched_dynamic_update` case `preempt_dynamic_lazy`
- :8109 `pr_info("Dynamic Preempt: lazy\n")` (mode != mode gate :8108);
  caller `preempt_dynamic_init` :8136-8148 → `IS_ENABLED(CONFIG_PREEMPT_LAZY)`
  arm :8144, itself called from `sched_init` tail :9209. No cmdline
  override (cmdline = `console=ttyS0 panic=-1`).

### L105–L107 — tree_plugin.h `rcu_bootup_announce` (:121-126) +
`rcu_bootup_announce_oddness` (:44-...)
- L105 :124 (the `CONFIG_PREEMPT_RCU` variant of the announce).
- L106 :48 (`IS_ENABLED(CONFIG_RCU_TRACE)`).
- Between them the remaining oddness gates are all FALSE at the pinned
  config (64-bit fanout default 64 → no "non-default" line;
  `RCU_NUM_LVLS`=2 < 4; `RCU_FANOUT_LEAF==16`; boot `rcu_fanout_leaf`
  untouched) — emitted conditionally in the payload model.
- L107 :68 `nr_cpu_ids != NR_CPUS` → `"\tRCU restricting CPUs from
  NR_CPUS=%d to nr_cpu_ids=%u.\n"` (4 ≠ 64).
- rcupdate_announce_bootup_oddness (update.c:685-697) emits NOTHING here
  (rcu_normal/rcu_expedited/stall defaults) then calls
  rcu_tasks_bootup_oddness.

### L108–L109 — tasks.h `rcu_tasks_bootup_oddness` (:695-719)
- :709 `"\tTrampoline variant of Tasks RCU enabled.\n"` (CONFIG_TASKS_RCU);
  :712 RUDE **absent** (config); :715 `"\tTracing variant of Tasks RCU
  enabled.\n"` (CONFIG_TASKS_TRACE_RCU).

### L110 — tree.c `adjust_jiffies_till_sched_qs` (:451-477) via
`rcu_init_geometry` :4870 (called before the geometry print — golden
order 110 < 111 confirms)
- `RCU_JIFFIES_TILL_FORCE_QS = 1 + (HZ > 250) + (HZ > 500)` (tree.h:310)
  = **3**; `RCU_JIFFIES_FQS_DIV = 256` (tree.h:314);
  `d = 3 + 4/256 = 3` (:4865); first/next fqs defaults = d;
  `j = 3 + 2*3 = 9 < HZ/10 + 4/256 = 100` → **j = 100** (:471-474).

### L111 — tree.c `rcu_init_geometry` (:4873-4877)
- gate `!(rcu_fanout_leaf == RCU_FANOUT_LEAF && nr_cpu_ids == NR_CPUS)`
  → 4 ≠ 64 emits: `"Adjusting geometry for rcu_fanout_leaf=%d,
  nr_cpu_ids=%u\n"` = (16, 4). (The tree-recomputation tail after the
  print produces NO output — rcu_capacity loop + "RCU hierarchy" only
  under `dump_tree`.)

### L112 — tasks.h `cblist_init_generic` (:252-300) via
`tasks_cblist_init_generic` (rcu_init tail; :1573-1585 — ONLY the
trampoline flavor: the CONFIG_TASKS_RUDE arm is absent, and the TRACE
flavor's cblist is NOT initialized here — the golden shows exactly one
"Setting shift" line in the boot)
- `rcu_task_enqueue_lim < 0` → lim=1, `rcu_task_cb_adjust=true` (:257-260);
- the per-cpu loop over `for_each_possible_cpu` (0..=3) → `maxcpu=3`,
  `rcu_task_cpu_ids = 4` (:284); lim stays 1 (1 ≤ 4);
- `shift = ilog2(4/1) = 2`; `((4-1) >> 2) = 0 >= 1`? NO → no bump (:286-288);
- :296 `"%s: Setting shift to %d and lim to %d rcu_task_cb_adjust=%d
  rcu_task_cpu_ids=%d.\n"` with rtp->name = "RCU Tasks".
- The `rtpcp_array = kzalloc_objs(...)` + `INIT_WORK`/`INIT_LIST_HEAD`
  legs are NOT modeled (the cblist itself is Phase-3 RCU-internal state;
  the window emits the print derived from the arithmetic only — boundary
  B-24-2 below).

### L113 — kernel/irq/irqdesc.c `early_irq_init` (:552-562)
- `"NR_IRQS: %d, nr_irqs: %d, preallocated irqs: %d\n"` = (NR_IRQS,
  total_nr_irqs, arch_probe_nr_irqs()).
- `NR_IRQS` (irq_vectors.h:135-140, PCI_MSI&&IO_APIC):
  `256 + max(64*NR_CPUS=4096, 32*MAX_IO_APICS=32*128=4096)` = **4352**
  (apicdef.h:151-154 — x86_64 MAX_IO_APICS 128).
- `arch_probe_nr_irqs` (arch/x86/kernel/apic/vector.c:717-741):
  total = 4352 > `NR_VECTORS * nr_cpu_ids` = 1024 → total = 1024 (:721-722);
  `nr = (gsi_top + nr_legacy_irqs()) + 8*nr_cpu_ids` = (24+16)+32 = 72;
  PCI_MSI leg (:726-733): gsi_top(24) > NR_IRQS_LEGACY(16) →
  `nr += gsi_top * 16` = 384 → **456** (456 < 1024 → total = 456);
  return `legacy_pic->probe()` = **16** (legacy_pic.c default PIC — 16
  i8259 lines; :741).
- **gsi_top = 24** (io_apic.c:163,0 init; :2749-2750
  `mp_register_ioapic` sets `gsi_top = gsi_end + 1`): the q35 MADT
  IOAPIC's 24 pins (0..23) — a FIXED-VM environment constant (same class
  as nr_cpu_ids=4: MADT/emulated-HW-derived, anchored by the golden's
  ACPI INT_SRC_OVR/global_irq records; the payload does not parse the
  MADT).
- The desc-allocation loop + xarray legs after the print are NOT modeled
  (boundary B-24-3).

### L114 — srcutree.c `srcu_init` (:2086-2100)
- `SRCU_SIZING_IS(SRCU_SIZING_AUTO)` (convert_to_big init :61, !SRCU_SMALL)
  and `nr_cpu_ids (4) < big_cpu_lim (128, :65)` → :2096
  `"srcu_init: Setting srcu_struct sizes based on contention.\n"`
  (pr_fmt `rcu: `; `%s` = __func__). The `srcu_init_done = true` leg is
  payload-state-free (flag noted, no consumer in the window).

### L115 — clocksource.c `__clocksource_update_freq_scale` (:1280-1281)
via `time_init → timekeeping_init → clocksource_default_clock`
(timekeeping.c:2081, jiffies.c:63-70) — the FULL registration arithmetic
is the new `rust/kernel/time/clocksource` crate (host-tested):
- mask = CLOCKSOURCE_MASK(32) = 0xffffffff; mult = `TICK_NSEC << JIFFIES_SHIFT`
  = 1_000_000 << 8 = **256000000**, shift = 8 (tick-internal.h:208-213);
- maxadj = `mult*11/100` = **28160000** (clocksource.c:1009-1017, the
  freq==0 leg still sets it — :1306);
- max_cycles = `min(ULLONG_MAX/(mult+maxadj) = 64916751385, mask)` =
  **0xffffffff**;
- max_idle_ns = `((max_cycles*(mult-maxadj)) >> shift) >> 1` =
  (0xffffffff × 227840000 >> 8) >> 1 = 3822520892550000 >> 1 =
  **1911260446275000**;
- format `"%s: mask: 0x%llx max_cycles: 0x%llx, max_idle_ns: %lld ns\n"`
  (the clocksource-list-add/done legs after the print produce no output).

## 3. Payload design

`mb24_start_kernel_window()` in `rust/arch/x86/kernel/kernel-x86-64/src/main.rs`, called
inside the `ferrinux.meminfo` gate immediately after `mb13e_slub_init`
(the emission-position rule = golden order; the reg runs never reach it):

- Inputs: the pinned config constants (module consts, each cited to the
  reference `.config`/Kconfig), `nr_cpu_ids` =
  `slub::init_chain::NR_CPU_IDS` (the MB13e-pinned environment constant —
  single source), and the `rust/kernel/time/clocksource` crate for L115.
- Every line is emitted through the SAME conditional gates as the C
  (the false legs compile out to nothing at runtime) — the byte strings
  are composed from DERIVED values (`dec_width`/`hashlx`), never pasted.
- Boot verification pass (silent on success; the
  `FERRINUX-PANIC-MODEL: boot window` sentinel): the derived quantities
  (j, shift, lim, cpu_ids, NR_IRQS triple, max_idle_ns/max_cycles, the
  srcu arm) are compared against the golden-recorded constants — a drift
  detector between derivation inputs and the frozen goldens (the
  established record-vs-pins pattern; the differential gate itself is the
  byte comparison of §4).

## 4. Verification plan

1. Host: `rust/kernel/time/clocksource` tests (registration arithmetic vs golden
   constants + both min() legs + shift table edges).
2. New checker `tools/tests/check_rcu_window.py`: extracts the message
   window between the SLUB line and the Memory: line on BOTH sides
   (golden window = its first 12 lines, L104–115/L109–120; replacement =
   its complete window), strips the timestamp prefixes, requires exactly
   12 lines and byte-identical ordered bodies (TABs significant);
   `VERDICT: DIFF-PASS` protocol.
3. Boot matrix ×8 (reg ×4 strict compare_boot — unchanged bytes expected;
   flag ×4 meminfo/zonemap PLUS the new window checker).

## 5. Boundaries recorded

- B-24-1: the window's MACHINERY is not modeled — only the emission
  derivations. `sched_init`'s runqueue setup, `rcu_init`'s node tree/
  geometry arrays, workqueue creations, `init_IRQ`'s irq_desc allocation,
  `srcu_init`'s conversions, timekeeping init — each stays with its
  later slice (SMP/scheduler, RCU-internals, IRQ, reclaim, time slices).
- B-24-2: the tasks-flavor `rtpcp_array` allocations + cblist/INIT_WORK
  init legs (the slub-allocation identity leg of `cblist_init_generic`)
  — trigger: the RCU-tasks slice.
- B-24-3: the `early_irq_init` desc loop (:564-580) + sparse-irq xarray —
  trigger: the IRQ slice.
- B-24-4: `gsi_top`/IOAPIC pin-count acquisition (MADT + IOAPIC MMIO
  read) — currently a pinned environment constant; trigger: the ACPI
  table-parsing slice.
- B-24-5: the clocksource LIST machinery (registration into the list,
  `clocksource_done_booting`, the later `hpet` registration + watchdog) —
  trigger: the timekeeping slice (golden L118 "clocksource: hpet:" stays
  unemitted until then; the window's checker compares the fixed 12-line
  window only).

## 6. M-B.25 addendum — the announce pair window (golden L116-L117 + L141-L142)

Landed with this design (payload `mb25_console_srcu_announce`, golden
order: after the §1 twelve-line window, before the Memory: line; the
checker `check_rcu_window.py` now assembles the golden's MODELLED
sequence by content anchors — mid-12 + `Console: colour ` + `printk:
console [` + `rcu: Hierarchical SRCU`(+next) — and byte-compares the
complete replacement window).

### L116 — "Console: colour VGA+ 80x25"

Print site drivers/tty/vt/vt.c:3904-3907
`pr_info("Console: %s %s %dx%d\n", vc->vc_can_do_color ? "colour" :
"mono", display_desc, vc->vc_cols, vc->vc_rows)`; `display_desc` = the
return of `vgacon_startup()` (drivers/video/console/vgacon.c:184-369):
- no_vga gates: `isVGA == VIDEO_TYPE_VLFB(0x23) || == VIDEO_TYPE_EFI
  (0x70)` (:188-190, screen_info.h:36/69), `orig_video_lines == 0 ||
  orig_video_cols == 0` (:203-205), `orig_video_mode ∈ {0x0D,0x0E,0x10,
  0x12,0x6A}` (:208-213);
- `mode == 7` → mono branch (`vga_can_do_color` stays false):
  `(ega_bx & 0xff) != 0x10` → `"EGA+"` (:232) else `"*MDA"` (:248);
- else colour (`vga_can_do_color = true`, :257): `(ega_bx&0xff) !=
  0x10` → `isVGA ? "VGA+" (:283) : "EGA" (:273)`; else `"*CGA"` (:319);
- `vc_cols/vc_rows` = `vga_video_num_{columns,lines}` = the zeropage's
  `orig_video_{cols,lines}` (:216-217 + vgacon_init).
ALL inputs are the RUNTIME zeropage `screen_info` (offsets +0x06 mode,
+0x07 cols, +0x0a ega_bx u16, +0x0e lines, +0x0f isVGA —
include/uapi/linux/screen_info.h:12-23; boot_params offset 0).
PROVENANCE (resolved 2026-12-18): the loader does NOT fill these —
QEMU's fw_cfg boot_params blob leaves the video fields zero, and the
zeropage handed to the payload is the setup-block bss copy (pm.c:88
`&boot_params + (ds() << 4)`; ours: setup.S `zp_boot_params`). The
baseline fills them in its own REAL-MODE setup code — main.c:174-175
`set_video()` → video.c:317-342: `store_mode_params()` ×2 (INT 10h
AH=03 cursor/flags, AH=0F mode+page, BIOS-data 0x485 points, 0x44a
cols, 0x484+1 lines, force_x/force_y legs) + `probe_cards(0)` →
`vga_probe()` (video-vga.c:232-279: INT 10h AX=1200 BL=10 → ega_bx
verbatim + adapter select; AX=1A00 AL==0x1a → isVGA=1) +
`set_mode(NORMAL_VGA→VIDEO_80x25)` → `vga_set_basic_mode()`
(video-vga.c:39-58: mode query/set 3|7) with force_x=80/force_y=25
(video-vga.c:199-201). The M-B.25 landing mirrors that path in the
E-001 setup.S asm domain (`store_mode_params`/`vga_probe`/
`set_basic_mode` + the vid_mode double store 0x0f00→0xffff); SeaBIOS/
SeaVGABIOS state on the pinned QEMU 11.1.4 q35 machine then yields the
golden's runtime values (mode 0x03, 80×25, SeaVGABIOS BX, isVGA 1)
through the SAME queries the baseline performed — nothing pasted.
payload READS them and runs the modeled chain, with a boot-verification
pass pinning the golden-VM conditions (not-mono, isVGA set and not
VLFB/EFI, ega_bx low ≠ 0x10, 80×25) — drift fails loud.
M-B.1-era tracked setup deviations CLOSED by this landing:
`set_video -> video slice later` (superseded). Staying open (documented
at the call site): `vesa_probe()` mode-list heap enumeration +
`vesa_store_edid()` (no console-relevant screen_info writes on this
path — the VESA card is never chosen for vid_mode=NORMAL_VGA; the
VIDEO_TYPE_VLFB store is in vesa_set_mode, unreachable) and the
`save_screen()/restore_screen()` VRAM-snapshot legs (setup-heap
machinery; restore_screen early-returns on !saved.data, video.c:247).
BOUNDARY B-25-1: the no_vga/dummy_con path,
the post-branch VGA port probes (:331+, which can still fail out in C)
and the vc screen-buffer legs — the payload fails loud there; trigger:
a real-console slice.

### L117 — "printk: console [ttyS0] enabled"

Print site kernel/printk/printk.c:4219 `con_printk(KERN_INFO, newcon,
"enabled\n")` in register_console's "now registered" tail; the format
kernel/printk/internal.h:17-21 `pr_fmt("%s%sconsole [%s%d] " fmt)` +
printk.c pr_fmt `printk: `: CON_NBCON set (6.6+ serial nbcon
registration) → NO `"legacy "` prefix (golden byte-confirmed); not
CON_BOOT → no `"boot"` prefix; `con->name` = `"ttyS"`, `con->index` =
the `console=ttyS<idx>` token index (add_preferred_console → the
serial8250_console match; the payload scans the cmdline for the token
+ decimal index itself). The line prints ONLY for the console=
preferred console — vt `tty0` registers UNMATCHED (no enabled line;
golden byte-confirmed: exactly one "console [" line in the window).
BOUNDARY B-25-2: foreign `console=` targets (fail loud), keep_bootcon,
boot-console retirement, SPLIT registration — trigger: the tty/printk
slices.

### L141-L142 — the srcu_bootup_announce pair

`early_initcall(srcu_bootup_announce)` (kernel/rcu/srcutree.c:2083):
- :2071 `pr_info("Hierarchical SRCU implementation.\n")` — unconditional
  in the TREE-SRCU file (the CONFIG_TINY_SRCU alternative announce lives
  in srcutiny.c; the config pins the tree leg);
- the three "Non-default ..." lines compare boot defaults against the
  same constants → no emission (golden-confirmed);
- :2080 `pr_info("\tMax phase no-delay instances is %lu.\n",
  srcu_max_nodelay_phase)` with the DERIVED default (srcutree.c:616-644):
  `ADJUSTED = 2*USEC_PER_SEC/HZ/SRCU_DEFAULT_RETRY_CHECK_DELAY` =
  2·10⁶/1000/5 = **400**; `SRCU_UL_CLAMP(400, 3, 1000)` = 400 ✓ golden.
Chronology note: the pair is an early_initcall (~0.4057 in the golden,
after the not-yet-emitted smpboot lines 138-140); golden-ORDER
placement is the payload's emission rule (ts=0 policy §4). BOUNDARY
B-25-3: the initcall stage itself — trigger: the initcalls slice.

## 7. M-B.26 addendum — the pid/security/vfs window (golden L131-L137)

Landed with this design (payload `mb26_pid_security_vfs_window`, golden
order: after the §6 console pair, before the SRCU pair; the checker
`check_rcu_window.py` assembles the now-23-line modeled sequence). The
window is also the REAL start_kernel order
(init/main.c:1173 `pid_idr_init` < :1182 `security_init` < :1185
`vfs_caches_init` → dcache.c:3561-3572 `dquot_cache_init` before
`mnt_init` → namespace.c:6512/:6517 the hash tables before
`init_mount_tree` (:6534, the nullfs print at :6471)) — emission order
= golden order either way (the §4 policy unchanged).

### L131 — "pid_max: default: 32768 minimum: 301"

`pid_idr_init` (kernel/pid.c:823-831, called init/main.c:1173):
`init_pid_ns.pid_max = min(pid_max_max, max(init_pid_ns.pid_max,
PIDS_PER_CPU_DEFAULT * num_possible_cpus()))`;
`pid_max_min = max(pid_max_min, PIDS_PER_CPU_MIN *
num_possible_cpus())`. Inputs: `.pid_max = PID_MAX_DEFAULT = 0x8000`
(kernel/pid.c:79 + threads.h:28 — CONFIG_BASE_SMALL unset, pinned);
`pid_max_max = PID_MAX_LIMIT = 4 MiB` (pid.c:64 + threads.h:33-35,
sizeof(long)>4); `pid_max_min = RESERVED_PIDS + 1 = 301` (pid.c:63 +
include/linux/pid.h:49 300); `PIDS_PER_CPU_DEFAULT = 1024`,
`PIDS_PER_CPU_MIN = 8` (threads.h:43-44); num_possible_cpus = 4 (the
pinned SMP=4 VM — the mb24 cpu_ids pin). 32768 = min(4M, max(32768,
4096)); 301 = max(301, 32). The print pid.c:829 `%u/%u`.

### L132 — "SELinux:  Initializing." (two spaces)

`selinux_init` (hooks.c:7964-7968) — the unconditional first `pr_info`;
reached from `security_init()` (init/main.c:1182) via the LSM
`.init = selinux_init` (hooks.c:8042). CONFIG_SECURITY_SELINUX=y
(pinned; the file compiles into vmlinux only then). BOUNDARY B-26-1: the disabled/goto-out legs after the
print (later security slice) — the line itself is unconditional.

### L133-L134 — quotas announce + dquot hash

`dquot_cache_init` (dquot.c:2946+, called from `vfs_caches_init`
dcache.c:3569; CONFIG_QUOTA=y pinned): :2951
`printk(KERN_NOTICE "VFS: Disk quotas %s\n", __DQUOT_VERSION__)` —
`"dquot_6.6.0"` (uapi/linux/quota.h:38); :2971-2977 `nr_hash =
PAGE_SIZE / sizeof(struct hlist_head)` = 4096/8 = 512 → `ilog2`
roundtrip (power-of-two no-op) → pr_info "%ld (%ld bytes)" with
PAGE_SIZE. BOUNDARY B-26-2: the "dquot" kmem_cache_create + the
PAGE_SIZE kmalloc + percpu counters + the "dquota-cache" shrinker
(:2953-2990) — the slab/shrinker state machines stay with their slices
(boot-unobservable here).

### L135-L136 — Mount-cache / Mountpoint-cache

`mnt_init` (namespace.c:6512-6519): `alloc_large_system_hash("Mount-
cache"/"Mountpoint-cache", sizeof(struct hlist_head) = 8,
mhash_entries/mp_hash_entries = 0 (auto), scaleup 19, HASH_ZERO,
..., 0, 0)` — the SAME sizing function mb14 already models
(mm_init.c:2325-2371); the bucketsize 8 matches (hlist_head = one
pointer); the low_limit/high_limit args are 0 (NOT dentry's 2).
Sizing input = the mm_init.c:260-261 `static __initdata
nr_kernel_pages/nr_all_pages` set ONCE by `calc_nr_kernel_pages` —
identical values to the dentry/inode calls, THREADED from mb14's
computation (the memblock state at the mb26 point is irrelevant).
Print :2398-2402 — the `alloc_pages_exact` branch (not HASH_EARLY,
order <= MAX_PAGE_ORDER, !hashdist single node) → `virt = false` →
"linear" ✓ golden. The buddy consumption is NOT added to the memblock
model (no memblock delta; the Memory: available figures stay in the
§3.5 reported-not-required bucket). BOUNDARY B-26-3: `mhash_entries=`
/ `mphash_entries=` boot overrides (__setup namespace.c:49-61) — a
`mhash_entries=`/`mphash_entries=` token in the cmdline fails loud.

### L137 — "VFS: Finished mounting rootfs on nullfs"

`init_mount_tree` (namespace.c:6434+, the print at :6471 — after the
nullfs vfs_kern_mount + mount_rootfs_on_nullfs; unconditional in
v7.3.9's mount code). BOUNDARY B-26-4: the mount machinery itself
(vfs_kern_mount/init_mnt_ns — the fs slice); the line is the only
boot-log trace in this window.

Verification pass (boot, silent on success): pid_max/minimum =
32768/301, dquot nr_hash = 512 (environment-invariant derivations);
the mount entries are memory-size-dependent (golden 512/1024/4096/
8192 across the matrix) — their drift detector is the byte-exact
window comparison itself (the sizing model is mb14's, already
gate-validated at four geometries).

## 8. M-B.27 addendum — the cmdline echo + printk log-buffer window (golden L95-L96)

Landed with this design (payload `mb27_cmdline_logbuf`, golden order:
after the per-cpu setup (L93-94 — see the L94 deferral below), before
the M-B.14 Dentry/Inode window; real order init/main.c:1036
`print_kernel_cmdline(saved_command_line)` + :1058 `setup_log_buf(0)`
< :1059 `vfs_caches_init_early` — identical to the golden order). New
checker `tools/tests/check_cmdline_logbuf.py` (these two lines sit
BEFORE the SLUB→Memory window — the rcu-window checker cannot see
them).

### L95 — "Kernel command line: console=ttyS0 panic=-1"

`print_kernel_cmdline` (init/main.c:904-990, call :1036): a single
`pr_notice(KERNEL_CMDLINE_PREFIX "%s")` when the cmdline length <=
IDEAL_CMDLINE_LEN = CONFIG_CMDLINE_LOG_WRAP_IDEAL_LEN(1021) - 23 =
**998** (wrapping legs = B-27-1: a cmdline > 998 chars engages the
space-splitting loop — OUT OF MODEL, fail loud). The string
`saved_command_line` (init/main.c:627-660 `setup_command_line`):
extra_command_line (empty on the PC path) + boot_command_line
(CONFIG_CMDLINE_BOOL unset → "") + the loader cmdline — i.e. the
RUNTIME zeropage cmdline bytes verbatim (the same bytes the early
"Command line:" line echoes — already strict-compared by
compare_boot). CHECKER POLICY [1]: the replacement's line = the
golden's tokens + trailing `ferrinux.*` instrumentation tokens (the
flag token is OURS — appended by the boot runner; the golden tokens
must match position-for-position, and every extra token must start
with "ferrinux.").

### L96 — "printk: log buffer data + meta data: 262144 + 917504 = 1179648 bytes"

`setup_log_buf(0)` (init/main.c:1058) → default env: `log_buf ==
__log_buf`, `new_log_buf_len == 0` (no `log_buf_len=` boot parameter —
token = B-27-2, fail loud) → `log_buf_add_cpu()` (printk.c:1074-1105):
cpu_extra = (num_possible_cpus()-1) << CONFIG_LOG_CPU_MAX_BUF_SHIFT(12)
= 3*4096 = 12288 <= __LOG_BUF_LEN/2 = 131072 → NO resize (the resize
pr_info trio never fires; the model fails loud if the cpu_extra
arithmetic ever crosses the gate) → `out:` →
`print_log_buf_usage_stats()` (printk.c:1139-1147):

    data = __LOG_BUF_LEN = 1 << CONFIG_LOG_BUF_SHIFT = 1 << 18 = 262144
    descs_count = data >> PRB_AVGBITS(5) (printk.c:514) = 8192
    meta = descs_count * (sizeof(struct prb_desc) + sizeof(struct printk_info))
         = 8192 * (24 + 88) = 8192 * 112 = 917504
    total = 262144 + 917504 = 1179648

  * `prb_desc` (printk_ringbuffer.h:66-69) = `atomic_long_t` 8 +
    `prb_data_blk_lpos` (:56-59) 2*8 = **24**;
  * `printk_info` (:18-33) = seq 8 + ts_nsec 8 + text_len 2 + facility
    1 + flags/level bits 1 + pad 2 + caller_id 4 + `dev_printk_info`
    (dev_printk.h:24-29: subsystem 16 + device 48 = 64) = **88**
    (CONFIG_PRINTK_EXECUTION_CTX unset — pinned).
  * `pr_info` → the "printk: " pr_fmt prefix; CHECKER POLICY [2]: the
    line BYTE-IDENTICAL (prefix-stripped) both sides.

The default path performs NO memblock allocation (the `new_log_buf_len`
resize legs do — unreachable; the static ring lives in .bss → the
Memory: accounting is unaffected by this unit — verified: the meminfo
hard checks unchanged).

### L93-L94 position note

L93 "setup_percpu: NR_CPUS:64 nr_cpumask_bits:4 nr_cpu_ids:4
nr_node_ids:1" is FULLY derivable (config NR_CPUS=64 + the pinned 4-
cpu/1-node VM) — a next-window candidate; L94 "percpu: Embedded 53
pages/cpu s176920 r8192 d31976 u524288" is IMAGE-SPECIFIC (the static
per-cpu area of the baseline's own data — percpu-modify.c
`pcpu_embed` follows the compiled image, not the ABI): stays a
RECORDED deferral (the mb18f3 comment) — comparing it would compare
two different images' internals, not behavior; trigger: our per-cpu
area reaches parity (the full .data/.bss rewrite), at which point the
line becomes OUR own output.

## 9. M-B.28 addendum — the setup_percpu announce (golden L93)

Landed with this design (payload `mb28_setup_percpu_announce`, golden
order: before the §8 window; real order identical — the x86
`setup_per_cpu_areas` announce precedes the embedded-allocator line and
init/main.c:1036). Checker: `check_cmdline_logbuf.py` scope extended
with hard-check [3].

### L93 — "setup_percpu: NR_CPUS:64 nr_cpumask_bits:4 nr_cpu_ids:4 nr_node_ids:1"

`setup_per_cpu_areas` (arch/x86/kernel/setup_percpu.c:111-118; the
`pr_fmt` = KBUILD_MODNAME = "setup_percpu: " at :26):
- `NR_CPUS = 64` — CONFIG_NR_CPUS=64 pinned (defconfig);
- `nr_cpumask_bits` = `nr_cpu_ids` — the UNCONDITIONAL alias in this
  baseline (include/linux/cpumask.h:79 — no CPUMASK_OFFSTACK branch
  anymore) = 4;
- `nr_cpu_ids = 4` — the pinned VM (kernel/smp.c:1102 initial NR_CPUS,
  x86 narrows from the ACPI tables; the mb24 cpu_ids / mb26 cpus pin);
- `nr_node_ids = 1` — `setup_nr_node_ids` (mm/mm_init.c:1710-1717):
  `find_last_bit(node_possible_map) + 1` — single-node VM (the mb9
  NUMA-fallback model).

CHECKER POLICY [3]: the line BYTE-IDENTICAL (prefix-stripped) both
sides. BOUNDARY B-28-1: the embedded-allocator leg + the L94 "percpu:
Embedded 53 pages/cpu s176920 ..." line — stays the §8 image-specific
deferral (the static per-cpu area of THIS image differs; the mb18f3
chunk geometry is ours).

## 10. M-B.29 addendum — the ACPI/HPET/APIC window (golden L118-L121)

Landed with this design (payload `mb29_apic_hpet_window`, golden order:
after the M-B.25 console pair (L116-117), before the M-B.26
pid/security/vfs window (L131-137); the four lines sit INSIDE the
SLUB→Memory window — `check_rcu_window.py` is extended with four new
anchors (the modeled sequence grows 23 → 27 lines). The four lines are
byte-identical across all four goldens (verified; timestamps are the
nonzero region — the rcu-window content checker is the detector, the
compare_boot strict region never reaches L118+).

### L118 — "ACPI: Core revision 20260408"

`acpi_early_init` (drivers/acpi/bus.c:1266-1272, pr_fmt "ACPI: " :8):
`pr_info("Core revision %08x\n", ACPI_CA_VERSION)`;
`ACPI_CA_VERSION = 0x20260408` (include/acpi/acpixf.h:15, the ACPICA
snapshot date of this baseline). Gate: `!acpi_disabled` — the pinned
VM exposes the QEMU-generated ACPI tables (CONFIG_ACPI=y); boundary
B-29-1: an `acpi=off`/`acpi_noirq` boot token disables the
subsystem/routing and drops or changes these lines — OUT OF MODEL,
fail loud.

### L119 — "clocksource: hpet: mask: 0xffffffff max_cycles: 0xffffffff, max_idle_ns: 19112604467 ns"

`hpet_enable` (arch/x86/kernel/hpet.c): `hpet_period =
hpet_readl(HPET_PERIOD)` (:1015) — the capability register; sane-range
check against `HPET_MIN_PERIOD` 100000 / `HPET_MAX_PERIOD` 100000000
(arch/x86/include/asm/hpet.h:57,62); `freq = FSEC_PER_SEC; do_div(freq,
hpet_period)` (FSEC_PER_SEC 10^15, include/vdso/time64.h:13);
`clocksource_register_hz(&clocksource_hpet, (u32)hpet_freq)` (:1085);
the static (hpet.c:852-857): .name "hpet", `.mask =
HPET_MASK = CLOCKSOURCE_MASK(32)` (:45, :856). PLATFORM PIN: the QEMU
HPET advertises `HPET_CLK_PERIOD` 10 ns → HPET_PERIOD = 10_000_000 fs
(hw/timer/hpet.c) → hpet_freq = 10^15/10^7 = 100 MHz.

Registration leg `__clocksource_update_freq_scale(cs, scale=1,
freq)` (kernel/time/clocksource.c:1226-1281 — the freq!=0 branch,
mirrored by `clocksource::register_hpet_clocksource`):
- `sec = cs->mask; do_div(sec, freq); do_div(sec, scale)` =
  0xffffffff/10^8 = 42; the `sec > 600 && mask > UINT_MAX` clamp NOT
  taken (mask == UINT_MAX boundary value 4294967295 > UINT_MAX is
  FALSE — mask EQUALS UINT_MAX);
- `clocks_calc_mult_shift(&mult, &shift, freq, NSEC_PER_SEC, sec*1)`
  (clocksource.c:61-90): `sftacc`: (42×10^8)>>32 = 0 → sftacc = 32;
  the sft=32..1 loop breaks at the first sft with
  `round(10^9<<sft/10^8) < 2^32`: **mult = 2684354560, shift = 28**;
- `maxadj = mult*11/100` = **295279001** (clocksource_max_adjustment
  :1009-1017); the overflow while-loop (:1264-1270, u32 wrap) NOT
  taken;
- `clocksource_update_max_deferment` → `clocks_calc_max_nsecs`
  (:1034-1061, the SAME verified leg as the jiffies triple):
  `max_cycles = min(ULLONG_MAX/(mult+maxadj), mask)` = **0xffffffff**
  (the bound 6190948415 > mask); `max_idle_ns =
  ((0xffffffff×(mult−maxadj))>>28)>>1` = **19112604467**;
- the print `pr_info("%s: mask: 0x%llx max_cycles: 0x%llx,
  max_idle_ns: %lld ns\n", ...)` (:1280-1281).
Boundary B-29-2: `hpet=disable`/`nohpet` boot tokens or an out-of-range
period take the "no HPET" leg (the line is ABSENT) — fail loud; the
sec>600 clamp leg is unreachable at the pinned period (the model would
change max_idle_ns derivation — the crate implements the clamp leg
faithfully regardless).

### L120 — "APIC: Switch to symmetric I/O mode setup"

`apic_intr_mode_init` (arch/x86/kernel/apic/apic.c:1381, the
APIC_SYMMETRIC_IO case; NO pr_fmt in the file — the string is literal,
"APIC: " included). `apic_intr_mode` selects SYMMETRIC_IO on this
baseline: ACPI-configured + `!disable_apic` + legacy PIC not selected
(the pinned q35 VM with CONFIG_X86_LOCAL_APIC/IO_APIC). Boundaries
B-29-3: `noapic`/`nolapic` boot tokens → APIC_PIC / virtual-wire legs
print DIFFERENT lines — fail loud.

### L121 — "..TIMER: vector=0x30 apic1=0 pin1=2 apic2=-1 pin2=-1"

`check_timer` (io_apic.c:2049+, print :2085, called from
`setup_IO_APIC` when `nr_legacy_irqs()` — io_apic.c:2291-2292; gated
on `global_clock_event` — set by the HPET legacy clockevent
registered in the L119 leg, so the same platform pin gates both):
- `cfg->vector` for irq 0: the boot-time legacy assignment
  `ISA_IRQ_VECTOR(0)` (arch/x86/include/asm/irq_vectors.h:44 —
  `((FIRST_EXTERNAL_VECTOR(0x20)+16) & ~15) + 0` = **0x30**;
  irqinit.c:80-88 pre-assigns 0..15, vector.c:526
  `vector_configure_legacy` pins legacy irqs); print leg `%02X`
  uppercase;
- `pin1 = find_isa_irq_pin(0, mp_INT)` / `apic1 =
  find_isa_irq_apic(0, mp_INT)` (io_apic.c:635-647/:649-663 — the
  mp_irqs scan): the QEMU q35 MADT interrupt-source-override
  ISA-IRQ0 → GSI 2 (mp_INT, ioapic 0 gsi_base 0) → pin1 = **2**,
  apic1 = **0** (platform pin; the same MADT the acpi table path
  feeds);
- `pin2 = ioapic_i8259.pin` / `apic2 = ioapic_i8259.apic`: static
  `= { -1, -1 }` (io_apic.c:1270), set ONLY for an mp_ExtINT entry
  (:1291-1292) — the QEMU MADT has NO ExtINT source → **-1/-1**.
Boundary B-29-4: pin1 == -1 engages the ExtINT-fallback legs (and
`panic_if_irq_remap`) — unreachable at the pinned MADT; a
`global_clock_event == NULL` boot (no HPET) drops the line — both OUT
OF MODEL, fail loud.

### Checker extension

`check_rcu_window.py` anchors grow the four take-1 anchors (between
the `printk: console [` and `pid_max: default:` anchors):
`ACPI: Core revision `, `clocksource: hpet: `, `APIC: Switch to
symmetric I/O mode setup`, `..TIMER: vector=` — the assembled golden
sequence is now 12 (mid) + 11 (existing anchors) + 4 (new) = 27 lines,
byte-compared against the replacement SLUB→Memory window.

## 11. M-B.30 addendum — the last-level TLB entries pair (golden L124-L125)

Landed with this design (payload `mb30_tlb_entries_window`, golden
order: after the M-B.29 window, before the M-B.26 window; the two
lines stay INSIDE the SLUB→Memory window — `check_rcu_window.py`
grows two more anchors, the modeled sequence 27 → 29). The lines
carry nonzero golden timestamps — the rcu-window content checker is
the detector; they are byte-identical across all four goldens.

### L124/L125 — "Last level iTLB entries: 4KB 512, 2MB 255, 4MB 127" / "Last level dTLB entries: 4KB 512, 2MB 255, 4MB 127, 1GB 0"

`cpu_detect_tlb` (arch/x86/kernel/cpu/common.c:903-916, called from
the BSP `identify_cpu` — ONE pair in the golden) calls
`this_cpu->c_detect_tlb` then prints both lines UNCONDITIONALLY
(`%d` of the six `tlb_ll*` u16 statics :897-902 + the never-touched
`tlb_lld_1g`). AMD path `cpu_detect_tlb_amd` (amd.c:1205-1253,
amd_cpu_dev :1274) — the payload RE-RUNS THE SAME RUNTIME CPUID
QUERIES AND THE SAME BRANCH STRUCTURE at boot (no pasted constants):

- vendor gate: `get_cpu_vendor` (common.c:920-942, leaf 0x0
  ebx++edx++ecx vs `amd_cpu_dev .c_ident "AuthenticAMD"`) selects the
  AMD `c_detect_tlb`; B-30-1: any other vendor = platform drift —
  fail loud (the Intel leaf-0x18 slice is out of model here).
- `c->x86`/`c->x86_model`: leaf 0x1 signature EAX decoded by
  `__x86_family`/`__x86_model` (arch/x86/lib/cpu.c:8-25 — family
  `base==0xf ? base+(eax>>20)&0xff : base`; model
  `family>=6 ? base_model|ext_model<<4 : base_model`); the C's
  `c->x86 < 0xf` early return (zeros printed) is mirrored.
- `c->extended_cpuid_level` (common.c:1061-1062):
  `eax = cpuid(0x80000000); (eax & 0xffff0000) == 0x80000000 ? eax :
  0`; the `< 0x80000006` early return mirrored.
- `cpuid(0x80000006)`: `tlb_lld_4k = (ebx>>16)&0xfff; tlb_lli_4k =
  ebx&0xfff` (the QEMU qemu64 leaf → 512/512 = the golden "4KB 512").
- family-0xF leg: `cpuid(0x80000005, &eax, &ebx, &ecx, &edx)` —
  THE SAME eax/ebx C VARIABLES are reloaded (the leaf-6 values do NOT
  flow into the 2M/4M legs — mirrored exactly, `mask = 0xff`).
- dTLB 2M: `!((eax>>16)&mask) ? (cpuid_eax(0x80000005)>>16)&0xff :
  (eax>>16)&mask`; 4M: `lld_2m >> 1` ("a 4M entry uses two 2M
  entries"); iTLB 2M: `!(eax&mask) ? (family==0x15 && model<=0x1f ?
  1024 /*Erratum 658*/ : cpuid(5).eax&0xff) : eax&mask`; 4M:
  `lli_2m >> 1`; `tlb_lld_1g` stays 0 (the AMD leg never writes it —
  the golden "1GB 0"). The golden's 255/127 both sides = the leaf-5
  EAX bits 23:16 & 7:0 reading 0xff on the pinned VM (the mirror
  picks whichever leg the RUNTIME values select).
- `INVLPGB` leg (amd.c:1251-1252) produces no output — out of scope.

The CPUID leaf query is the payload's first `asm!` cpuid
(`cpuid_leaf`) — the unavoidable CPU-interface instruction (the
kernel's own `native_cpuid` is raw asm, arch/x86/include/asm/cpuid/
api.h:26 — no C logic delegated; E-001 inventory unchanged: inline
architecture instructions inside Rust units are not exceptions, they
ARE the Rust implementation of the instruction wrapper).

Verification pass: the derived sextet vs the golden constants
(512/255/127 + 512/255/127/0) — drift panics (the QEMU qemu64 CPUID
leaves are model constants of the pinned VM, like the MADT pins).

## 12. M-B.31 addendum — the smpboot CPU0 announce (golden L138)

Landed with this design (payload `mb31_smpboot_cpu0`, golden order:
after the M-B.26 window (L131-137), before the M-B.25 SRCU pair
(L141-142); inside the SLUB→Memory window — `check_rcu_window.py`
grows one anchor, the modeled sequence 29 → 30).

### L138 — "smpboot: CPU0: AMD QEMU Virtual CPU version 2.5+ (family: 0xf, model: 0x6b, stepping: 0x1)"

`native_smp_prepare_cpus` (arch/x86/kernel/smpboot.c:1220) prints
`pr_info("CPU0: ")` (:1242, pr_fmt KBUILD_MODNAME "smpboot: " :40 —
the APIC_SYMMETRIC_IO leg, the same mode gate as L120) then
`print_cpu_info(&cpu_data(0))` (common.c ~:864-890):

- `vendor = this_cpu->c_vendor` = "AMD" (amd_cpu_dev — already
  established by the §11 `AuthenticAMD` gate); the QEMU brand leaves
  carry "QEMU Virtual CPU version 2.5+" (29 bytes, NUL-padded — NO
  "AMD" — verified from the runtime leaves), so `strstr(model_id,
  "AMD")` FAILS and the vendor prefix "AMD " is PREPENDED (the
  golden line's leading "AMD " is print_cpu_info's composition, not
  brand content — mirrored exactly, substring test on the RUNTIME
  brand);
- `c->x86_model_id`: `get_model_name` (common.c:827-856, identify_cpu
  :2018 "Default name") — gate `extended_cpuid_level >= 0x80000004`
  (§10 derivation), CPUID 0x80000002/3/4 × 16 bytes = 48 bytes + NUL,
  then the exact whitespace trim (skip leading spaces; copy,
  remembering the last non-whitespace index `s`; `*(s+1) = '\0'`) —
  the payload re-reads the SAME leaves and applies the SAME trim
  (no pasted brand string);
- `pr_cont(" (family: 0x%x, model: 0x%x", c->x86, c->x86_model)` —
  the §11 `__x86_family`/`__x86_model` decode (lib/cpu.c:8-25) =
  0xf / 0x6b; `c->x86_stepping = sig & 0xf` (lib/cpu.c:39-42) = 0x1;
  the `stepping || cpuid_level >= 0` guard (true here — leaf 0x0
  present) takes the ", stepping: 0x%x)\n" leg;
- `%x` lowercase minimal digits.

Boundaries B-31-1: `extended_cpuid_level < 0x80000004` (no brand →
the C prints "%d86" instead — VM-model drift fail loud); the vendor
prefix leg stays FAITHFUL (runtime substring test), as do the
whitespace-trim semantics — a brand change in a future QEMU would
flow through unchanged.

The L139 "Performance Events:" + L140 "signal: max sigframe size:"
lines follow at golden L139-140 — RECORDED DEFERRAL: the L139 leg
requires the PMU MSR probe with #GP recovery
(arch/x86/events/core.c:320-352 `msr_fail` + X86_FEATURE_HYPERVISOR)
and L140 keys on the FPU/xstate layout — both belong to the
MSR-probe/exception-domain slice together with the L122-123 tsc pair.

## 13. M-B.32 addendum — the mitigations + FPU window (golden L126-L130)

Landed with this design (payload `mb32_mitigations_fpu_window(zp)`,
golden order: after the M-B.30 TLB pair, before the M-B.26 window —
inside the SLUB→Memory window; `check_rcu_window.py` grows five
anchors, the modeled sequence 30 → 35). Real order:
`check_bugs → cpu_select_mitigations` (bugs.c:3281 — the
select/update/apply choreography) then
`fpu__init_system_xstate` (xstate.c:808-823) < the pid/vfs legs.
Five print sites, all byte-identical across the four goldens.

### Inputs (runtime CPUID + pinned config)

- CONFIG pins (frozen defconfig; `docs/../builds/defconfig-…/.config`):
  CPU_MITIGATIONS=y, MITIGATION_RETPOLINE=y, MITIGATION_SPECTRE_V1=y;
  **CONFIG_KVM is NOT set**; the `mitigations=`/`spectre_v2=`/
  `nospectre_v1` boot tokens are ABSENT (B-32-1: any of them on the
  runtime cmdline rewrites this state machine — fail loud; token scan
  = the mb27/mb29 pattern).
- `attack_vectors[]` static (kernel/cpu.c:3193-3198): USER_KERNEL +
  USER_USER true; GUEST_HOST/GUEST_GUEST = IS_ENABLED(CONFIG_KVM) =
  FALSE (the golden prints only two vectors);
  `smt_mitigations = SMT_MITIGATIONS_AUTO` (kernel/cpu.c:3234).
- CPUID: leaf 0 vendor (AMD, §11 gate); leaf 0x1: signature
  (§11 decode) + EDX bit 0 FPU + EDX bit 24 FXSR + ECX bit 27 XSAVE;
  leaf 7 subleaf 0 EDX bit 27 (kernel feature word 7 bit 30
  X86_FEATURE_IBRS_ENHANCED, cpufeatures.h:223).

### L126 — "mitigations: Enabled attack vectors: user_kernel, user_user, SMT mitigations: auto"

`cpu_print_attack_vectors` (bugs.c:151-175, pr_fmt "mitigations: "
:149; call bugs.c:3301): the four `cpu_attack_vector_mitigated` legs
(kernel/cpu.c:3200-3206 = `attack_vectors[v]`) + the
`smt_mitigations` switch (AUTO leg "auto\n").

### L127 — "Spectre V2 : Mitigation: Retpolines"

`cpu_set_bug_bits` (common.c:1466-1489): the AMD family-0xF whitelist
row (:1234) carries NO_MELTDOWN/NO_SSB/NO_L1TF/NO_MDS/NO_SWAPGS/
NO_ITLB_MULTIHIT/NO_MMIO/NO_BHI — **no NO_SPECULATION and no
NO_SPECTRE_V2** → SPECTRE_V1 + SPECTRE_V2 bugs SET.
`spectre_v2_select_mitigation` (bugs.c, the AUTO leg):
`should_mitigate_vuln(SPECTRE_V2)` (bugs.c:253-258 = USER_KERNEL ||
GUEST_HOST = TRUE) → falls through to the FORCE body:
`boot_cpu_has(X86_FEATURE_IBRS_ENHANCED)` FALSE on the runtime leaf
→ `spectre_v2_select_retpoline()` = SPECTRE_V2_RETPOLINE
(CONFIG_MITIGATION_RETPOLINE=y). Print
`pr_info("%s\n", spectre_v2_strings[RETPOLINE])`
("Spectre V2 : " pr_fmt zone :1632-2393, table :1899-1908) from
`spectre_v2_update_mitigation` (:2235-2251, the
`boot_cpu_has_bug(SPECTRE_V2)` gate).

### L128 — "Spectre V1 : Mitigation: usercopy/swapgs barriers and __user pointer sanitization"

`spectre_v1_mitigation` static = AUTO (CONFIG_MITIGATION_SPECTRE_V1);
`should_mitigate_vuln(SPECTRE_V1)` (bugs.c:250-251 = USER_KERNEL)
TRUE → stays AUTO; `spectre_v1_apply_mitigation` prints
`spectre_v1_strings[AUTO]` under the SPECTRE_V1-bug gate (pr_fmt
"Spectre V1 : " zone :1016).

### L129 — "Spectre V2 : Spectre v2 / SpectreRSB: Filling RSB on context switch and VMEXIT"

`spectre_v2_apply_mitigation` (:2274+) → `spectre_v2_select_rsb_mitigation(RETPOLINE)`
(:1989, the RETPOLINE/LFENCE/IBRS case :2024-2031) prints the
RSB-filling line (same "Spectre V2 : " pr_fmt zone).

### L130 — "x86/fpu: x87 FPU will use FXSAVE"

`fpu__init_system_xstate` (xstate.c:808-823): FPU(EDX.0) present;
XSAVE (ECX.27) ABSENT on the runtime leaf →
`"x87 FPU will use %s"` with `FXSR(EDX.24) ? "FXSAVE" : "FSAVE"` —
FXSR present → **FXSAVE** (the whole `"x86/fpu: "` prefix is in the
format literal).

### Boundary B-32-2 (documented): the ARCH_CAP MSR leg

`X86_FEATURE_IBRS_ENHANCED` also merges from
`MSR_IA32_ARCH_CAPABILITIES` (ARCH_CAP_IBRS_ALL) via the kernel's
`rdmsrq_safe` extable path — the payload has NO #GP-recovery
exception frame yet (same domain as the L139 PMU-probe and the
L122-123 tsc pair, deferred). The model derives the EIBRS leg from
the RUNTIME CPUID leaf-7 EDX bit 27 only; the pinned TCG VM's
ARCH_CAP contribution is proven ZERO by the golden itself (an
enhanced-IBRS CPU would print the EIBRS string instead) — the
verification pass fails loud if the composed decision drifts.

## 14. M-B.33 addendum — the smpbringup window (golden L143, L144-L146, L150)

Landed with this design (payload `mb33_smpbringup_window(zp)`, golden
order: after the M-B.25 SRCU pair L141-L142, before "Memory:" L152;
`check_rcu_window.py` grows five anchors, the modeled sequence
35 → 40). Real order: `tmigr_init` (early_initcall,
kernel/time/timer_migration.c:2110) < `smp_init` (init/main.c;
kernel/smp.c:1116 — "Bringing up secondary CPUs ..." then
`bringup_nonboot_cpus` (the announce_cpu legs) then "Brought up ...").

### Topology inputs — RUNTIME-ENUMERATED (no pinned cpu count)

* **RSDP** (acpi_find_root_pointer, drivers/acpi/acpica/tbxfroot.c):
  EBDA segment `*(u16*)0x40E << 4` (ACPI_EBDA_PTR_LOCATION,
  acconfig.h:150), window MIN(1024, 0xA0000-pa) when pa in
  (0x400, 0xA0000), then the HI window [0xE0000, 0x20000 bytes);
  step 16; validate "RSD PTR " + the 20-byte checksum + (rev >= 2 →
  36-byte extended checksum) (acpi_tb_validate_rsdp).
* **Root table**: rev >= 2 && xsdt != 0 → XSDT (u64 entries @rsdp+24)
  else RSDT (u32 @rsdp+16); header.length + full checksum; entries
  from +36 → locate "APIC" (required) + "SRAT" (optional).
* **MADT** (struct acpi_table_madt, actbl2.h:1258 — entries start at
  44): the type-0 LAPIC entries (acpi_madt_local_apic: apic id +3,
  flags +4) minus the id==0xff skip, with the ENABLED bit required —
  DISABLED-but-usable entries (acpi_is_processor_usable's guest leg,
  boot.c:229-244: !X86_HYPER_NATIVE makes Enabled=0 entries POSSIBLE
  for QEMU hotplug) or x2apic (type 9) entries are B-33-1 drift;
  identity enumeration pinned (cpu k ↔ apic id k: the kernel's
  topology_register_apic assigns cpu ids in registration order with
  the BSP first — the QEMU MADT is identity).
* **SRAT** (if present; struct acpi_table_srat, actbl3.h:183 —
  entries at 48): the type-0/1 proximity domains (offset +2); EXACTLY
  one domain (domain 0) and one cpu affinity per LAPIC required
  (multi-node = B-33-1 drift; the domain bitmask caps at 32).
* No cpu-count constant is pinned: `ncpus` is the MADT count at every
  arithmetic site (tmigr levels, announce widths, the CPU%s counts).

### L143 — "Timer migration: 1 hierarchy levels; 8 children per group; 1 crossnode level"

`tmigr_init` (:2110-2162): the UP leg prints nothing; else
`cpulvl = DIV_ROUND_UP(order_base_2(DIV_ROUND_UP(ncpus, nnodes)),
ilog2(TMIGR_CHILDREN_PER_GROUP=8)=3)`,
`nodelvl = DIV_ROUND_UP(order_base_2(nnodes), 3)`, levels =
cpulvl+nodelvl, crossnode = cpulvl. At the pin (4 cpus, 1 node):
ob2(4)=2 → cpulvl=1; ob2(1)=0 → nodelvl=0 ✓. TMIGR_CHILDREN_PER_GROUP
(kernel/time/timer_migration.h:6) is a build constant (like
NR_CPUS), not a topology input.

### L144 + L150 — "smp: Bringing up secondary CPUs ..." / "smp: Brought up 1 node, 4 CPUs"

smp_init (kernel/smp.c:1123 + :1129-1131, pr_fmt KBUILD_MODNAME
"smp: "): the completion prints num_online_nodes()/num_online_cpus()
with str_plural (string choices.h: "s" iff > 1); at this pin
possible == present == online (no hotplug slots — enforced by the
B-33-1 disabled-entry gate).

### L145 + L146 — "smpboot: x86: Booting SMP configuration:" / ".... node  #0, CPUs:      #1 #2 #3"

NOT print_smp_config — `announce_cpu` (arch/x86/kernel/smpboot.c:954,
the system_state < SYSTEM_RUNNING branch; call :1039 in the per-cpu
bringup): first secondary prints "x86: Booting SMP configuration:"
(smpboot.c pr_fmt); then `printk(KERN_INFO ".... node %*s#%d, CPUs:  ",
node_width - num_digits(node), " ", node)` with node_width =
num_digits(num_possible_nodes())+1 = 2 → ONE pad space ("node  #0");
then the BSP leg prints only the `%*s` padding `width + 1` (3 spaces,
width = num_digits(num_possible_cpus())+1 = 2); each secondary
`pr_cont("%*s#%d", width - num_digits(cpu), " ", cpu)` in ASCENDING
cpu id (bringup_nonboot_cpus) → ", CPUs:  " + 3 + " #1" + " #2" +
" #3" = the golden's six spaces before "#1" ✓ byte-composed.

### Boundary B-33-1 (fail loud): the RSDP walk or the state machine

The walk failures (no RSDP/checksum, no MADT, BAD_MADT_ENTRY,
disabled/x2apic LAPIC entries, non-identity APIC enumeration,
ncpus > NR_CPUS(64), multi-domain or incomplete SRAT) + the
`nr_cpus=`/`maxcpus=`/`possible_cpus=`/`nosmp` cmdline tokens (they
rewrite setup_max_cpus/possible/online — the count legs above) + the
boot verification pass (ncpus == 4, the pinned VM). Never emitted on
the golden path.

### Boundary B-33-2 (documented deferral): the calibration domain

The L147-L149 `calibrate_delay_direct() dropping ... bogoMips
estimate` lines (init/calibrate.c — per-possible-CPU delayed-calib
estimates, count AND values run-variant) + L151 "smpboot: Total of
%d processors activated (%lu.%02lu BogoMIPS)" (smpboot.c
`smp_cpus_done` — the sum of per-cpu loops_per_jiffy). The FOUR
GOLDENS THEMSELVES DISAGREE (38112.37 / 31446.54 / 34505.41 /
32165.96; drop-line count 2-3 with different estimates) → the same
host-timing/tsc_khz domain as the deferred L122-L123 + L139-L140.
Not emitted; not verified; no hardcoding.

## 15. M-B.34 addendum — the post-Memory initcalls window (golden L153-L155, L157-L158, L160-L161)

Landed with this design (payload `mb34_post_memory_window(zp)`,
emitted immediately after "Memory:" L152; `check_rcu_window.py`
gains section **[4]** — the post-Memory window [Memory → "ACPI: 1
ACPI AML tables"], golden-side assembled by 7 anchors, the
replacement side asserted as the ENTIRE post-Memory tail). The MB33
ACPI walk is refactored into the shared `acpi_topology()`.

### Inputs

* Topology: `acpi_topology()` (runtime, §14): ncpus=4, nnodes=1.
* Config pins (frozen defconfig): BASE_SMALL unset; NUMA=y;
  MAX_PAGE_ORDER=10 (mmzone.h:31, no ARCH_FORCE_MAX_ORDER);
  DEVTMPFS=y; NET=y; AUDIT=y (AUDITSYSCALL=y does NOT default
  audit_enabled on); THERMAL_GOV_STEP_WISE=y with FAIR_SHARE /
  USER_SPACE / BANG_BANG "is not set"; CPU_IDLE_GOV_MENU=y (LADDER,
  TEO "is not set"; GOV_HALTPOLL=y but rating-gated below).

### L153 — "devtmpfs: initialized"

`devtmpfs_init` (drivers/base/devtmpfs.c:532, pr_fmt "devtmpfs: ";
CONFIG_DEVTMPFS=y). The late timestamp is the kthread mount
scheduling, not a data dependency — emission follows golden order.

### L154 — "posixtimers hash table entries: 2048 (order: 3, 32768 bytes, linear)"

`posixtimer_init` (kernel/time/posix-timers.c:1555, core_initcall):
size = roundup_pow_of_two(512 * num_possible_cpus()) = 2048
(BASE_SMALL unset); `alloc_large_system_hash` (mm/mm_init.c:2308)
with EXPLICIT numentries and low_limit == high_limit == size: the
adaptive nr_kernel_pages/scale legs are NOT taken; max = high_limit
→ entries == size == 2048; bucketsize = sizeof({spinlock_t;
struct hlist_head;}) = 16 → bytes = 32768, order = get_order = 3;
`hashdist`: HASHDIST_DEFAULT = IS_ENABLED(CONFIG_64BIT) = true
(memblock.h:603) BUT `fixup_hashdist()` (mm_init.c:671, CONFIG_NUMA)
clears it when num_node_state(N_MEMORY) == 1 (nnodes == 1 here!) →
the alloc_pages_exact branch → "linear".

### L155 — "futex hash table entries: 1024 (65536 bytes on 1 NUMA nodes, total 64 KiB, linear)."

`futex_init` (kernel/futex/core.c:2095, core_initcall): hashsize =
roundup_pow_of_two(max(4, 256 * ncpus / nnodes)) = 1024; bucketsize
= sizeof(struct futex_hash_bucket {atomic_t; spinlock_t; struct
plist_head;} ____cacheline_aligned_in_smp) = 64; size = 65536 (the
per-node "%lu bytes"); order = 4 ≤ MAX_PAGE_ORDER → "linear";
"total %lu KiB" = size * nnodes / 1024 = 64; trailing '.' in the
literal (futex.c:2140).

### L157 — "NET: Registered PF_NETLINK/PF_ROUTE protocol family"

`netlink_proto_init` (net/netlink/af_netlink.c:2965, core_initcall)
→ `sock_register` (net/socket.c) pr_info("NET: Registered %s
protocol family\n", pf_family_names[ops->family]) with
pf_family_names[PF_NETLINK] = "PF_NETLINK/PF_ROUTE"
(net/socket.c:193). (PF_UNIX/PF_LOCAL registers later — golden L272,
a later window.)

### L158 — "audit: initializing netlink subsys (disabled)"

`audit_init` (kernel/audit.c:1737, postcore_initcall :1773):
str_enabled_disabled(audit_default), the static
`audit_default = AUDIT_OFF` (audit.c:82) — only `audit=` (audit_setup
early_param :1782-1787) flips it; the B-34-1 token gate proves
absence → "disabled". (audit_initialized == AUDIT_DISABLED would
skip the print entirely — also an audit=0 leg.)

### L160 — "thermal_sys: Registered thermal governor 'step_wise'"

`thermal_register_governors` loop (drivers/thermal/thermal_core.c:
185-200, pr_fmt KBUILD_MODNAME "thermal_sys: ") over the governor
table — the frozen defconfig enables ONLY step_wise → one print.

### L161 — "cpuidle: using governor menu"

`init_menu` (drivers/cpuidle/governors/menu.c:539, postcore_initcall;
the governors Makefile link order ladder,menu,teo,haltpoll with
LADDER/TEO unset → menu first among enabled) →
`cpuidle_register_governor` (drivers/cpuidle/governor.c:79-102):
`!cpuidle_curr_governor` → `cpuidle_switch_governor` →
pr_info("cpuidle: using governor %s\n") (:70). haltpoll (init gated
by kvm_para_available(); rating 9 < menu's 20) never switches →
single print. The initcall-order consistency check: golden order
audit (postcore, kernel/) → thermal (postcore, drivers/thermal) →
cpuidle (postcore, drivers/cpuidle) matches the vmlinux link order.

### Boundary B-34-1 (fail loud): the state-machine boot gates

`audit=` (flips disabled→enabled AND audit_initialized),
`hashdist=` (alloc_large_system_hash vmalloc leg),
`futex_hashsize=` (the explicit-size override), `cpuidle` (the
`cpuidle=`/`cpuidle.governor=`/`cpuidle_off` family — governor
selection). Plus the boot verification pass: composed sizing (2048 /
1024 entries) vs the pinned VM.

### Boundary B-34-2 (documented deferral): the wall-clock domain

Golden L156 "PM: RTC time: 02:19:19, date: 2026-12-17" (an RTC
readout — goldens show 02:19:19 / 04:27:26 / 03:09:19 / 03:09:21)
and L159 "audit: type=2000 audit(1797473958.495:1): ..." (embeds the
wall-clock xtime + the boot-time offset — goldens diverge in both
fields). Not emitted, not verified, no hardcoding; same class as the
calibration/tsc deferrals (§14 B-33-2).

## 16. M-B.35 addendum — the device-probe window (golden L162-L164, L170-L175)

Landed with this design (payload `mb35_device_probe_window(zp)`,
golden order between the cpuidle line and "ACPI: 1 ACPI AML
tables"; `check_rcu_window.py` section [4] grows nine modeled lines
→ 16). The rsdp/root/entry walk is refactored into shared helpers
(`acpi_rsdp` / `acpi_root` / `acpi_find_table`; `acpi_topology` now
built on them).

### L162 — "PCI: ECAM [mem 0xb0000000-0xbfffffff] (base 0xb0000000) for domain 0000 [bus 00-ff]"

`acpi_parse_mcfg` (arch/x86/pci/mmconfig-shared.c:645+) →
`pci_mmconfig_add` (:101-117, pr_fmt "PCI: "): the RUNTIME MCFG
table (struct acpi_table_mcfg = header 36 + reserved u64 → entries
at 44; acpi_mcfg_allocation: address u64, segment u16, start/end
bus u8 at +10/+11, 16 bytes — multiple entries = B-35-1 drift) +
`pci_mmconfig_alloc` (mmconfig-shared.c:89-91) res = [addr +
PCI_MMCFG_BUS_OFFSET(start), addr + PCI_MMCFG_BUS_OFFSET(end + 1) - 1]
with PCI_MMCFG_BUS_OFFSET(bus) = bus << 20 (arch/x86/include/asm/
pci_x86.h:193 — 1 MiB per bus: 256 devfn x 4 KiB config space). The
%pR form: lib/vsprintf.c resource_string
mem_spec = SPECIAL|ZEROPAD width MEM_RSRC_PRINTK_SIZE = 10 ("0x" +
8 digits min) = the payload hash010llx; "(base %#lx)" minimal hex;
"%04x" segment, "%02x-%02x" buses.

### L163 — "PCI: ECAM [...] reserved as E820 entry"

The E820-check leg (mmconfig-shared.c:525-545): taken iff
`dmi_get_bios_year() < 2016 && raw_pci_ops` (dmi_get_bios_year
mirrored: the "_SM_" anchor scan over [0xF0000, 0x100000) step 16 +
header checksum + the type-0 table string #3 "MM/DD/YYYY" trailing
year; absent → **-1**, which is < 2016 — the kernel's own leg);
`is_mmconf_reserved(e820__mapped_all)`: a boot-e820 entry with
`addr <= res_start && res_end < addr+size && type == E820_RESERVED(2)`
(e820__mapped_all). Coverage → the print; non-coverage → the kernel
would disable mmconfig (drift) → fail loud. A >= 2016 year skips
this print (drift vs the golden) → fail loud.

### L164 — "PCI: Using configuration type 1 for base access"

THE REAL PORT PROBE, mirroring pci_check_type1 (arch/x86/pci/
direct.c:223-241): outb(0x01, 0xCFB), save CF8, outl(0x80000000,
CF8), inl(CF8) readback, pci_sanity_check (:200-220: the dev0/reg0
dword not in {0xffffffff, 0, 0x0000ffff, 0xffff0000}), restore CF8.
Then pci_direct_init's printk (:267). dword CF8/CFC port access is
proven by the reference boot itself (the golden line witnesses the
inl paths — the size==1 QEMU caveat is serial-device-specific).
Probe failure would take the type-2 leg (different print) → fail
loud. The PCI_HAS_IO_ECS extended-access print stays pinned off
(pci_probe default; golden has no "for extended access" line).

### L165-L169 — the five `mtrr:` lines — BOUNDARY B-35-2 (deferral)

`mtrr_state_warn` (generic.c:727-745) prints per `smp_changes_mask`
(FIXED|VARIABLE|DEFTYPE bits) accumulated by the per-AP
set_mtrr/mtrr_ap_init MSR-state comparisons during secondary-CPU
sync — a CROSS-CPU MSR comparison the single-context payload cannot
perform (no AP contexts exist at this boot stage; the same MSR/
exception-infra domain as the deferred L122-123/L139-140). Not
emitted; not verified; no hardcoding (the goldens are byte-stable
here, but stability ≠ derivability at this stage).

### L170 — "kprobes: kprobe jump-optimization is enabled. All kprobes are optimized if possible."

`init_optprobes` (kernel/kprobes.c:2853-2865, subsys_initcall,
CONFIG_OPTPROBES=y) → `optimize_all_kprobes` (:958-979):
`kprobes_allow_optimization` starts false → the once-print.

### L171/L172 — the HugeTLB report pair

`report_hugepages` (mm/hugetlb.c:3727-3741) over the SINGLE default
hstate — x86 HUGETLB_PAGE_ORDER = 9 (2 MiB; hugepages=/
default_hugepagesz= tokens gate; the 1G gigantic hstate exists only
with such params), `h->nr_huge_pages = 0` (no boot param).
`string_get_size(huge_page_size, 1, STRING_UNITS_2)`
(lib/string_helpers.c:40-141, Napier's algorithm; the payload
`string_get_size_2` mirror incl. the rounding[500,50,5] + " B" legs)
→ "2.00 MiB"; `hugetlb_vmemmap_optimizable_size`
(hugetlb_vmemmap.h:34-48) = pages_per_huge(512) *
sizeof(struct page)(64, x86_64 defconfig layout) -
HUGETLB_VMEMMAP_RESERVE_SIZE(4096) = 28672 → 28 KiB
(CONFIG_HUGETLB_PAGE_OPTIMIZE_VMEMMAP=y; is_power_of_2(64)).

### L173-L175 — the three "ACPI: Added _OSI(...)" lines

The `osi_setup_entries` static table (drivers/acpi/osi.c:41-46,
all enable=true) → the install loop (:195-216, pr_fmt "ACPI: ")
printing in table order (Module Device → Processor Device →
Processor Aggregator Device); CONFIG_ACPI_OS/`osi=` tokens gate.

### Boundary B-35-1 (fail loud)

No/short/bad-checksum MCFG, multi-entry MCFG, DMI year >= 2016,
no RESERVED e820 coverage of the ECAM range, conf1 probe failure,
the `pci=`/`hugepages`/`osi=`/`memmap=` boot tokens, and the
composed-firmware verification pass (ECAM base/segment/bus range vs
the pinned VM).

## 17. M-B.36-F addendum — the ACPI-load / namespace / PCI-root window
(golden L176, L178-L184, L188-L195)

FUNCTIONAL-FIRST unit (AGENTS.md 2026-12-18 discipline): the payload
`mb36f_acpi_window(zp)` emits the window from a LIVE parse of the
VM's firmware through the in-tree `rust/drivers/acpi/acpi-parse` crate — every
printed value is a parsed input or a baseline-algorithm computation;
no table constants, no golden constants, no size formulas. The crate
mirror sites: `tbxfroot.c` (RSDP scan/validation), `tbutils.c`
(root-table walk; FADT special-casing), `tbfadt.c` +
`include/acpi/actbl.h` (conversion; offsets compiled via offsetof —
see the crate's offset-pin tests), `psargs.c`/`psloop.c`
(namespace builder: PkgLength widths — 1-byte bits[5:0], multi-byte
byte0 bits[3:0] with byte k at bit 8k-4 — PkgLength covering itself
excluding the opcode, ACPI-1.0 strings without a length field when
table revision < 2, ACPICA's Field-object attach-to-region rule and
NamedField-as-node with the pkg-length bit width), `rsaddr.c`/
`rsmisc.c` (descriptor → internal conversions; the 1BITFLAG moves),
`resource.c`/`vsprintf.c` consumers mirrored on the payload side.

### Line-by-line producers

* **L176** — `tbxfload.c::acpi_load_tables` `tables_loaded`: the
  DSDT (`FADT.Xdsdt` with the `acpi_tb_select_address` supersession)
  plus every root-list SSDT/PSDT/OSDT that validates; each is
  actually namespace-parsed here (`acpi_ns_load_table` mirror), any
  failure is the `tables_failed` leg that deletes the golden line
  (sentinel, never a silent different count).
* **L178** — `bus.c::acpi_bus_init` (pr_info after the load chain).
* **L179** — `sleep.c::acpi_sleep_init` supported string: S0 fixed;
  S1-S3 via `acpi_sleep_suspend_setup`'s loop, S4 the hibernate
  leg, S5 the power-off leg — each `acpi_get_sleep_type_data`
  (`hwxface.c:335`): the ROOT `_Sx_` object is a Package with
  `count >= 1` (count 0 → AE_AML_PACKAGE_LIMIT) whose first two
  elements are Integers (`AE_AML_OPERAND_TYPE` otherwise).
  `acpi_sleep_state_supported`'s reduced-hardware conjunct is inert
  for non-reduced FADTs (gated).
* **L180** — `bus.c::acpi_bus_init_irq` (bus.c:1244) over the
  x86 `acpi_irq_model`: IOAPIC iff the MADT entry walk
  (`arch/x86/kernel/acpi/boot.c` registration leg) yields ≥ 1
  IOAPIC entry; PIC/NMI/etc. legs are out of model.
* **L181/L182** — `arch/x86/pci/acpi.c::pci_acpi_crs_quirks`
  (:198): `year = dmi_get_bios_year()` (the mb35 SMBIOS mirror);
  `iomem_resource.end = (1 << phys_bits) - 1` (CPUID
  0x80000008 EAX[7:0], `setup.c`); `year∈[0,2008) && end ≤
  0xffffffff` → !use_crs; `year >= 2023` → !use_e820; dmi quirk
  table (vendor/board matches — QEMU never matches) and the
  `pci=` user legs (token-gated). Golden prints Using/Using; any
  other combination prints "Ignoring" — sentinel.
* **L183** — `evgpeblk.c::acpi_ev_initialize_gpe_block`: iterate the
  GPE0 block's indices (`gpe0_count` = (byte_len/2)·8 with the
  X-GAS bit_width supersession), enable each index having a
  `_GPE._Exx` or `_Lxx` method (NAMESPACE lookup — the registers are
  never read on this path), then
  `ACPI_INFO(("Enabled %u GPEs in block %02X to %02X", count, 0,
  gpe0_count-1))` — `%02X` uppercase (evgpeblk.c:490).
* **L184** — `acpi_pci_root_add`: the bridge is the namespace node
  whose `_HID` equals `EisaId("PNP0A08")` = `0x080ad041` (the
  golden's own `acpi PNP0A08:00` witness), name = its NameSeg,
  domain = `_SEG` (absent → 0), bus range = the `_CRS` bus-number
  descriptor's min..min+len-1 (SeaBIOS writes max consistently).
* **L188** — `probe.c::pci_register_host_bridge` pr_info leg
  (x86's `pci_create_root_bus(NULL, ...)`) with
  `bus->number = bridge->busnr = secondary.start`.
* **L189-L195** — `acpi_pci_probe_root_resources`
  (`drivers/acpi/pci_root.c:892`: `acpi_dev_get_resources` over the
  `_CRS` ResourceTemplate buffer + the
  `IORESOURCE_IO|MEM|MEM_8AND16BIT` = 0x310 type mask dropping the
  bus descriptor; `acpi_pci_root_remap_iospace` is inert on x86 —
  no `PCI_IOBASE`) → x86 `pci_acpi_root_prepare_resources`
  use_crs leg dropping `resource_is_pcicfg_ioport`
  (`[io 0xCF8-0xCFF]`; the `!use_crs` leg prints "host bridge
  window ... (ignored)" + e820-derived windows — out of model) →
  `acpi_pci_root_validate_resources` (clip/"not CPU addressable"/
  `resource_union` expansion legs = sentinels) →
  `pci_create_root_bus` → `pci_register_host_bridge` coalesce
  (`res->flags != next->flags || offset` skip; `end+1 == start`
  merge) → per-entry `dev_info "root bus resource %pR%s"` with
  `offset==0 → addr=""`, the bus range appended LAST by
  `pci_add_resource` (`probe.c` `pci_acpi_root_create` — its print
  carries no WINDOW suffix: `root->secondary.flags` is
  IORESOURCE_BUS only). `%pR` = `lib/vsprintf.c::resource_string`:
  `io  ` + `%#06x`-form (min 4 digits), `mem ` + `%#010x`-form
  (min 8), `bus ` + `%02x` plain, numbers EXPAND past the widths
  (the qword windows print 9 digits), and " window" iff
  IORESOURCE_WINDOW — set by `acpi_decode_space` iff
  `producer_consumer == ACPI_PRODUCER`, and **ACPI_PRODUCER is
  0x00** (`acrestyp.h:114`, the `rsaddr.c:185` 1BITFLAG move copies
  the info byte's bit 0 raw): info bit0 == 0 → producer → "window"
  (all SeaBIOS large descriptors carry 0x00/0x0C).

### Boundaries

B-36-1 (fail loud, never emitted on the golden path): the
`acpi=`/`pci=`/`noapic`/`noacpi` boot tokens; bad FADT/DSDT/SSDT/
root-table checksums; reduced-hardware FADT; missing DSDT; SSDT
namespace-parse failure; missing/bad MADT or zero IOAPIC entries;
populated GPE1 block (a second "Enabled ... GPEs" pair); `_Exx` AND
`_Lxx` for one GPE; DMI-year/phys_bits combinations printing
"Ignoring"; `_CRS` parse failure or a METHOD `_CRS`; root bridges
count != 1; windows clipped/non-addressable/overlapping; domain or
bus values exceeding the `%04x`/`%02x` widths.

B-36-2 (documented deferral — the AML interpreter domain, NOT
emitted): **L177** `ACPI: \_SB_: platform _OSC: OS support mask
[002a7eee]`, **L185-L187** the `acpi PNP0A08:00: _OSC:` supports/
does-not-support/now-controls trio, **L196** `acpi PNP0A08:00: OS
native features: ...` — all require executing the `_OSC` methods
(interpreter + operation regions). The checker [5] assembles the
window around them (they are NOT anchored); the classification doc
carries the per-line integration obligations.

Verification: crate tests (12) diff the parse against FOUR live-VM
fixtures (DSDT+FADT per size, capture provenance recorded);
namespace totals reconciled against an independent offline walker;
boot matrix ×8 → checker [5] 16/16 byte-identical per size while
the resource windows DIFFER across the four VMs (functional
derivation demonstrated under firmware variation).

## 18. M-B.37-F addendum — the PCI host-bridge / bus-0 enumeration
window (golden L197-L216)

FUNCTIONAL-FIRST unit: the payload `mb37f_pci_enumeration_window()`
walks bus 0 with REAL conf1 config traffic (the golden's own
"Using configuration type 1 for base access" witnesses the same
mechanism) and emits the window from what the live VM answers. The
20-line window is byte-identical across all four goldens (SeaBIOS
pins device BARs low, independent of RAM size); the window was
re-pinned before starting (diff of the four goldens between the
"OS native features" anchor and the last "1f.3: BAR 4" line: zero
delta, 21 lines including the deferred B-36-2 anchor line).

### Config mechanism

`arch/x86/pci/direct.c` `pci_conf1_read/:20-40`/`pci_conf1_write` +
`PCI_CONF1_ADDRESS` (:18-19): CF8 entry
`0x80000000 | bus<<16 | devfn<<8 | reg&0xFC` (the `>>` byte-lane
form `0xF00<<16` leg is dead under the window's reg≤0xFF accesses),
then the size-exact access at CFC + (reg & (size-1)). First-draft
deviation `devfn<<11` recorded in the evidence README + code comment.

### The walk (probe.c)

`pci_scan_child_bus`→`pci_scan_slot` (root bus: `only_one_child`
= 0, `hypervisor_isolated_pci_functions` false, `pci_ari_enabled`
false → 32 slots, next_fn rule: fn>7 stop; `dev && !multifunction`
stop; fn0 absent stops the slot, fn>0 absent continues). Presence:
`pci_bus_generic_read_dev_vendor_id` :2575 — dword 0 ∈ {~0, 0,
0x0000ffff, 0xffff0000} ⇒ absent; RRS vendor 0x0001 (the
`pci_bus_wait_rrs` timeout family) = sentinel B-37-1.

Per function, in baseline print order:
1. `pci_setup_device` :2094 — `pci_info(dev, "[%04x:%04x] type %02x
   class %#08x %s\n", vendor, device, hdr_type, class,
   pci_type_str(dev))`; class = dword 0x08 >> 8; hdr = byte 0x0E &
   0x7f; the type string needs `set_pcie_port_type` (runs before the
   print): `pci_find_capability(PCI_CAP_ID_EXP)` =
   `__pci_bus_find_cap_start` (status word 0x06 CAP_LIST bit 4,
   start byte 0x34) + the `PCI_FIND_NEXT_CAP` walk (TTL 48, break on
   pos < 64, ALIGN_DOWN 4, id 0xff break, next = ent>>8). pcie:
   the 11-entry string table indexed (cap word @+2)>>4)&0xf; else
   hdr-based (normal → "conventional PCI endpoint"; a non-normal
   header on bus 0 = sentinel: bridge prints + child-bus scan).
2. `pci_read_bases(dev, 6, PCI_ROM_ADDRESS)` :325 — PCI_COMMAND
   decode-disable if any of IO|MEM set; `__pci_size_bars` per BAR
   (read orig, write ~0, read size, write orig; ROM uses the
   0xFFFF0000 mask); restore COMMAND; then `__pci_read_base`
   :200-327 per BAR with a RE-READ of the restored BAR value:
   possible-error zeroing of sz/l; `decode_bar` :117 (bit0→IO, bit3
   →PREFETCH, type-bits 0b10→MEM_64); masks IO `~3 &
   IO_SPACE_LIMIT(0xffff)` = 0xfffc, mem `0xFFFFFFF0`, ROM
   `0xFFFF0000`; 64-bit: fold dword@+4 (+sizes[1], mask |= ~0<<32);
   `!sz64` → fail (no print); `pci_size` :150 (0 = the FW_BUG
   "can't size" print = sentinel); print `"%s %pR\n"` =
   `pci_resource_name` ("BAR 0".."BAR 5"/"ROM") + the %pR print
   (mb36f printer + suffixes " 64bit"/" pref" in vsprintf order).
   Loop consumption: the upper half is skipped only when the lower
   half's resource SURVIVED with MEM_64 (the return reads res->flags
   AFTER the fail-leg `res->flags = 0`). ROM resource pre-flags
   MEM|PREFETCH|READONLY|SIZEALIGN (→ the print always carries
   " pref"); the ROM-enable bit sets only IORESOURCE_ROM_ENABLE
   (no print effect).
3. `pci_device_add` :2732 → `pci_configure_device` →
   `pci_configure_extended_tags` :2279 (per-device output sits after
   the device's BAR lines): gate `pci_is_pcie`, DevCap (cap+0x04)
   bit `PCI_EXP_DEVCAP_EXT_TAG` 0x20, `!host->no_ext_tags`
   (quirk_amd/… legs, 8086:29c0 ∉ — golden VM), then DevCtl
   (cap+0x08) bit 0x0100 clear ⇒ "enabling Extended Tags" + the
   read-modify-set WRITE.
4. `pci_fixup_device(pci_fixup_header)` :2752, observable legs only:
   * `pci_fixup_video` (arch/x86/pci/fixup.c:340-398,
     CLASS_HEADER, class 0x0300, class_shift 8; the VGA-routing
     walk is vacuous on the root bus; `vga_default_device()` NULL
     at this stage — vgaarb unimplemented, golden prints the line):
     PCI_COMMAND & (IO|MEM) ⇒ `pci_disable_rom` side effect (ROM
     BAR bit0 cleared), res := [0xC0000, 0xC0000+0x20000-1]
     MEM|ROM_SHADOW|PCI_FIXED (no suffixes in %pR) ⇒ "Video device
     with shadowed ROM at %pR".
   * `quirk_ich7_lpc` (quirks.c:990-1016 — the 13-id table incl.
     ICH9_8 0x2918 = this VM's LPC): `ich6_lpc_acpi_gpio` (byte
     0x44 & 0x80 ⇒ quirk_io_region(0x40, 128, "ICH6 ACPI/GPIO/TCO");
     byte 0x4c & 0x10 ⇒ (0x48, 64, "ICH6 GPIO") — both read live;
     this VM: ACPI bit set, GPIO bit clear) + the four
     `ich7_lpc_generic_decode` dwords (bit0 gate, "%s PIO at %04x
     (mask %04x)" base=val&0xfffc, mask=(val>>16)&0xfc|3 — all four
     bits 0 on this VM). `quirk_io_region` :659-687: config WORD,
     `&= ~(size-1)`, 0 ⇒ silent, else parent claim among the
     root-bus resources (the M-B.36-F merged IO windows; failure ⇒
     the baseline's "can't claim" prints = sentinel B-37-1) ⇒
     "quirk: %pR claimed by %s".

### Verification

check_rcu_window.py [5] replacement tail cut at the first
device-line anchor (`DEV_RE`); new [6] compares the golden span
(first device line → before "ACPI: PCI: Interrupt link") against the
replacement tail byte-exactly. Boot matrix ×8 → 20/20 DIFF-PASS,
[6] 20/20 byte-identical on all four VMs; [5] unaffected. The debug
capture of the first-draft CF8 encoding bug (devfn<<11 → only slot 0
answered; isolated with the slot-1 liveness re-probe BEFORE any
writes had run, which also exonerated the BAR-sizing writes) is the
unit's fail-loud trail.

## 19. M-B.38-F addendum — the ACPI PCI interrupt-link window (golden L217-L232)

The sixteen `ACPI: PCI: Interrupt link %s configured for IRQ %d`
lines, byte-identical across all four goldens, produced by
drivers/acpi/pci_link.c: the scan handler bound to `_HID` "PNP0C0F"
(link_device_ids) runs `acpi_pci_link_add` per device in namespace
DFS order (16 devices here: LNKA-LNKH, GSIA-GSIH — DSDT order, which
is the golden order). Per device acpi_bus_attach first evaluates
`_STA` (acpi_bus_get_status: AE_NOT_FOUND defaults to
PRESENT|ENABLED|RUNNING|FUNCTIONING = 0xF, bus.c:87-91; `!present`
skips the device entirely — no lines). add() then runs
`acpi_pci_link_get_possible` (_PRS; debug-only output — nothing
observable, never fails the add), `acpi_pci_link_get_current`
(`acpi_strict` is 0 at boot so its _STA leg is skipped;
`acpi_walk_resources(_CRS)` + `acpi_pci_link_check_current` take the
FIRST non-blank IRQ/ExtIRQ descriptor's `interrupts[0]`), prints the
"configured for IRQ %d" line UNCONDITIONALLY (the return value is
ignored — a failed get_current still prints `link->irq.active` = 0),
prints "Interrupt link %s disabled" iff `!status.enabled`, and ends
with `acpi_evaluate_object(handle, "_DIS")` — real hardware: for the
LNK family the _DIS body is `BitOr (PRQx, 0x80, PRQx)`, i.e. the
PIRQRC[x] config-register disable-bit write. The printed name is
acpi_device_bid: the NameSeg with trailing '_' trimmed
(acpi_device_get_busid: `for (i = 3; i > 1; ...)`, e.g. "SF8_"→"SF8"
but "LNKA" unchanged).

Firmware side (decoded byte-exactly from the fixture DSDTs by the
acpi-parse crate; verified on every boot's live namespace): each LNK
link is `Device (LNKx) { Name(_HID, EisaId("PNP0C0F")),
_STA = Method(0){ Return(IQST(PRQx)) }, _CRS = Method(0){
Return(IQCR(PRQx)) }, _DIS = Method(0){ BitOr(PRQx,0x80,PRQx) },
_SRS = Method(1){...}, _PRS = static ExtIRQ{5,10,11} }`; the GSIs
share `_HID` PNP0C0F with STATIC `_CRS`/`_PRS` ExtIRQ descriptors
(GSIs 16..23) and NO `_STA` (=0xF default, hence never "disabled").
PRQx are 8-bit ByteAcc NamedFields of OperationRegion
`PCI0.SF8_.PIRQ` (PCI_Config, `_ADR` 0x001F0000 → LPC device 00:1f.0,
offset 0x60, length 0xc — PIRQRC[A:H]; E-H sit behind a 32-bit
ReservedField at 0x68) declared at `_SB_` scope, so the fields land
at `_SB_.PRQA..PRQH`. `IQST(v)` = `If(BitAnd(0x80, v)){ Return(9) }
Return(11)` (bit7 = the disable bit; the golden shows 11 → enabled);
`IQCR(v)` builds a 11-byte ExtIRQ resource template
`89 06 00 09 01 [irq u32] 79 00` in a local Buffer PRR0, writes
`BitAnd(v, 0x0f)` into the CreateDWordField PRRI at byte 5 and
Returns the buffer. AML calls encode as NameString immediately
followed by the argument NameSeg (no delimiter) — the fixture bodies
`a4 49 51 53 54 50 52 51 41` are `Return (IQST (PRQA))`.

Implementation (main.rs, after mb37f_pci_enumeration_window in the
flag-gated mid-window section): a pinned AML-evaluation subset
exactly covering these bodies — constants (Zero/One/Byte/Word/DWord/
QWord/Ones), Arg0, local Name (Buffer/int), CreateDWord/Word/ByteField
views, Store (incl. NULL target), BitAnd/BitOr (own Target SuperName,
NULL `00` allowed), If, Return, NameSeg terms resolving to locals
(buffer/view/int), namespace Method calls (depth ≤ 2, 1-arg) and
NamedField reads/writes. NamedField access resolves the owning
OperationRegion with the ACPICA scope-chain name search (current
scope, then each parent) and mirrors
`acpi_ev_pci_config_region_setup` (device/function from the parent
DEVICE's `_ADR`, bus from the root-bridge ancestor `_HID`
PNP0A03/PNP0A08's `_BBN` — absent = 0, cross-checked against the
M-B.36-F MB36F_ROOT facts) and `acpi_os_read/write_pci_configuration`
→ raw_pci_read/write → the SAME conf1 port sequence as M-B.37-F, so
the IRQ numbers and the _DIS writes are the live VM's own register
state. Returned Buffers are materialized into the CALLER's frame
(ACPICA returns the buffer object; the callee's locals die).
Descriptor decode is `resources::first_link_irq` (acpi-parse):
record-first + validate-whole (the baseline builds the resource list
before acpi_walk_resources runs, so a malformed buffer fails even
when an IRQ appeared earlier), small IRQ mask → lowest set bit,
ExtIRQ `interrupts[0]`, blanks pass, no IRQ ⇒ 0 (still prints
"for IRQ 0"), missing/non-trailing EndTag or count overrun ⇒ fail
loud. Anything outside the pinned program shapes ⇒ sentinel B-38-1
`FERRINUX-PANIC-MODEL: interrupt-link window out of model`.

Classification: PARTIAL MODEL — the window's values are FUNCTIONAL
(live AML evaluation + live conf1 traffic through the baseline's own
addressing chain), while the full ACPICA interpreter, ACPI scan/bus
lifecycle, link routing (pci_link.c irq creation,
acpi_penalize_smi_irq) and _SRS/_PRS usage remain obligations.

### Verification

check_rcu_window.py: [6] replacement tail re-cut at the first
"ACPI: PCI: Interrupt link" anchor; new [7] compares the golden span
(first link line → before "iommu: Default domain type:") against the
replacement tail byte-exactly. Boot matrix ×8 → 20/20 DIFF-PASS
(image sha256 e92c9a79…, record build-record-mb38f.json; logs/ and
cmp-*.txt in docs/evidence/mb38f-interrupt-link-20261218/); [7] 16
lines byte-identical on all four VMs, [6] unaffected (still 20).
Crate side: 4 new acpi-parse tests (bodies retained verbatim, PIRQ
region + PRQx geometry, GSI _CRS/_PRS first-IRQ across all four
fixtures, first_link_irq semantics incl. fail-loud legs). Debug
trail (fail-loud in action): two first-draft bugs — (a) the
MultiNamePrefix count byte was not skipped before the NameSegs,
misaligning the PIRQ region name and failing `_STA` first (host-side
replica of the evaluator with per-Err-site line tracing,
rust/drivers/acpi/acpi-parse/examples/eval38.rs, pinpointed it in one iteration);
(b) `Return(Buffer)` leaked the CALLEE's buffer slot index into the
caller after the callee frame died, yielding an empty _CRS buffer —
caught by the same replica printing `len 0`. Both fixed; instrument
ferrinux.link38dbg removed before landing.

## 20. M-B.39-F addendum — the level-4 initcall window (golden L233-L250)

The block from `iommu: Default domain type: Translated` through the
per-VM `e820: register RAM buffer resource [mem …]` run (18 lines per
config: 16 byte-identical across the four goldens + 2 RAM-dependent),
produced by ONE initcall level of the reference build.

### Execution-order fact (the load-bearing pin)

The reference build's actual initcall table (System.map
`__initcall4_start..__initcall5_start`, 122 entries, decoded from
vmlinux.unstripped `.init.data` with the 4-byte relative-
`initcall_entry_t` encoding) places every producer at LEVEL 4 in this
link order: idx 59 `iommu_subsys_init`, 64 `init_scsi`, 69 `usb_init`,
73 `pps_init`, 74 `ptp_init`, 84 `alsa_sound_init`, 102 `netlbl_init`,
104 `pci_subsys_init`. This v7.3.9 puts the source-level
`subsys_initcall` macro of the whole cluster in the level-4 section
(the Kbuild-object link order — arch/ first, drivers/, sound/, net/ —
is irrelevant to the inter-cluster order here because the table itself
is the fact of record; the frozen-source `subsys_initcall` citations
still identify the functions). The slice between those indices is the
complete producer set for L233-L250 (their initcalls print nothing
observable in this window).

### Producers (frozen tree)

- iommu.c:228-256 `iommu_subsys_init` (pr_fmt "iommu: "): reference
  .config `# CONFIG_IOMMU_DEFAULT_PASSTHROUGH is not set` →
  `iommu_set_default_translated(false)`; `# CONFIG_IOMMU_DEFAULT_DMA_STRICT
  is not set` → `iommu_dma_strict = false` (iommu.c:47) → the
  `!passthrough && !strict` leg upgrades the default to `IOMMU_DOMAIN_DMA_FQ`;
  `iommu_domain_type_str` (iommu.c:211-220) stringifies BOTH DMA and
  DMA_FQ as "Translated"; not-passthrough → the policy line prints
  "lazy". The command-line legs (`iommu=`/`iommu.passthrough=`/
  `iommu.strict=` flipping `iommu_cmd_line` + the " (set via kernel
  command line)" suffix) and the `cc_platform_has(CC_ATTR_MEM_ENCRYPT)`
  passthrough override are PINNED OUT: an iommu option token on the
  live command line ⇒ sentinel B-39-1 (the cc leg is only reachable
  through that token on this config).
- scsi.c:1062 `init_scsi` `printk(KERN_NOTICE "SCSI subsystem
  initialized\n")`.
- usb.c:1222-1248 `usb_init`: `usb_acpi_register()` (usb-acpi.c:378,
  `register_acpi_bus_type`, glue.c:40 `pr_info("bus type %s
  registered")` with `.name = "USB"` usb-acpi.c:373, gate
  `!acpi_disabled` = the live ACPI-enabled fact) → `usb_register
  (usbfs_driver)` → `usb_hub_init()` → `usb_register_device_driver
  (usb_generic_driver)` — driver.c:1089 "%s: registered new interface
  driver %s" / :1014 "%s: registered new device driver %s" with
  module name "usbcore".
- pps.c:493-495 (PPS_API_VERS 1, PPS_VERSION "5.3.6", uapi pps.h:28/
  39-40); ptp_clock.c:715; sound/core/sound.c:418.
- netlabel_kapi.c:1524-1544: "domain hash size = %u" with
  `1 << NETLBL_DOMHSH_BITSIZE` = 128 (netlabel_domainhash.h:28);
  "protocols = UNLABELED CIPSOv4 CALIPSO"; the "unlabeled traffic
  allowed by default" line is the `netlbl_unlabel_defconf()` success
  path (any init failure panics — unreachable posture not modeled).
- legacy.c:58-77 `pci_subsys_init`: `x86_init.pci.init` =
  `pci_acpi_init` (boot.c:1671, ACPI-enabled live fact; `acpi_noirq=0`
  on this VM family — an `acpi=` deviation shifts EARLIER windows
  first, so no extra gate is modeled) → acpi.c:606-613 "Using ACPI for
  IRQ routing"; `pcibios_fixup_peer_bridges` silent on one root;
  `x86_init.pci.init_irq` = noop (set by pci_acpi_init);
  `pcibios_init` (common.c:501) with `raw_pci_ops` live (the M-B.37-F
  conf1 ops) → `pcibios_resource_survey` (i386.c:391): the
  `pcibios_allocate_bus_resources`/`allocate_resources` loops are
  silent on the golden VMs (their claim-failure prints are shadowed
  observable legs) → `e820__reserve_resources_late` (e820.c:1178-1229):
  per RAM entry of the LIVE kernel e820 table (this payload's
  MB5A_KERNEL_TABLE = the baseline `e820_table` object) start =
  addr+size, end = `round_up(start, ram_alignment(start)) - 1` with
  ram_alignment (e820.c:1160) = 64K below 1M / 1M below 16M / 64M
  above (by `pos >> 20`), skip `start >= end` (fully-aligned region
  ends — exercised by the 4096 VM's mid-RAM segment), cap
  `MAX_RESOURCE_SIZE` = `(resource_size_t)-1` (never taken), print
  "[mem %#010llx-%#010llx]"; `reserve_region_with_split` performs the
  resource-tree insert with split-and-continue on collision — silent
  on this VM family, shadow obligation; `ioapic_insert_resources`
  silent.

### Classification and sentinels

PARTIAL MODEL. FUNCTIONAL: the e820 RAM-buffer lines (live-table walk
through the baseline algorithm — both per-VM lines derived, e.g.
2048: [0x9fc00-0x9ffff] + [0x7ffdf000-0x7fffffff], 256: second line
[0xffdf000-0x0fffffff], matching the golden per config), the ACPI/PCI
gating facts, the conf1 `raw_pci_ops` presence fact. CONFIG-DERIVED:
the two iommu lines (pinned to the reference defconfig's
default-domain inputs). ANNOUNCE legs (binding subsystem obligations):
SCSI/USB/pps/ptp/ALSA/NetLabel; the `reserve_region_with_split`
resource-tree leg is shadowed. Sentinel B-39-1
`FERRINUX-PANIC-MODEL: l4-initcall window out of model`: iommu
command-line tokens present, or the ACPI-enabled fact missing.

### Verification

check_rcu_window.py: [7] replacement tail re-cut at the
"iommu: Default domain type:" anchor; new [8] compares the golden span
(iommu anchor .. end of the e820 RAM-buffer run) against the
replacement tail byte-exactly. Boot matrix ×8 (image sha256
8801c148…, build-record-mb39f.json) → **20/20 DIFF-PASS**, [8] 18/18
byte-identical on all four VMs; [6]/[7] unaffected. No debug trail —
the first smoke boot landed byte-exact on all 19 printed lines at the
2048 VM (both e820 RAM-buffer values derived), which the ×8 matrix
then confirmed per config.

## 21. M-B.40-F addendum — the VGA-arbitration window (golden L251-L254)

The four lines `pci 0000:00:01.0: vgaarb: setting as boot VGA device`
/ `bridge control possible` / `VGA device added:
decodes=io+mem,owns=io+mem,locks=none` / `vgaarb: loaded` —
byte-identical across the four goldens (same SeaBIOS std-VGA device
[1234:1111] class 0x030000 at slot 1 on every VM), produced by
`vga_arb_device_init` — `subsys_initcall_sync` in this v7.3.9
(drivers/pci/vgaarb.c): the level-5 SYNC section (the linker gathers
`.initcall5s` right after the level-5 base entries; between the
M-B.39-F level-4 tail and this cluster the golden prints nothing).

Chain: `misc_register(&vga_arb_device)` + `bus_register_notifier`
(silent) → `pci_get_subsys(ANY_ID…)` over the global device list (=
the M-B.37-F bus-0 scan order) → `pci_is_vga` (class>>8 == 0x0300 or
the legacy 0x0001; include/linux/pci.h:794) →
`vga_arbiter_add_pci_device` (vgaarb.c:726-825): decodes = all four
resource bits; `PCI_COMMAND` LIVE read → owns = LEGACY_IO if
cmd&IO, LEGACY_MEM if cmd&MEM; the ancestor-bridge BRIDGE_CONTROL
forwarding walk is vacuous here (root bus only, `bus->self == NULL`);
`vga_is_boot_device` (vgaarb.c:600-662) selects the device through
the LEGACY leg (`owns == VGA_RSRC_LEGACY_MASK`, first device, empty
"(overriding previous)" suffix) — dev_info "setting as boot VGA
device" + `vga_set_default_device`; `vga_arbiter_check_bridge_sharing`
on the empty `vga_list` → "bridge control possible" (vgaarb.c:681-
684); `list_add_tail` + "VGA device added: decodes=%s,owns=%s,
locks=%s" with `vga_iostate_to_str` (vgaarb.c:63-77: legacy-bits mask
→ 3 "io+mem" 1 "io" 2 "mem" else "none"). pr_info "loaded" closes.

The payload (`mb40f_vgaarb_window`) RE-WALKS bus 0 through the
conf1 sequence (MB.37-F presence set + next_fn rules; the VGA-class
test is `cfg_l(0x08) >> 16` = class hi<<8|sub) and derives the owns
string from a LIVE `PCI_COMMAND` word read, so the device identity
and both `decodes=`/`owns=` strings are per-VM facts. Debug trail:
the first draft compared `cfg_l(0x08) >> 8` (0x030000) against 0x0300
— no device matched and only "vgaarb: loaded" printed; one smoke boot
localized it (device lines absent) and the shift fix landed
byte-exact on the next smoke.

Classification: PARTIAL MODEL. FUNCTIONAL: the whole device-line set
(live walk + live COMMAND read + baseline decision legs). Pinned out
⇒ sentinel B-40-1: multi-VGA arbitration (override/integrated-gpu
legs), non-legacy boot-device selection, RRS vendor 0x0001. Shadow
obligations: /dev/vga_arbiter misc device, the PCI bus notifier, the
arbitration state machine + lock counts (later windows/clients).

### Verification

check_rcu_window.py: [8] replacement tail re-cut at the vgaarb
anchor; new [9] compares the golden 4-line window against the
replacement tail byte-exactly. Boot matrix ×8 (image sha256
6d79e9ed…, build-record-mb40f.json) → **20/20 DIFF-PASS**, [9] 4/4
byte-identical on all four VMs; [6]-[8] unaffected.

## 22. M-B.41-F addendum — the HPET cluster + the boot clocksource switch (golden L255-L258, plus the L66 gap line)

The five lines `hpet: 3 channels of 0 reserved for per-cpu timers` /
`hpet0: at MMIO 0xfed00000, IRQs 2, 8, 0` / `hpet0: 3 comparators,
64-bit 100.000000 MHz counter` / `clocksource: Switched to clocksource
tsc-early` — byte-identical across all four goldens — plus the
pre-existing coverage gap `ACPI: HPET id: 0x8086a201 base: 0xfed00000`
(golden L66; never emitted by any earlier window, never compared by
any checker section).

### Producers (reference initcall table again)

The vmlinux.unstripped .init.data decode places `hpet_late_init` in
the LEVEL-5 BASE section as the 2nd entry (`hpet_late_init5` @
ffffffff837035a8) and `clocksource_done_booting` at
ffffffff837035bc — every level-5 entry between them (init_amd_nbs,
amd_smn_init, iomem_init_inode, irq_proc_init) prints nothing on this
VM family. This confirms the build's source-macro → table-section
map: `fs_initcall` → level 5 (like subsys_initcall → level-4 base and
subsys_initcall_sync → the 4s SYNC run; §21's "level-5 SYNC"
description of vga_arb_device_init is corrected to the **4s**
section — the emitted ORDER was and remains correct; the code
comment is fixed in this unit).

`hpet_late_init` (arch/x86/kernel/hpet.c:1119, CONFIG_HPET=y +
CONFIG_HPET_EMULATE_RTC=y): hpet_select_device_channel (ch0 → DEVICE;
ch1 LEGACY from hpet_enable) → hpet_select_clockevents (silent unless
!hpet_msi_disable && !boot_cpu_has(ARAT); candidates = UNUSED channels
ch2.. with TN_FSB_CAP in their boot cfg; none → `pr_info "%d channels
of %d" (nr_channels, 0)`) → hpet_reserve_platform_timers →
`hpet_alloc` (drivers/char/hpet.c:806) printing the two `hpet0:`
lines — hd_irq = {HPET_LEGACY_8254 2, HPET_LEGACY_RTC 8, ch>=2 =
hc->irq = Tn_INT_ROUTE_CNF bits} — then nr_clockevents == 0 returns
before the cpuhp states. The char device's OWN `hpet_init` (L6 table
slot) merely registers /dev/hpet + the PNP0103 platform driver: the
hpet0: lines exist only because of this path. `clocksource_done_
booting` runs the first real clocksource_select(): best of the four
already-registered clocksources by rating (jiffies 1,
refined-jiffies 1+1, hpet 250, **tsc-early 299**) → the single switch
line; "tsc" (300) only registers at init_tsc_clocksource6 and acpi_pm
AFTER done_booting in the level-5 table (golden L263) — hence never a
second switch.

### LIVE facts

acpi_root()+acpi_find_table("HPET") (GAS space_id check mirrors
acpi_parse_hpet boot.c:902; base = rd64(table+44)); general
capabilities rd64(base) → comparators ((cap>>8)&0x1f)+1, period_fs
(cap>>32, MHz via the hpet_alloc rounding (10^15+period/2)/period
then /1e6 %u.%06u), 64-bitness (cap & 0x2000); per-channel
HPET_Tn_CFG(i) reads (route bits + FSB_CAP candidate test); the
HPET_CFG global-enable leg executes LIVE (rd64 + conditional wr64
counter-reset/enable at +0x10/+0xf0 — new wr64 helper); ARAT via
LIVE CPUID 0x80000007.EDX[9]; the L66 line re-uses the same table
walk (id = rd32(table+36)).

### Bug found by this unit: decompressor boot-stack overflow

The first smoke stalled silently at the HPET MMIO read; `-d int`
showed #PF at 0xfed00000 (CR2), triple-fault through the null IDT.
The live CR3 is the **decompress-boot stub's** page tables (0x118000;
the stub builds them and jumps to the payload — the payload never
reloads its own copy). A full dump of the 4th PD page showed entries
0-334 intact and entries ~335-511 smashed with stack-frame values:
the stub's `stub_boot_stack` (4 KiB, M-B.6b) sits directly above the
6 .pgtable pages and the decompressor's deep frames overflowed it by
~4 KiB, destroying the identity mappings of [3.65, 4) GiB — where the
HPET (0xfed00000) lives. No earlier unit ever touched that range, so
the corruption was latent since the first compressed build. Fix:
stub_boot_stack 4 KiB → **16 KiB = BOOT_STACK_SIZE (asm/boot.h:36)**,
the baseline value our stub had deviated from. Verified by the byte-
exact second smoke (first-smoke-class after the fix).

### Classification & sentinels

PARTIAL MODEL. FUNCTIONAL: the whole window derives from LIVE
ACPI/MMIO/CPUID reads (device facts, not constants). PINNED OUT by
sentinel B-41-1: clocksource=/tsc=/hpet= cmdline tokens, ARAT set,
non-MEM GAS, absent HPET table, out-of-range period (whole-window
absent leg), <2 or >8 comparators, any FSB-capable candidate
("of N≠0"). The L66 line closes the acpi_parse_hpet coverage gap;
neighboring lines L65 "ACPI: Using ACPI (MADT)…" and the L67+ "CPU
topo:" run remain OPEN GAPS for the smp-boot/MADT window owners
(recorded, unclaimed).

### Verification

check_rcu_window.py: [9] replacement tail re-cut at the "hpet: "
anchor; NEW [10] (4-line cluster) and [11] (L66 one-liner). Boot
matrix ×8 (image sha256 80ef80e0…, build-record-mb41f.json) →
**20/20 DIFF-PASS**; [10] and [11] byte-identical on all four VMs;
[1]-[9] unaffected. Kernel clippy 8-warning baseline; workspace 75
suites green.

## 23. M-B.42-F addendum — the pnp resource window (golden L259-L264)

### What the window is

The 6-line cluster right after the HPET cluster, byte-identical
across all four goldens:

```
acpi PNP0C01:00: Reserved [mem 0xb0000000-0xbfffffff]
pnp: PnP ACPI init
ACPI: IRQ 4 override to edge(!), high(!)
pnp: PnP ACPI: found 4 devices
clocksource: acpi_pm: mask: 0xffffff max_cycles: 0xffffff, max_idle_ns: 2085701024 ns
NET: Registered PF_INET protocol family
```

Four `fs_initcall` legs run back-to-back in this build's level-5
BASE initcall section (mb39f frozen initcall table):
`acpi_reserve_motherboard_resources` (drivers/acpi/scan.c:2782) →
`pnpacpi_init` (drivers/pnp/pnpacpi/core.c) →
`init_acpi_pm_clocksource` (drivers/clocksource/acpi_pm.c) →
`inet_init` (net/ipv4/af_inet.c — the PF_INET line only, see
Classification). Implemented as `mb42f_pnp_resource_window(zp)`
(rust/arch/x86/kernel/kernel-x86-64/src/main.rs), called right after
`mb41f_hpet_cluster_window`.

### Claim leg (L259) — acpi_scan_claim_resources over the live _CRS + a live iomem-busy model

`acpi_default_enumeration` (scan.c:2310) parks devices whose _HID is
PNP0C01/PNP0C02 on the system-device list;
`acpi_scan_claim_resources` (scan.c:2703-2776) walks each _CRS,
skips disabled/invalid entries, on x86 skips IO below 0x100 (with a
"Skipped" line), and for MEM resources calls
`request_mem_region`; on success it clears IORESOURCE_BUSY and
prints `"Reserved %pR"` — the device prefix supplies "acpi
PNP0C01:00".

LIVE facts: \_SB.PCI0.DRAC (_HID PNP0C01) _CRS = single
DWordMemory [0xb0000000-0xbfffffff]. The iomem tree at fs_initcall
time is modeled from the same live namespace/MMIO: busy set = the
PCI0._CRS MEM windows {0xa0000-0xbffff, 0x80000000-0xafffffff,
0xc0000000-0xfebfffff, 0x100000000-0x8ffffffff} ∪ IOAPIC
[0xfec00000,+0x3ff] (acpi_boot_init → mp_register_ioapic inserts it)
∪ HPET [0xfed00000,+0x3ff] (mb41f path). e820 "device reserved"
regions are inserted WITHOUT IORESOURCE_BUSY (arch/x86/kernel/e820.c
:1137-1146) and MMCONFIG enters late_initcall — neither conflicts at
fs_initcall. DRAC's window sits exactly in the gap between the
0x80000000- and 0xc0000000-based PCI0 windows → request succeeds →
exactly the one golden line; anything else conflicting would print
"Could not reserve" (absent from the golden → sentinel-checked).

### pnp leg (L260-L262, L263) — the 251-id acpi_pnp table + the MADT override check

`pnpacpi_init` prints "pnp: PnP ACPI init", registers the protocol,
then every namespace device is matched against the pinned 251-entry
`acpi_pnp_device_id` table (drivers/acpi/acpi_pnp.c, embedded as
`MB42F_PNP_ACPI_IDS`); EISA ids decode via
`acpi_ex_eisa_id_to_string` (byte swap, 3× 5-bit 0x40+ letters,
4 upper hex digits — `mb42f_eisa_id_str`) and match with the
`matching_id` semantics (exact first-3 bytes, 'X' wildcard
compared with toupper + isxdigit on the device char). On this VM
KBD/MOU/LPT1/COM1 match (EISA ints 0x000303d041/0x00130fd041/
0x000004d041/0x000105d041) → found-count 4 → the L263 line.

The single L262 line is `acpi_dev_get_irqresource`
(drivers/acpi/resource.c:763-798) firing for COM1's _CRS
IRQ-descriptor (raw `23 10 00 18`: IRQ4, **level/low**) against the
MADT-derived expectation: `acpi_get_override_irq(4)` answers from
the mp_irqs table, which this unit SYNTHESIZES from the LIVE MADT in
baseline order — `mp_parse_madt`-style OVR records in file order
(live: src0→gsi0 flags 0x0, src5/9/10/11→same gsi flags 0xd),
`acpi_sci_ioapic_setup` for the FADT SCI (u16 at FADT+0x2E = 9, via
the new `fadt::SCI_INTERRUPT`; 0→3 "conforming SCI is level/low"
bump), then `mp_config_acpi_legacy_irqs` identity fill. No override
covers irq4 → edge/high wins over the _CRS level/low → the golden
pr_warn `ACPI: IRQ 4 override to edge(!), high(!)` with the
t?"level":"edge" / str_low_high(p) / "(!)"-marker print rule;
`acpi_dev_irq_override`'s Zen escape (X86_FEATURE_ZEN) is FALSE on
qemu64 (AuthenticAMD family 0xf — `mb42f_zen`). IOAPIC pin
existence is read LIVE (select reg wr32 1, rd32
reg-entry-destination: ((>>16)&0xff)+1) at gsi_base 0, id 0
@0xfec00000.

### clocksource leg (L264) — live PM-timer reads + the crate registration math

`init_acpi_pm_clocksource` gates: FADT pmtmr port (LIVE 0x608; 0 or
>0xffff → whole window leg absent), three monotonicity reads of the
LIVE port (`inl(0x608) & 0xffffff`) with the two abort paths
("inconsistent results"/"failed consistency check") both sentinel-
routed (either golden line would be ABSENT). Registration goes
through the `clocksource` crate:
`register_acpi_pm_clocksource(3579545)` replays
`clocksource_register_hz → __clocksource_update_freq_scale`
(mult 2343484437, shift 23) + `calc_max_idle_ns` (2085701024) +
max_cycles 0xffffff → the exact golden line. Golden-pin test in
rust/kernel/time/clocksource/tests/clocksource_tests.rs.

### NET line (L265) — announcement model

"NET: Registered PF_INET protocol family" is the `inet_init`
fs_initcall announcement ONLY (net/ipv4/af_inet.c:1993). No socket
layer, protocol struct or inet6 follow-on is implemented — the line
is an ANNOUNCEMENT MODEL inside this window; the full AF_INET
subsystem remains an OPEN obligation (next golden lines L265+ "IP
ident hash table entries" belong to the same owner).

### Classification & sentinels

PARTIAL MODEL. FUNCTIONAL: the claim line (live _CRS + live-busy
iomem model), the pnp match/found-count (251-id table vs live
_HID/_CID), the override line (mp table synthesized from the live
MADT + live IOAPIC pins + live _CRS flags), the acpi_pm line (live
port reads + crate-implemented registration math). ANNOUNCEMENT:
the NET PF_INET line. Sentinel **B-42-1** pins out: cmdline tokens
clocksource=/pnpacpi=/pmtmr=/acpi_pm_good/acpi_sci=/noapic/
acpi_noirq/acpi_use_timer_override/acpi=; MADT OVR src≥16 or flag
reserved-code 2; gsi outside IOAPIC coverage or gsi_base≠0; >4
IOAPICs; sci≥16; any Method or undecodable _HID/_CID/_STA/_CRS on
the touched devices; Pkg-typed _CID; ExtSysSpace(0x89) or unknown
descriptors in a touched _CRS; IO resources ≥0x100 or IRQ legs on a
claim device; reduced-hardware FADT; pmtmr 0/>0xffff; PM-timer read
inconsistency.

### Verification

First flag-boot window BYTE-EXACT vs golden L259-L264. Final image
(clippy-baseline cleanup rebuild, semantically neutral rewrites:
ispnpidacpi byte-literals, acpi_dev_irq_override gate as the C
truth-table expression, isa_irq_to_gsi via from_fn) sha
`2faa6e8c…`, diff clean). Boot matrix ×8 → **20/20 DIFF-PASS**
(`docs/evidence/mb42f-pnp-20261218/`). check_rcu_window.py NEW [12]
(claim-line anchor → PF_INET anchor, 6 lines): byte-identical on
all four VMs, [1]-[11] unaffected. Gates: workspace green (74
suites, 544 pass, 0 FAILED, +1 new clocksource golden-pin test),
kernel clippy 8-warning baseline.

## 24. M-B.43-F addendum — the net-hashes window (golden L265-L272)

### What the window is

The 8-line cluster after the PF_INET line. THE FIRST
MEMORY-SIZE-VARIABLE window: the goldens DIFFER across the four
memory configurations (e.g. IP idents 4096/8192/32768/65536), so
every replacement boot is compared against its OWN golden (the
checker [13] pairing, and the matrix's per-config checkers):

```
IP idents hash table entries: 32768 (order: 6, 262144 bytes, linear)
tcp_listen_portaddr_hash hash table entries: 1024 (order: 2, 16384 bytes, linear)
Table-perturb hash table entries: 65536 (order: 6, 262144 bytes, linear)
TCP established hash table entries: 16384 (order: 5, 131072 bytes, linear)
TCP bind hash table entries: 16384 (order: 7, 524288 bytes, linear)
TCP: Hash tables configured (established 16384 bind 16384)
UDP hash table entries: 1024 (order: 4, 65536 bytes, linear)
NET: Registered PF_UNIX/PF_LOCAL protocol family
```

Implemented as `mb43f_net_hashes_window(nr_kernel_pages,
nr_all_pages, zp)`, called right after `mb42f_pnp_resource_window`.

> **SUPERSEDED 2026-12-20 (F.12a)**: this section describes the
> M-B-era compute-only window as landed then (historical evidence —
> the log lines it produced were byte-exact). The producers are now
> the net-core crate's FUNCTIONAL `inet_init`/`af_unix_init` with
> real table allocations; `mb43f_*` and the mb42f PF_INET
> announcement are RETIRED. See `docs/design/f12a-inet-init-window.md`
> + `docs/evidence/f12a-inet-init/` + the inventory-08 F.12a entry.

### Baseline chain

The tail of `inet_init` (net/ipv4/af_inet.c — PF_INET printed at the
head, done by M-B.42-F): `ip_init()` (ip_output.c:1704) →
`ip_rt_init` (route.c:3776-3786 "IP idents"); `tcp_init()`
(tcp.c:5340-5415) → `inet_hashinfo2_init` (inet_hashtables.c:1290-
1319 — "tcp_listen_portaddr_hash" + "Table-perturb"), then "TCP
established" (:5362) / "TCP bind" (:5377) / "Hash tables configured"
(:5414); `udp_init()` → `udp_table_init` (udp.c:3705-3720 "UDP").
Then the af_unix fs_initcall slot (af_unix.c:3983; sock_register
:3970 feeds socket.c:3352 `pr_info("NET: Registered %s protocol
family\n", pf_family_names[ops->family])` — PF_UNIX =
"PF_UNIX/PF_LOCAL", socket.c:178).

Every hash line is the ONE printer `alloc_large_system_hash`
(mm_init.c:2307-2407 in this reorganized tree; the print at
:2396-2398 `"%s hash table entries: %ld (order: %d, %lu bytes,
%s)"`). Model `mb43f_hash_sizing`/`mb43f_hash_common`:
- auto-sizing (:2325-2331, numentries == 0): nr_kernel_pages
  round-up to the nearest megabyte (256 pages);
- adapt-scale (:2333-2341) gated on high_limit == 0 — every call
  site here passes a non-zero high_limit (loop kept faithful, dead);
- :2344-2347 one bucket per 2^scale bytes (scale 16/21/17/21);
- :2349-2350 the one-PAGE floor `numentries = PAGE_SIZE/bucketsize`
  when `numentries*bucketsize < PAGE_SIZE` — THE leg that makes the
  m256 listen line 256 not 128 (128×16 < 4096 → 4096/16);
- :2352 roundup_pow_of_two; :2355-2360 max = high_limit (the
  1/16-of-nr_all_pages derivation dead — kept), min 0x80000000;
  :2361-2364 low/high clamps (m256 UDP: 128 → low 256);
- :2366 ilog2, :2371 size = bucketsize << log2qty.
Caller-numentries legs (auto-sizing SKIPPED): "TCP bind" takes
numentries = ehash_mask + 1 (tcp.c:5379); "Table-perturb" is fixed
INET_TABLE_PERTURB_SIZE = 1 << CONFIG_INET_TABLE_PERTURB_ORDER =
1<<16 with low = high (inet_hashtables.c:1046/1313-1319).
Bucket sizes (pinned struct arithmetic, qspinlock 4B): IP idents
sizeof(atomic_t)+sizeof(u32) = 8; inet_listen_hashbucket 16;
table_perturb u32 = 4; inet_ehash_bucket hlist_nulls_head = 8;
2 × inet_bind_hashbucket 16 = 32; UDP slot_size = udp_hslot 16 +
udp_hslot_main 32 (__aligned(2·long), hash4_cnt) +
udp_hash4_slot_size 16 = 64 (CONFIG_BASE_SMALL unset).
The allocation branch: non-early (fs_initcall — page allocator),
get_order ≤ MAX_PAGE_ORDER(10) and hashdist FALSE (single-NUMA-node
fixup_hashdist, mm_init.c:671-675) → alloc_pages_exact → the
"linear" string on all six lines.

The sizing input is the mm_init.c:260-261 `__initdata` statics
(nr_kernel_pages ≡ nr_all_pages on x86_64) — the SAME calc_nr_kernel_pages
snapshot (mm_init.c:1253-1275) the mb14 window computes and the mb26
Mount-cache lines already pin ×4.

### Derived-value cross-check (predicted = golden, all four VMs)

nr_kernel round-up then >>scale: m2048 IP idents 32128→32768
(order 6, 262144); listen 1004→1024 (floor NOT taken; 1024×16 ≥
4096); est 16064→16384; bind fixed 16384 (32 → order 7 524288);
UDP 1004→1024 (64 → order 4 65536). m256: listen 128→FLOOR 256 ✓;
UDP 128→clamp-low 256 ✓; est/bind 2048 ✓. m512/m4096 all ✓ — see
docs/evidence/mb43f-net-hashes-20261218/window-diff.txt.

### Classification & sentinels

PARTIAL MODEL. The six allocation lines + the configured line are a
FUNCTIONAL sizing model (entries/order/bytes derived, not copied);
NO socket-layer table is actually built — the inet/udp tables,
ehash locks and the whole AF_INET/AF_UNIX subsystem remain OPEN
obligations. The PF_UNIX line is an ANNOUNCEMENT MODEL. Sentinel
**B-43-1** pins out: cmdline tokens thash_entries= / uhash_entries=
/ hashdist=; any table reaching the vmalloc branch (get_order > 10);
non-power-of-two bucketsize shapes. Multi-node (hashdist true) is
out of the pinned single-socket VM model like all earlier windows.

### Verification

First flag-boot window BYTE-EXACT vs golden L265-L272. Final image
sha `00ab50da…` (doc-comment rebuild after the clippy-baseline
cleanup — 8-warning baseline preserved, zero new lints). Boot matrix
×8 → **20/20 DIFF-PASS**; check_rcu_window.py NEW [13] (IP-idents
anchor → PF_UNIX anchor, 8 lines): byte-identical on all four VMs
(each against its OWN golden), [1]-[12] unaffected; workspace green
(74 suites); gates in docs/evidence/mb43f-net-hashes-20261218/.

## 25. M-B.44-F addendum — the sunrpc/PCI-resources run (golden L273-L284)

### What the window is

The 12-line run after the PF_UNIX line, closing the level-5 BASE
section plus its first 5s SYNC entry (the vgaarb 4s precedent).
Line 7 of the dump (resource 7) is memory-size-variable (m256 shows
[mem 0x10000000-0xafffffff] — QEMU carves the PCI MMIO gap right
above the RAM size), so the comparison is again per-config golden:

```
RPC: Registered named UNIX socket transport module.   init_socket_xprt (xprtsock.c:3729)
RPC: Registered udp transport module.                 (:3730)
RPC: Registered tcp transport module.                 (:3731)
RPC: Registered tcp-with-tls transport module.        (:3732)
RPC: Registered tcp NFSv4.1 backchannel transport module. (:3733)
pci_bus 0000:00: resource 4 [io  0x0000-0x0cf7 window]     pci_bus_dump_res (setup-bus.c:1737)
pci_bus 0000:00: resource 5 [io  0x0d00-0xffff window]     (same live-coalesced _CRS list
pci_bus 0000:00: resource 6 [mem 0x000a0000-0x000bffff window]   as the mb37f "root bus
pci_bus 0000:00: resource 7 [mem 0x80000000-0xafffffff window]    resource" lines)
pci_bus 0000:00: resource 8 [mem 0xc0000000-0xfebfffff window]
pci_bus 0000:00: resource 9 [mem 0x100000000-0x8ffffffff window]
PCI: CLS 0 bytes, default 64                          pci_apply_final_quirks (quirks.c:289)
```

### Baseline chain

Leg 1: `init_sunrpc` (sunrpc_syms.c:92, fs_initcall :164) →
`init_socket_xprt` (xprtsock.c:3724-3736) → five
`xprt_register_transport` prints (xprt.c:116, "RPC: Registered %s
transport module.") with the pinned .name strings (:3677-3713).
Leg 2: `pcibios_assign_resources` (arch/x86/pci/i386.c:358-376,
fs_initcall) → `pci_assign_unassigned_resources` →
`pci_bus_dump_resources`/`pci_bus_dump_res` (setup-bus.c:2245,
:1727-1739): `pci_bus_for_each_resource(bus, res, i)`
(include/linux/pci.h:1620-1630) walks the 4 fixed
`PCI_BRIDGE_RESOURCE_NUM` slots then the ADDITIONAL list
(pci_bus_resource_n, drivers/pci/bus.c:78-91) — on the use-CRS
path `pci_bus_add_resource` (bus.c:64-76) only list_add_tails, so
slots 0-3 are NULL (the dump's `!res || !res->end || !res->flags`
filter skips them) and the list prints at indices 4.. in
bridge->windows order = the _CRS-order list minus the bus
descriptor minus `resource_is_pcicfg_ioport` (arch/x86/pci/acpi.c:
:495-513) minus coalesced — the IDENTICAL list the mb37f window
printed (re-derived LIVE in mb44f from the same host-bridge _CRS).
Leg 3: `pci_apply_final_quirks` (quirks.c:257-296, fs_initcall_sync
:296 — the 5s SYNC run): the `pci_cache_line_size` cmdline leg
(:263-265) never taken (pci= gated); for_each_pci_dev CLS-byte
(0x0C) fold (:266-285) — the "CLS mismatch" print has no golden
counterpart (sentinel); final `pr_info("PCI: CLS %u bytes, default
%u")` with the folded cls (0 on this VM family — every device
reports CLS 0) and pci_dfl_cache_line_size 16<<2 = 64.

### Classification & sentinels

PARTIAL MODEL. FUNCTIONAL: the six window dumps (live _CRS walk +
conf1 drop + coalesce replay, indices structurally derived) and the
CLS line (fresh conf1 walk over the complete bus-0 device set — the
mb40f walk shape extended to the type-1 headers' secondary ranges,
whose populations beyond empty are sentinel-routed — with the
quirks fold replayed). ANNOUNCEMENT MODEL: the five RPC transport
lines (no sunrpc/RPC/XPTRE implementation — the whole sunrpc
subsystem is an OPEN obligation). Sentinel **B-44-1**: cmdline
tokens pci= / nocrs; any CLS mismatch; populated secondary buses;
nested (bridge-behind-bridge) hierarchies; QNC/vendor _CRS
descriptor kinds; window lists beyond 16.

### Verification

First flag-boot window BYTE-EXACT vs golden L273-L284. Final image
sha `8bac561c…` (built once; smoke and matrix on the same image).
Boot matrix ×8 → **20/20 DIFF-PASS**;
check_rcu_window.py NEW [14] (RPC anchor → PCI: CLS anchor, 12
lines): byte-identical on all four VMs (each vs its own golden —
the m256 resource-7 leg exercised live), [1]-[13] unaffected.
Gates: kernel clippy 8-warning baseline (zero new lints); workspace
74 suites green (no crate changes this unit).

## 26. M-B.45-F addendum — the initramfs/keyring/workingset run (golden L285-L288)

### What the window is

The 4-line run closing the level-5/5s section: the rootfs-level
initcall entry plus the first two level-6 BASE producers (slots
pinned from the reference initcall table:
`__initcall__kmod_initramfs__699_808_populate_rootfsrootfs`
@ffffffff837036b8, `__initcall__kmod_system_keyring__271_263_system
_trusted_keyring_init6` @ffffffff83703780, `__initcall__kmod_work
ingset__785_841_workingset_init6` @ffffffff83703794). Line 4 is
memory-size-variable (max_order 16/17/19/20 across the four
configs), so every boot is compared against its OWN golden:

```
Unpacking initramfs...                            unpack_initramfs (init/initramfs.c:734)
Freeing initrd memory: 4K                         free_initrd_mem -> free_reserved_area("initrd") (arch/x86/mm/init.c:984, mm/memblock.c:959)
Initialise system trusted keyrings                system_trusted_keyring_init (certs/system_keyring.c:228)
workingset: timestamp_bits=56 (anon: 51) max_order=19 bucket_order=0 (anon: 0)   workingset_init (mm/workingset.c:820)
```

### Baseline chain

populate_rootfs (init/initramfs.c:802-808, rootfs_initcall — the
rootfs table sits between the level-5/5s section and the level-6
BASE loop, matching the golden adjacency) async-schedules
do_populate_rootfs (:750-781): unpack_initramfs (:722-747) prints
"Unpacking initramfs..." (:734 — the CONFIG_BLK_DEV_RAM-off,
CONFIG_INITRAMFS_FORCE-off leg) then unpacks the initrd;
do_populate_rootfs frees the initrd via free_initrd_mem — the x86
STRONG override (arch/x86/mm/init.c:984-996)
`free_init_pages("initrd", start, PAGE_ALIGN(end))` — page-aligning
BOTH boundaries — then free_reserved_area(.., "initrd") →
__free_reserved_area whole-page count → pr_info("Freeing %s memory:
%ldK") under `if (pages && s)` (mm/memblock.c:905-932, :959). The
ramdisk geometry comes from get_ramdisk_image/get_ramdisk_size
(setup.c:296-317; the live zeropage reads 0x7ffcf000/0x6a1-style
unaligned-end extents — the PAGE_ALIGN'd end is exactly what makes
the reference print 4K for the 1697-byte fixture; the mb5c
"RAMDISK:" line prints the same img..PAGE_ALIGN(img+size) pair and
is byte-identical to golden in all four VMs). CONFIG_BOOT_CONFIG is
off so initrd_mem_end stays 0 (init/main.c:335) — no bootconfig
restore. system_trusted_keyring_init (certs/system_keyring.c:228
pr_notice, level 6). workingset_init (mm/workingset.c:792-841,
module_init → level 6): timestamp_bits = BITS_PER_LONG −
EVICTION_SHIFT with EVICTION_SHIFT = (BITS_PER_LONG −
BITS_PER_XA_VALUE)(1) + WORKINGSET_SHIFT(1) + NODES_SHIFT(6,
CONFIG_NODES_SHIFT=6) + MEM_CGROUP_ID_SHIFT(0, CONFIG_MEMCG off) =
8 → 56; EVICTION_SHIFT_ANON = EVICTION_SHIFT + SWAP_COUNT_SHIFT
(SWP_TB_FLAGS_BITS = min(5, 64 − SWP_TB_PFN_BITS) = 5,
mm/swap_table.h:71) = 13 → 51; max_order = fls_long(totalram_pages()
− 1); bucket_order[] stay 0 (max_order never exceeds 56/51).
totalram_pages is frozen at memblock_free_all (mm/memblock.c:
2494-2504 free_low_memory_core_early + totalram_pages_add); the
only boot-time grower before workingset_init is the initrd free
itself (free_reserved_pages → adjust_managed_page_count →
totalram_pages_add, mm/page_alloc.c:6524-6529) — the model adds
exactly those pages.

### Classification & sentinels

PARTIAL MODEL. FUNCTIONAL: the free-size leg (live zeropage
ramdisk extent + the x86 PAGE_ALIGN/free_reserved_area page
arithmetic) and the workingset sizing leg (fls_long over the
memblock memory-minus-reserved free-range snapshot plus the freed
initrd pages, with the pinned build constants — the 16/17/19/20
legs prove the memory-size-variable derivation). ANNOUNCEMENT
MODEL: "Unpacking initramfs..." (no cpio unpack / rootfs
population — the initramfs subsystem is a binding OPEN obligation),
"Initialise system trusted keyrings" (no keyring subsystem — OPEN)
and the workingset line's machinery (no shadow-entry refault list —
OPEN). Snapshot caveat: totalram is summed from the CURRENT modeled
reserved list (the real figure is the memblock_free_all-time state;
the drift — initcall-time memblock allocations plus the recorded
reservation-model undercount — stays far inside every fls bucket at
this VM family's geometries; e.g. the 2048 VM base 522603 vs the
bucket bound 524288 with the golden reserved figure 19931 pages
giving real totalram 504226 — the fls bucket 19 is identical).
Sentinel **B-45-1**: the retain_initrd / keepinitrd (skip the free,
sysfs leg instead), initramfs_async= (non-default scheduling) and
noinitrd (do_mounts_initrd.c:23) cmdline tokens; a missing/zero
ramdisk; a ramdisk extent spanning zero whole pages (the
zero-length free_init_pages leg prints nothing — the run shape
breaks); a zero totalram.

### Verification

First flag-boot window BYTE-EXACT vs golden L285-L288 (final image
sha `ef416fa3…`, built once; smoke and matrix on the same image).
Boot matrix ×8 → **20/20 DIFF-PASS**; check_rcu_window.py NEW [15]
("Unpacking initramfs..." anchor → "workingset: timestamp_bits="
anchor, 4 lines): byte-identical on all four VMs (each vs its own
golden — the 16/17/19/20 max_order legs exercised live), [1]-[14]
unaffected. Gates: kernel clippy 8-warning baseline (zero new
lints); workspace 74 suites green (no crate changes this unit).

## 27. M-B.46-F addendum — the level-6 device-initcall run (golden L289-L305)

### Scope

Seventeen golden lines, the level-6 BASE device-initcall cluster
running between workingset_init (System.map slot
ffffffff83703794) and the level-7 start (ffffffff83703b50; the
silent 6s-sync slot at ffffffff83703b4c closes the run). Unlike the
[M-B.43-F]/[M-B.44-F]/[M-B.45-F] memory-size-variable windows this
17-line window is BYTE-IDENTICAL across all four goldens (verified
with a timestamp-stripped md5 across
reference-{defconfig,m256,m512,m4096}-boot.log), so the matrix
compares each boot against any golden — the checker still compares
each boot against its OWN golden, consistent with §26.

### Producers (System.map-decoded table order, golden order)

1. L289-L291 — nfs_idmap_init (fs/nfs/nfs4idmap.c:203-204 pr_info
   "Registering the id_resolver key type", pr_fmt "NFS: ") + the two
   register_key_type prints (security/keys/key.c:1262 "Key type %s
   registered"): id_resolver then id_legacy (nfs_idmap_key_type /
   idmap_id_legacy_key_type, nfs4idmap.c). Called through
   init_nfs_v4 (slot init_nfs_v46).
2. L292 — nfs4filelayout_init (fs/nfs/filelayout/filelayout.c:1141,
   open-coded KERN_INFO, no pr_fmt).
3. L293 — nfs4flexfilelayout_init
   (fs/nfs/flexfilelayout/flexfilelayout.c:3220). The
   nfs4blocklayout_init slot sits BETWEEN them (level-6 BASE order)
   but prints NOTHING: its only init print is a dprintk
   (fs/nfs/blocklayout/blocklayout.c:1012, DEBUG off in the pinned
   .config) — golden fact, modeled silent.
4. L294 — init_v9fs (fs/9p/v9fs.c:730, pr_fmt "9p: ").
5. L295 — asymmetric_key_init -> register_key_type (key.c:1262) "Key
   type asymmetric registered".
6. L296 — x509_key_init -> register_asymmetric_key_parser
   (crypto/asymmetric_keys/asymmetric_type.c:645 "Asymmetric key
   parser '%s' registered", parser name "x509").
7. L297 — bsg_init (block/bsg.c:298-299 printk, BSG_DESCRIPTION
   "Block layer SCSI generic (bsg) driver" :21, BSG_VERSION "0.4"
   :22, "(major %d)" = the alloc_chrdev_region-allocated char major.
8. L298-L299 — the elevator registrations, elevator_register
   (block/elevator.c:531 "io scheduler %s registered") for
   mq-deadline (deadline_init6) then kyber (kyber_init6).
9. L300-L301 — the fixed power-button PAIR (PARTIAL model, below).
10. L302-L303 — the serial8250 PAIR (PARTIAL model, below).
11. L304 — nvram_module_init (drivers/char/nvram.c:518,
    NVRAM_VERSION "1.3"). NB: this is the /dev/nvram character
    driver, NOT nvdimm — the "Non-volatile memory driver" string is
    nvram.c's own.
12. L305 — the drm_connector acpi bus type: drm_core_init6 ->
    drm_sysfs_acpi_register (drivers/gpu/drm/drm_sysfs.c:87) ->
    register_acpi_bus_type (drivers/acpi/glue.c:40 "bus type %s
    registered", pr_fmt "ACPI: ").

### The bsg major 251 (PINNED constant)

The major comes from alloc_chrdev_region (fs/char_dev.c
register_chrdev_region -> chrdev_major_insert into a 256-bucket
hash); MAJOR_NAME-less devices get the first free major scanning
DOWNWARD from 255 (BLKEXT_MAJOR_BASE_TEST/BLKEXT_MAJOR_COUNT
reserve 237-238 only under CONFIG_BLK_DEV_TEST_LEGACY, off here).
The value 251 therefore records WHICH earlier L<=6 consumers took
254/253/252 in the reference link order — the only register_blkdev
users among the modeled subsystems (md/dm/loop/virtio_blk/sd/sr —
grep over the pinned build's drivers) do not include those
consumers, and the full set cannot be derived from the modeled
state. PINNED from the golden with this provenance; any config
change to the earlier consumer set invalidates it (sentinel
B-46-1 covers nothing here — a config change is a DIFFERENT
baseline; the constant must be re-derived).

### The power-button pair (PARTIAL MODEL — synthesis is functional,
### the input/button subsystems are open)

acpi_scan_init (drivers/acpi/scan.c:2955) calls acpi_bus_scan_fixed
(:2869-2877): iff the FADT flags word (offset 116, u32) has
ACPI_FADT_POWER_BUTTON (1<<4, actbl.h:280) CLEAR — AML does NOT
handle it — the kernel SYNTHESIZES an ACPI_BUS_TYPE_POWER_BUTTON
device (acpi_bus_add_fixed_device_object -> acpi_add_single_object
with handle NULL). Live FADT flags = 0x801 (bits 4 and 5 both
clear): synthesis runs. The QEMU/BOCHS DSDT (0x7ffe0040, len
0x21fc, byte-identical to the golden's table dump) contains NO
button device string at all (LNXPWRBN/PNP0C0C/PWRB absent) — the
device is purely kernel-side. Its bus_id is the literal "PWRF"
(scan.c:1252-1253) and acpi_set_pnp_ids forces hid
ACPI_BUTTON_HID_POWERF "LNXPWRBN" (scan.c:1532-1533) ->
acpi_default_enumeration creates platform device "LNXPWRBN:00" ->
acpi_button_driver (button.c, probe :690-748: input device "Power
Button", KEY_POWER+KEY_WAKEUP):
* L300 = the input core registration print
  (drivers/input/input.c:2440 pr_info "%s as %s", pr_fmt "input: ",
  path = kobject_get_path = /devices/platform/LNXPWRBN:00/input/
  input0 — input0 is the FIRST input device: no earlier input
  producer exists in the pinned table order).
* L301 = button_add: pr_info "%s [%s]" acpi_device_name "Power
  Button" + acpi_device_bid "PWRF" (button.c:766, pr_fmt
  "ACPI: button: ").
The SLEEP button (1<<5 also clear -> synthesized, bus_id "SLPF",
hid "LNXSLPBN") registers an input device too but its golden lines
are ABSENT — on this platform family the sleep-button "input:" line
never appears in the golden (input1 would show); modeled: the
synthesized sleep button prints NOTHING (golden fact, pinned; the
button driver's sleep leg prints only the %s [%s] line for
ACPI_BUTTON_TYPE_SLEEP — which is absent from the golden: the
reference boots show NO "ACPI: button: Sleep Button" line, so the
SLPF device exists unprobed/printless in our model). The whole
input+button subsystem (evdev, /proc/bus/input, the lid machinery)
remains OPEN.

### The serial8250 pair (PARTIAL MODEL — banner pinned, pnp leg
### functional, port machinery open)

* L302 banner: serial8250_init (8250_platform.c:306) "Serial:
  8250/16550 driver, %d ports, IRQ sharing %s" with
  nr_uarts = CONFIG_SERIAL_8250_RUNTIME_UARTS = 4 (pinned .config;
  cmdline 8250.nr_uarts absent) and share_irqs =
  CONFIG_SERIAL_8250_SHARE_IRQ = y -> "enabled".
* L303 FUNCTIONAL leg: the pnpacpi enumeration (same namespace walk
  and gates as the §23 mb42f leg-2 walk — _HID/_CID matching,
  ispnpidacpi, _STA connected, _CRS) enumerates the PnP devices in
  namespace order: 00:00 KBD_ (PNP0303), 00:01 MOU_ (PNP0F13),
  00:02 LPT1 (PNP0400), 00:03 COM1 (PNP0501, _UID 1) on this VM
  family — the golden's "00:03" name IS the pnp id index (%02x).
  The PNP0501's _CRS is read LIVE: the io range (0x3f8) and the
  legacy gsi (4). The device name prints "%04x:%02x" with the
  vendor collapsed to 00: (pnp.c pnp_dev_name) — modeled as
  "00:%02x" + the pnpacpi idx. The uart TYPE comes from the LIVE
  port probe: serial8250_autoconfig's scratch-register test
  (IER cleared, write 0xA5 to SCR=offset 7, read-back) + the
  IIR>>6 == 3 decision (8250_port.c autoconfig) — SAFETY: the
  console port IER is saved/restored around the probe (the polling
  console never enables interrupts; the scratch register has no
  other consumer at this boot stage). The line itself:
  uart_report_port (drivers/tty/serial/serial_core.c:2557)
  "%s%s%s%s (irq = %u, base_baud = %u) is a %s" (dev_name + ": " +
  port name + uart_get_ioinfos " I/O:0x%lx") -> "00:03: ttyS0
  I/O:0x3f8 (irq = 4, base_baud = 115200) is a 16550A"; base_baud =
  port->uartclk / 16 with uartclk = 1843200 PINNED by
  serial_pnp_probe (drivers/tty/serial/8250/8250_pnp.c:459 — the
  PNP0501 id entry :205 has driver_data 0, so no UNKNOWN_DEV guess
  and no alt-baud leg) -> 115200; the %lx io print uses minimal
  digits (number() no-ZERO leg: "3f8"). Exactly-one-PNP0501 and
  gsi<=15/nio==1/nirq==1 gates guard the single-ttyS1-free shape.

### Model level & sentinels

ANNOUNCEMENT MODEL: the 3 NFS idmap/key lines, the 2 layout lines,
9p, asymmetric+x509, bsg, the 2 io-scheduler lines, nvram,
drm_connector (10 of 17). PARTIAL: the button pair (synthesis
decision + naming FUNCTIONAL over the live FADT; the input/button
machinery open) and the serial pair (banner pinned, pnp walk + _CRS
+ probe FUNCTIONAL; the tty/uart core open). PINNED: the bsg major.
Sentinel B-46-1: cmdline tokens acpi= / noacpi / pnpacpi= /
8250.nr_uarts= / uart8250=; FADT bit 4 SET (AML power button -> the
pair disappears) or reduced-hardware bit 10 (scan_fixed never
runs); missing FACP; walk deviations — no PNP0501, a second
PNP0501 (would add a ttyS1 line), >255 enumerated pnp devices
(%02x width), a non-legacy gsi (>15) or !=1 io/irq descriptors on
the COM device, _CRS/_STA shapes outside the modeled legs; a
COM-base other than 0x3f8; a probe result that is not a 16550A.

### Verification

First flag-boot window BYTE-EXACT vs golden L289-L305 (image
sha `e3c00624…`, built once; smoke, matrix and checker runs all on
that image). Boot matrix ×8 -> **20/20 DIFF-PASS**;
check_rcu_window.py NEW [16] ("NFS: Registering the id_resolver key
type" anchor -> "ACPI: bus type drm_connector registered" anchor,
17 lines): byte-identical on all four VMs, [1]-[15] unaffected.
Gates: kernel clippy 8-warning baseline (zero new lints); workspace
74 suites/544 green (no crate changes this unit).
