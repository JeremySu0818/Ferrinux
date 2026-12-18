# M-B.34 evidence — the post-Memory initcalls window (2026-12-18)

Golden lines **L153-L155, L157-L158, L160-L161** (byte-identical
across all four goldens):

```
devtmpfs: initialized
posixtimers hash table entries: 2048 (order: 3, 32768 bytes, linear)
futex hash table entries: 1024 (65536 bytes on 1 NUMA nodes, total 64 KiB, linear).
NET: Registered PF_NETLINK/PF_ROUTE protocol family
audit: initializing netlink subsys (disabled)
thermal_sys: Registered thermal governor 'step_wise'
cpuidle: using governor menu
```

The payload (`mb34_post_memory_window`) emits immediately after
"Memory:" and is driven by the **shared runtime ACPI topology walk**
(`acpi_topology()`, refactored out of M-B.33 this unit):

* **posixtimers** (kernel/time/posix-timers.c:1555 core_initcall +
  alloc_large_system_hash mm_init.c:2308): explicit numentries =
  roundup_pow_of_two(512 × ncpus) with low==high==size → the adaptive
  RAM-scaling legs unused → 2048 entries; bucketsize 16
  ({spinlock_t; hlist_head}) → order 3, 32768 bytes; `hashdist`
  (HASHDIST_DEFAULT=1 on 64-bit, memblock.h:603) is CLEARED by
  fixup_hashdist() for a single N_MEMORY node (mm_init.c:671) — the
  runtime node count decides "linear" vs "vmalloc".
* **futex** (kernel/futex/core.c:2095 core_initcall):
  roundup_pow_of_two(max(4, 256×ncpus/nnodes)) = 1024; bucketsize 64
  (cacheline-aligned futex_hash_bucket) → 65536 per node, order 4 ≤
  MAX_PAGE_ORDER(10) → "linear"; "total 64 KiB" = size·nnodes/1024.
* **netlink**: netlink_proto_init (af_netlink.c:2965) → sock_register
  `pf_family_names[PF_NETLINK]` = "PF_NETLINK/PF_ROUTE"
  (net/socket.c:193).
* **audit**: audit_init (kernel/audit.c:1737, postcore :1773):
  str_enabled_disabled(**audit_default = AUDIT_OFF** static,
  audit.c:82 — CONFIG_AUDITSYSCALL does not default it on; only the
  `audit=` early_param would) → "(disabled)".
* **thermal**: thermal_register_governors loop (thermal_core.c:185)
  over the frozen defconfig's single-governor table → step_wise.
* **cpuidle**: init_menu (governors/menu.c:539, postcore; Makefile
  link order ladder,**menu**,teo,haltpoll with LADDER/TEO unset →
  first among enabled) → cpuidle_register_governor →
  cpuidle_switch_governor → "using governor menu"
  (governor.c:70); haltpoll (rating 9 < 20, kvm_para_available()-
  gated) never switches.
* **devtmpfs** (drivers/base/devtmpfs.c:532): unconditional print.

Boundary B-34-1 (fail loud): `audit=` / `hashdist=` /
`futex_hashsize=` / `cpuidle*` cmdline tokens + the composed-sizing
verification pass (2048/1024 vs the pinned VM).
Boundary B-34-2 (documented deferral, wall-clock domain): golden
L156 "PM: RTC time: 02:19:19, date: 2026-12-17" (goldens: 02:19:19 /
04:27:26 / 03:09:19 / 03:09:21) and L159 "audit: type=2000
audit(1797473958.495:1): ..." (embeds wall-clock xtime) — not
emitted, not verified, no hardcoding.

Derivations: `docs/design/boot-mid-window-slice.md` §15. Checker:
`check_rcu_window.py` gains **section [4]** — the post-Memory window
[Memory → "ACPI: 1 ACPI AML tables"], golden assembled by 7 anchors,
the replacement side asserted as the ENTIRE post-Memory tail (the
timestamped FERRINUX marker line is excluded from the tail).

## Result

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`97857ac86474d220a21277d185e8a045dc44b47f517b152ae0350fd62e5fbd95`,
record `build-record-mb34.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb34-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb34-flag-{...} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py (40-line window + [4] 7-line post-Memory window)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py [1][2][3] | DIFF-PASS ×4 |

Gates: workspace green (73 suites, 0 FAILED), kernel clippy at the
8-warning baseline, x86_64-unknown-none check clean. Debug trace: the
first [4] draft counted the timestamped FERRINUX marker as an 8th
tail line (FAIL caught by our own checker before any golden
comparison was certified) — fixed by excluding FERRINUX-prefixed
messages from the replacement tail.
