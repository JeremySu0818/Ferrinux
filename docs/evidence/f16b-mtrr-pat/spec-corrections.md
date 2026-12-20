# F.16b spec corrections (pre-landing, from live evidence)

Three pinned-spec errors made it into the design sketch and were
caught by source re-verification or the first live boots. All fixed
before landing; artifacts in this directory.

## 1. `MSR_MTRRcap` is 0xFE in the pinned baseline (NOT 0xFE0)

- Sketch assumed the architectural Intel MTRR capability MSR 0xFE0.
  The PINNED tree defines `#define MSR_MTRRcap 0x000000fe`
  (arch/x86/include/asm/msr-index.h:125) and `mtrr_bp_init`/
  `get_mtrr_state` rdmsr THAT number.
- Live evidence chain:
  - `dbg-boot-anomaly.log`: our payload reading 0xFE0 →
    `cap0000000000000000` ⇒ rendered `MTRR map: 1 entries (1 fixed +
    0 variable; max 1), built from 0 variable MTRRs` — WRONG vs the
    golden `4 entries (3 fixed + 1 variable; max 19), built from 8`.
  - `refprobe-default.log`: the reference defconfig bzImage booted on
    THIS harness (2026-12-20) prints the golden line verbatim
    (L35-36) — the platform feeds the baseline's 0xFE read the real
    state; the reference behavior IS the spec.
  - `dbg-boot-corrected.log`: with the constant fixed to 0xFE the
    payload decodes `cap0000000000000508` (VCNT=8, FIX, WC) and
    renders the golden bytes LIVE.
- Lesson recorded in the code comment at `F16B_MSR_MTRRCAP`.

## 2. X86_FEATURE_MTRR is CPUID.01H:EDX[12] (NOT 0x80000001 EDX[12])

- The earlier sketch placed the bit in the extended word; the pinned
  cpufeatures.h:32 says `( 0*32+12)` = leaf 1 EDX bit 12. The fixture
  (`leaf1 edx178bfbfd`) has it set.

## 3. Intel-syntax CR access direction (implementation defect, dev
cycle only)

- The harness's rustc `asm!` defaults to Intel syntax: `mov cr0, rax`
  WRITES CR0, `mov rax, cr0` READS. The first draft inverted
  read/write ⇒ cache_disable wrote a garbage CR0/CR4 and the boot
  silent-halted right after the PAT line (pre-fix boot logs remain in
  the qemu-logs history: `f16b-spot4096-20261220T0313*`). Fixed;
  the landed boots execute the full cache_disable/set_state/
  cache_enable/pat_cpu_init bracket to completion (full boot to
  orderly shutdown).

## Harness accelerator note

- `/dev/kvm` exists and `-accel kvm` works, but the default
  (no-flag) boots run TCG (no `Hypervisor detected: KVM` in the
  reference probe; the F.6d hypervisor gate pins the TCG signature).
  MTRR/PAT lines are identical either way — the era is
  accelerator-insensitive on this fixture.
