# F.13d — GPE DISPATCH_METHOD EXEC (D-2 GPE leg closed) — evidence

Design: `docs/design/f13-acpi-sci-pm1-gpe.md` §9 (D-11 inline-defer,
D-8 pinned interpreter gap, D-9 GPE-region fail-loud).

## Scope
`acpi_ev_gpe_dispatch` + `acpi_ev_finish_gpe` +
`GPE_CONDITIONAL_ENABLE` (evgpe.c:748-849/:655-687;
hwgpe.c:265-272) in `acpi-acpica/evgpe` (the new `GpeExec` seam
threaded through `gpe_detect`/`update_all_gpes`/
`evsci::sci_xrupt_handler`); the term-level MethodData CALL arm +
`ns_lookup` + `eval_method_gpe` (ACPI_IGNORE_RETURN_VALUE posture)
in `acpi-parse/exec`; payload `F13GpeExec`/`F13GpeRegions`/
`f13_gpe_method` executing `\_GPE._Exx` over the LIVE namespace at
both dispatch call sites (scan-era polling + SCI handler).

## Fixture forensics
`fixture-forensics.md` — `_E01` empty / `_E02` = term-level Call
to `\_SB_.CPUS.CSCN` (15-byte body hex) / CSCN flags=8, 419-byte
body opening `5b 23` Acquire (the pinned interpreter gap,
`AmlBadOpcode(0x5b23)`). Dev tool:
`rust/drivers/acpi/acpi-parse/examples/gpebody.rs`.

## Host cells
- `acpi-acpica` 34 total; `gpe_cells.rs` 11:
  `gpe_detect_active_legs` (FULL LEVEL dispatch ledger: DISABLE
  RMW → EXEC → clear-after → CONDITIONAL_ENABLE),
  `gpe_dispatch_edge_sequence` (EDGE W1C BEFORE the method),
  `gpe_dispatch_not_modeled_leg` (DISABLE, no re-enable, honest
  type+number at the seam).
- `acpi-parse` 46 total; `f13d_gpe_exec.rs` 3: `_E01` Ok under
  the GPE posture, `_E02` → pinned `AmlBadOpcode(0x5b23)`, CSCN
  0-arg/Serialized signature pin (the gap is the BODY, not the
  call signature).
- Workspace `cargo test --release --workspace`: **1015/0**
  (+5 new cells over the F.12a snapshot 1010).
- clippy: touched crates 0 (`--all-targets`); payload exactly the
  8 baseline sites; fmt clean on touched files.

## Live verification
- Boot never dispatches (fixture GPE STS ∧ EN == 0): the
  `gpe-signal`/`gpe-endstate`/`polling-leg` payload gates re-earn
  it every boot; the EXEC seam itself is host-cell verified (the
  golden family has no SCI).
- Spot boots `f13d-spot2048-*.log` / `f13d-spot4096-*.log`
  RAN-TO-END, zero `FERRINUX-PANIC-MODEL`, golden
  "ACPI: Enabled 2 GPEs in block 00 to 3F" byte-exact
  (2048 L120).
- Matrix `f13d1`: **pass=20 fail=0** on image `d66d8b1e…`
  (`build-record-f13d1.json`, `image-sha.txt`); all 4 reg +
  16 flag DIFF-PASS (cmp-*.txt, logs/); `attempts.txt`: flag512
  attempts=2 = one sanctioned pit-class flake (logs/attempts/),
  every other boot first-try.

## Still open (honest absences)
- D-8: `_E02`→CSCN CPU-hotplug scan BODY (Acquire/While/SystemIO
  fields/Notify) — the hotplug-device era; crate error pinned,
  payload PANIC tag `gpe-exec-gap`.
- Fixed-event handler BODIES (`acpi_button_event`,
  `acpi_rtc_event_interrupt`) — the last D-2 leg,
  `sci-fixed-dispatch` fail-loud (needs the button/rtc driver
  runtime eras).

## Build-determinism finding (recorded)
The matrix verified image `d66d8b1e…` built from the EXACT
committed tree (a post-matrix doc-comment experiment was reverted
before commit; the tree verified == the tree committed). A
control experiment during this unit showed the toolchain is NOT
byte-deterministic across rebuilds of an unchanged stub
(arch/x86/boot/compressed) — stub/gz/payload shas all changed
with zero source change to those stages. The provenance anchor is
therefore (source tree, toolchain) → recorded image, not a
byte-reproducibility claim; a post-commit rebuild reproduces a
behaviorally identical image (spot-boot re-verified).
