# F.16b — MTRR cache map + x86/PAT

Golden lines: reference-m4096 **L34** (`MTRR map: 4 entries (3 fixed +
1 variable; max 19), built from 8 variable MTRRs`) + **L35**
(`x86/PAT: Configuration [0-7]: WB  WC  UC- UC  WB  WP  UC- WT  `
— trailing TWO spaces: the 4-char name fields `WB  ` `WC  ` `UC- `
`UC  ` `WB  ` `WP  ` `UC- ` `WT  ` concatenated) — between the FIRST
and SECOND `last_pfn` prints. Identical in all four goldens.

## Pinned producers (7.3.9, d88db0afb)

- `cache_bp_init` cacheinfo.c:751-757 = `mtrr_bp_init` (mtrr.c:546-596)
  + `pat_bp_init` (pat/memtype.c:250-350) + `cache_cpu_init`
  (cacheinfo.c:713-724) gated on `memory_caching_control`; called from
  setup_arch **:1049** (immediately after `max_pfn =
  e820__end_of_ram_pfn()` :1046, before the trim leg :1050-1051 — the
  print stream proves it: last_pfn#1 → MTRR → PAT → (trim re-fetch
  arm: NOT taken) → last_pfn#2).
- `mtrr_build_map` generic.c:350-395: the fixed ladder (bytes 0-7 @
  64K, 8-23 @ 16K, 24-87 @ 4K — `size >>= 2` at i==8/24 from
  0x10000), fixed marking, `map_add_var` (:305-326: TOP_MEM2 WB + the
  valid variable MTRRs), the print args (n, fixed, n−fixed,
  `get_cache_map_size()` = fixed + 2·vcnt + tom2≠0,
  vcnt + tom2≠0) — fixture decode 4/3/1/19/8 LIVE.
- The overlap engine `add_map_entry` (:261-303) /
  `add_map_entry_at` (:183-238, merge-adjacent, returns the scan-index
  correction) / `clr_map_range_at` (:240-259, split-on-middle) /
  `rm_map_entry_at` / `get_effective_type` (:150-163) over
  `CACHE_MAP_MAX = 88 + 2·256` entries (:79) — translated literally
  (the C for-loop `i++` on EVERY continue path reproduced by manual
  increments; the corrected index can never go below -1 then +1 ⇒
  never negative at the array accesses).
- `get_var_mtrr_state` :136-148 (V bit @mask11, PAGE_MASK,
  `get_mtrr_size(mask) = -(mask | phys_hi_rsvd<<32)` :126-134) and
  `get_mtrr_state` :695-727 (cap FIX bit8; the 11 fixed MSRs as the
  u64 word view; defType TYPE=low8, ENABLED=(q&0xC00)>>10 ⇒ bits
  FIXED=1 ENABLED=2; AMD TOP_MEM2 leg `amd_special_default_mtrr`
  cleanup.c:807-827 gated vendor∈{AMD,Hygon} && family≥0xF &&
  SYSCFG bits21|22).
- **MSR numbers from the PINNED tree, not the architecture manual**:
  `MSR_MTRRcap` is `0x000000fe` (msr-index.h:125) — the earlier spec
  sketch assumed the architectural 0xFE0 and the first bring-up boot
  decoded cap=0 ⇒ WRONG map line (1/1/0/1/0); the live differential
  probe (reference bzImage on the harness, `f16b-refprobe4096`)
  rendered the golden 4/3/1/19/8 and the payload's own flag-gated MSR
  dump decoded `cap(0xFE)=0x508` (VCNT=8, FIX, WC),
  defType=0xC06, PAT=0x0007040600070406, fix64K=all-WB, var0
  base 0xC0000000/mask V ⇒ **MSR 0xFE is the baseline's read** —
  corrected pre-landing, fixture-decode re-verified byte-exact.
  Others verified: defType 0x2FF, fix 0x250/0x258-9/0x268-f, var pairs
  `0x200+2i / 0x201+2i` (uapi mtrr.h:84-85), PAT 0x277, TOP_MEM2
  0xC001001D, SYSCFG 0xC0010010. X86_FEATURE_MTRR = **CPUID.01H:EDX
  [12]** (cpufeatures.h:32 — the earlier sketch's 0x80000001 word was
  wrong); PAT EDX[16], PGE [13], SELFSNOOP [27].
- `pat_bp_init`: config-off leg never prints (CONFIG_X86_PAT=y both
  builds); CPUID gate ⇒ rdmsr 0x277; `!pat_msr_val` ⇒ firmware-disable
  print + emulated `PAT_VALUE(WB,WT,UC-,UC,WB,WT,UC-,UC)`
  = 0x0007040600070406 (:283) + `init_cache_modes` + return (CACHE_PAT
  stays clear); Xen-PV (hypervisor leaf `XenVMMXenVMM`) same early
  arm; errata vfm arms (:295-340, PentiumPro..Dothan / P4) sentinel;
  else **full PAT** `PAT_VALUE(WB,WC,UC-,UC,WB,WP,UC-,WT)` =
  **0x0407050600070106** (:345, mechanically decoded via the C macro)
  + CACHE_PAT + `init_cache_modes` (memtype.c:211-224: slots 7..0,
  4-byte name fields; `update_cache_mode_entry` mm/init.c:1024-1032
  programs the REAL `__cachemode2pte_tbl`/`__pte2cachemode_tbl`
  state). The MSR itself is written by `pat_cpu_init` (:226-240) via
  cache_cpu_init — the kernel's own ordering.
- `cache_cpu_init` runs the REAL bracket: `cache_disable` (CR0.CD +
  maybe wbinvd unless SELFSNOOP + CR4.PGE save/clear + CR3 reload +
  `mtrr_disable` save-and-clear defType) → `mtrr_generic_set_state` →
  `set_mtrr_state` (generic.c:921-949: compare-and-program ONLY — var
  pairs with PHYSBASE/PHYSMASK reserved-bit masking, the 11 fixed
  MSRs whole-word, defType vs the saved deftype_lo copy; the fixture
  zero-diff ⇒ zero MSR writes, the honest no-op) → `cache_enable`
  (CR3 reload + `mtrr_enable` restore + CR0.CD clear + CR4 restore) →
  `pat_cpu_init` (wrmsr 0x277 + `__flush_tlb_all` CR3 reload). The
  payload's inline-asm helpers are Intel-syntax (`mov rax, cr0` READ /
  `mov cr0, rax` WRITE — a direction inversion in the first draft
  corrupted CR0/CR4 with a garbage register and hung the era; caught
  by the first spot boot, fixed, re-verified).
- `mtrr_trim_uncached_memory` cleanup.c:855-985: the pre-trim legs
  render faithfully (mtrr_enabled, X86_FEATURE_MTRR,
  `disable_mtrr_trim` early_param, defType≠UC live-return **0 taken by
  the fixture** (0xC06&0xFF=WB), the generic_get_mtrr re-read with the
  BIOS-mask-fix WARN arm, the `highest_pfn==0` faithful
  "CPU MTRRs all blank - virtualized system." arm, the num[] WB/UC
  census early-returns); the actual trim machinery (e820 updates +
  prints + the caller's max_pfn re-fetch) is explicit out-of-model via
  `mtrr-trim-live`.
- CONFIG facts (both reference builds, `configs.txt`):
  `# CONFIG_MTRR_SANITIZER is not set` ⇒ `mtrr_cleanup()` is the
  `return 0` stub (cleanup.c:783-787) and `mtrr_cleanup=` /
  `disable_mtrr_cleanup` early_params are never registered — the
  cleanup engine is honestly ABSENT by the baseline's own config.

## Harness facts (live-pinned 2026-12-20)

- `/dev/kvm` is present; `run_kernel.sh` runs WITHOUT `-accel` (auto).
  The default-boot probes show NO `Hypervisor detected: KVM` (TCG
  signature) while `-accel kvm` explicitly boots a KVM guest — and
  **both** render the identical golden MTRR/PAT lines (the QEMU MTRR
  state behind MSR 0xFE is the same), so this era is
  accelerator-insensitive on this harness. The F.6d hypervisor gate
  continues to pin the default-TCG signature.
- MSR-backed first-ever era: every value in the two golden lines is
  decoded LIVE from the MSRs the baseline reads (no literals); a
  platform that changed them would change the line bytes and be
  caught by compare_boot/matrix, never whitelisted.

## Placement & sentinels

- Call site `mb5c_memory_accounting`: immediately after
  `mb9_print_last_pfn(max_pfn)` (the :1046 fetch print), before the
  max_low_pfn block — the C :1048-1051 slot.
- Section after F.16e in main.rs; engine constants/state under the
  upstream-aligned naming; era body `f16b_cache_bp_init(zp)` parses
  the era's two early_params over the REAL cmdline (substring twin of
  the token-wise matcher — the frozen cmdline carries neither token).
- Sentinel family `f16 …` (all render C's faithful line FIRST where C
  prints): `mtrr-disabled-notavail`, `mtrr-bios-disabled`,
  `mtrr-readonly` (dead-leg shape guard), `mtrr-nongeneric`,
  `mtrr-debug` (print_mtrr_state out of model), `phys-bits`,
  `map-exhausted`, `pat-not-supported`, `pat-disabled-firmware`,
  `pat-xenpv`, `pat-errata`, `pat-entry0`, `pat-secondary`,
  `mtrr-trim-live`, `f16b-endstate`.

## Verification

- Image `d55016ef7a5910147721a48871d654c85b4bdb63417e3b6ef7bdcebc0af39e73`
  (record `dist/f16b`, `build-record-f16b.json`).
- Spot 4096/2048: ZERO sentinels; MTRR+PAT between the last_pfn pair
  (ours L31-32/L30-31) byte-exact vs golden L34-35/L33-34
  (`windows/` anchor files), exactly-ONCE both sides; full boot to
  orderly shutdown (the CR/MSR bracket runs for real).
- reg4096 compare_boot VERDICT DIFF-PASS; four window checkers × both
  geometries 8/8 rc=0.
- Workspace 1028/0; payload clippy exactly the 8 baseline sites
  (`clippy-f16b.txt`); fmt clean.
- Matrix **f16b1**: **pass=20 fail=0 (of 20)** — all 8 boots
  reached-model (flag4096 attempt 3: two sanctioned `tsc era
  pit-fail` platform flakes per the frozen matrix policy; raw
  attempt logs preserved), 16/16 comparator DIFF-PASS. See `f16b1/`.
  Regime note (established, not F.16b-specific): reg boots carry the
  early protocol-prefix stream (the compare_boot contract); the
  post-e820 era stream, incl. this pair, prints under the
  `ferrinux.meminfo` diagnostic regime and is verified there.
- Bring-up evidence: `refprobe-default.log` (reference bzImage under
  the harness → golden lines reproduced), `dbg-boot.log` facts are
  the flag-gated MSR dumps captured during bring-up (the DBG block was
  REMOVED before landing; the logs remain as the correction evidence
  for the 0xFE finding), `spec-corrections.md`.
