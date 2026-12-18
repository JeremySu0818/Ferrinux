# M-B.31 evidence — the smpboot CPU0 announce (2026-12-18)

The golden line **L138** (byte-identical across all four goldens):

`smpboot: CPU0: AMD QEMU Virtual CPU version 2.5+ (family: 0xf, model: 0x6b, stepping: 0x1)`

`native_smp_prepare_cpus` prints `pr_info("CPU0: ")`
(arch/x86/kernel/smpboot.c:1242, pr_fmt KBUILD_MODNAME "smpboot: "
:40) then `print_cpu_info` (common.c ~:864-890). The payload
(`mb31_smpboot_cpu0`) derives everything at RUNTIME:

* the brand via the `get_model_name` mirror (common.c:827-856):
  CPUID 0x80000002/3/4 into 48 bytes + the exact whitespace trim —
  the pinned-QEMU brand is **"QEMU Virtual CPU version 2.5+" (29
  bytes — NO "AMD")**, discovered by runtime leaf dump: the golden's
  leading "AMD " is print_cpu_info's VENDOR PREFIX leg
  (`strstr(brand,"AMD")` fails → `c_vendor` prepended), reproduced
  exactly (§12 anatomy note);
* `c->x86`/`c->x86_model`/`c->x86_stepping` from leaf 0x1
  (`__x86_family`/`__x86_model` arch/x86/lib/cpu.c:8-25; stepping
  `sig & 0xf`) → 0xf / 0x6b / 0x1, printed `%x` minimal digits;
* the `stepping || cpuid_level >= 0` guard leg.

Debug trace (preserved for the record): the FIRST landing attempt
panicked its own verification pass — the emitted line was byte-exact
yet the verification constant wrongly assumed "AMD" was brand
content; the BRANDRAW dump of the runtime leaves proved the
brand/prefix anatomy (the FAIL was caught by OUR invariant, the
golden line never mismatched).

Derivations + boundaries B-31-1 (no-brand-leaf VM drift fail loud;
the vendor-prefix + trim legs stay faithful):
`docs/design/boot-mid-window-slice.md` §12. Checker:
`check_rcu_window.py` anchor +1 (`smpboot: CPU0: `) → 30-line
modeled sequence.

## Result

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`e39cc9d68cff527259a6e30abbee59a2981b0315f7d42e244d02bd70399db896`,
record `build-record-mb31.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb31-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb31-flag-{...} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py (30-line sequence)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py [1][2][3] | DIFF-PASS ×4 |

Gates: workspace green (0 FAILED), kernel clippy at the 8-warning
baseline, x86_64-unknown-none check clean.
