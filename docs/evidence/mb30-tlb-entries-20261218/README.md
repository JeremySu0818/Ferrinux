# M-B.30 evidence — the last-level TLB entries pair (2026-12-18)

The golden lines **L124-L125** (byte-identical across all four
goldens):

* L124 `Last level iTLB entries: 4KB 512, 2MB 255, 4MB 127`
* L125 `Last level dTLB entries: 4KB 512, 2MB 255, 4MB 127, 1GB 0`

`cpu_detect_tlb` (arch/x86/kernel/cpu/common.c:903-916, BSP
`identify_cpu`) calls the AMD `c_detect_tlb`
(`cpu_detect_tlb_amd`, amd.c:1205-1253, amd_cpu_dev :1274) then
prints both lines unconditionally. The payload (`mb30_tlb_entries_window`)
re-runs **the same runtime CPUID queries and the same branch
structure** at boot — zero pasted constants:

* vendor gate leaf 0x0 (`get_cpu_vendor` common.c:920-942 vs
  `AuthenticAMD`; B-30-1 drift = fail loud);
* family 0xF decode from leaf 0x1 (`__x86_family`/`__x86_model`,
  arch/x86/lib/cpu.c:8-25) — the `c->x86 < 0xf` early-return leg and
  the `extended_cpuid_level < 0x80000006` leg (common.c:1061-1062)
  mirrored (zeros-printed paths kept);
* leaf 0x80000006: `lld_4k/lli_4k = (ebx>>16)&0xfff / ebx&0xfff` →
  512/512; family-0xF leg: leaf 0x80000005 reloads THE SAME C
  VARIABLES (eax) before the 2M legs (`mask = 0xff`) — the subtle C
  dataflow preserved exactly (C's dead ebx/ecx/edx stores elided —
  no observable difference);
* dTLB 2M/4M (`>>1` "4M entry uses two 2M entries") and iTLB
  2M/4M (+ Erratum-658 family-0x15 leg mirrored) → 255/127 both
  sides; `tlb_lld_1g` never written by the AMD leg → 1GB 0.

CPUID itself: the payload's first inline `cpuid` (`cpuid_leaf`), the
kernel's own `native_cpuid` leg (arch/x86/include/asm/cpuid/api.h:26
is raw asm too — the CPU-interface instruction wrapper IS the Rust
implementation; LLVM's reserved-rbx xchg dance restores all 64 bits
of rbx — no E-001 exception-inventory change).

Derivations + boundaries: `docs/design/boot-mid-window-slice.md` §11.
Checker: `check_rcu_window.py` anchors +2 → 29-line modeled sequence.

## Result

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`491082d765e8dacbfb96c245e9a454d391242b8fec8adabfaa7c4e3179e9c71d`,
record `build-record-mb30.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb30-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb30-flag-{...} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py (29-line sequence)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py [1][2][3] | DIFF-PASS ×4 |

Gates: workspace green (0 FAILED), kernel clippy at the 8-warning
baseline, x86_64-unknown-none check clean.
