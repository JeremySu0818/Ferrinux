# F.16a — `x86_configure_nx`/`x86_report_nx` + `apic_setup_apic_calls`

Golden positions: reference-m4096 **L26-L27** (`NX (Execute Disable)
protection: active`, `APIC: Static calls initialized`) / the other
three goldens L25-L26 — exactly between the e820 table and the tsc
pair (DMI trio at golden L27+/L28+ remains the F.16c gap).
Spec: `docs/design/f16-e820-to-ramdisk-cluster.md` §F.16a.

## Pinned producers (7.3.9, d88db0afb)

- `x86_configure_nx` setup.c:848-854 — `__supported_pte_mask`
  (init `~0`, init_64.c:106) gains/loses `_PAGE_NX` from
  `boot_cpu_has(X86_FEATURE_NX)`.
- `x86_report_nx` setup.c:856-870 — CONFIG_X86_64 ⇒ two live arms:
  KERN_INFO `NX (Execute Disable) protection: active` / KERN_NOTICE
  `Notice: NX (Execute Disable) protection missing in CPU!` (third
  non-PAE arm compile-dead).
- Feature chain: generic_identify common.c:1061-1065 — extended max
  = `cpuid_eax(0x80000000)` guarded `(eax & 0xffff0000) ==
  0x80000000`; the 0x80000001 EDX word read only once
  ext_max ≥ 0x80000001; NX = EDX bit 20. NO `nx=` cmdline param
  exists in this tree (grep-pinned: no `setup_nx`/`nx_priority`).
- `apic_setup_apic_calls` apic/init.c:83-89 — `apic->native_eoi =
  apic->eoi` prefill + `update_static_calls` (15 slots,
  :60-81 — names recorded in `F16aState`) + pr_info `Static calls
  initialized` (pr_fmt `APIC: `). NO hardware access.
- Call order (setup.c:975-1020): e820 table print (:975) →
  `x86_configure_nx` (:987, silent) → `parse_early_param` →
  `x86_report_nx` (:994) → `apic_setup_apic_calls` (:996) →
  `if (acpi_mps_check())` (:998-1004) → `e820__finish_early_params`
  (:1006, silent here) → `dmi_setup` (:1011) →
  `init_hypervisor_platform` (:1017, silent: no DMI vendor match) →
  `tsc_early_init` (:1020).
- `acpi_mps_check` acpi/boot.c:1739-1757: both body arms are
  `#if defined(CONFIG_X86_LOCAL_APIC) &&
  !defined(CONFIG_X86_MPPARSE)`-gated; the reference config BUILDS
  MPPARSE=y (the golden's own `found SMP MP-table` print proves it)
  ⇒ the function IS `return 0` on this config family — documented
  config-gated no-op leg (the MP-table scan itself is F.16e).

## Payload placement & stream mechanics

- Era fn `f16a_nx_and_apic_calls()` + `F16aState`/`F16A_STATE` +
  `panic_model_f16` (tag family `f16`) in the F.16a section before
  the F.6b section; CALL inside `mb5c_memory_accounting`
  immediately BEFORE `f6b_tsc_early_era(zp)`.
- Stream-order mechanics FINDING (resolved during landing):
  `mb5c_memory_accounting` is called from `rust_main` AFTER
  rust_main's RAM-map block (BIOS-provided + BIOS-e820 table), so
  the call position lands the pair exactly after the e820 table —
  despite `f6b_tsc_early_era`'s call site sitting textually before
  mb5c's own e820-print section (there is none — the RAM map is a
  rust_main leg). Golden/ours position verified per geometry.
- The `x86_configure_nx` leg is FOLDED into the era (C :987 vs the
  :994 report): nothing between consumes the pte mask (no early
  debug console; page tables are the M-B.6 stub) and the decision
  is CPUID-only time-independent — stream-equivalent, recorded.
  RECORDED DEBT: the page-table era re-earns from the
  `pte_mask_nx` state fact.

## Arms & gates

- NX decision = the exact generic_identify chain (not a bare bit
  read): ext_raw leaf, 0xffff0000 presence guard, ext_max ≥
  0x80000001 gate, EDX bit 20.
- NX-ABSENT arm is NOT sentinel-ed at the print (faithful C
  KERN_NOTICE renders), then the golden-family drift gate
  `panic_model_f16(b"nx-absent", ext_max)` fires — line model
  protects C semantics, gate protects the capture.
- APIC leg FINDING (first draft was WRONG and is recorded): an
  initial gate calling `f7a_lapic_base()` panicked LIVE
  (`irq substrate lapic-base-unlatched`) — at the :996 stream
  position the F.7a LAPIC era has not run, and C's leg touches no
  hardware at all (pure fn-pointer wiring). Corrected: the era
  records the FACT (native MSR driver = the payload's only APIC
  implementation; `f7c_eoi` is the sole APIC_EOI writer, exercised
  LIVE by the F.7c clockevent path every boot) and the
  HARDWARE/ORDER identity is gated in `f7a_setup_local_apic`
  (which runs in the same meminfo-gated mb5c flow AFTER F.16a, as
  in C: :996 precedes the LAPIC bring-up era): `calls-after-native`
  (wiring fact must hold when LAPIC setup runs) + `native-base`
  (the LATCHED base must be the FEE0 default — the F.15b gate pins
  the declared value; this pins what live dispatch runs on).
- Endstate gate: `pte_mask_nx && nx_active && apic_calls_wired` ⇒
  else `panic_model_f16(b"endstate", 0)`.
- Honest partial model (documented, never claimed machinery): the
  15 static-call SLOTS are wiring facts; the static-call machinery
  + `apic_install_driver` transfer belong to an APIC-driver-object
  era.

## Verification

- Image `6e005847d96d244d…` (record `dist/f16a`, copied to
  `build-record-f16a.json`), `docs/evidence/f16a-nx-apic-static-
  calls/`: spot4096/spot2048 (meminfo regime, ZERO sentinels, full
  model slice to orderly-shutdown), `windows/` pairs BYTE-EXACT vs
  reference-m4096 (L26-27) and reference-defconfig (L25-26), each
  line exactly-ONCE; reg4096 `compare_boot` DIFF-PASS; the four
  window checkers rc=0 on BOTH geometries (8 runs); workspace
  1028/0; payload clippy exactly the 8 baseline sites; fmt clean;
  matrix **f16a1 20/20** (one sanctioned flag4096 pit-class
  retry) on the recorded image.
