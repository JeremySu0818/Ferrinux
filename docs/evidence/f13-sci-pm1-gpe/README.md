# F.13a/b — ACPI SCI / PM1 / GPE runtime (evidence)

Design contract: `docs/design/f13-acpi-sci-pm1-gpe.md` (F.13a/b
slices; F.13c = sleep-init `\_Sx` + L179 + sys-off registry stays
open). Crate: `rust/drivers/acpi/acpica` (landed `814053d`); this
directory covers the PAYLOAD integration + verification (the
matrix label `f13a2`).

## Artifacts

- `probe-capture-boot.log` — the pre-implementation live probe:
  PM1_CNT SCI_EN=0 seed, PM1a_STS=0x0001, PM1a_EN=0, GPE bytes 0,
  exactly `_GPE._E01`/`_GPE._E02` methods, SMI_CMD 0xB2 with
  FADT.acpi_enable 0x02 (QEMU piix4 sets SCI_EN on that exact
  write), SCI GSI 9.
- `spot-boot-f13spot1-PANIC-method-cap.log` — the FIRST payload
  boot: pinned the live-namespace shape lesson — the C
  `acpi_ev_match_gpe_method` root walk hands EVERY namespace
  METHOD to the decode (all ~20 `_STA` device methods included),
  so the 16-slot stack buffer overflowed and the shape sentinel
  fired loudly (`FERRINUX-PANIC-MODEL: acpi/pci-root window out of
  model` at L176+1) exactly as designed. Fixed by the 128-entry
  static method table (and the buffer is STATIC: the fixture's
  method count is firmware-derived, never assumed).
- `spot-boot-f13spot2.log` — the fixed boot: full golden stream to
  `FERRINUX-MB5A: done` with ZERO sentinels; all F.13 gates
  (enable-mode, L178 chain gates, desc-9 request+RTE level gate,
  GPE create-state, update_all_gpes endstate differential, the
  post-button PM1e 0x0120-derived-from-table / STS-seed-preserved /
  sci_count==0 gates) passed LIVE. The L176–L196 region is
  byte-identical to `tests/golden/reference-defconfig-boot.log`
  (21 lines, timestamp-normalized comparison; the L178/L183
  prints now stand behind the functional gates with a zero-delta
  stream).
- `build-record-f13a2.json` — image `107041e9…` (the matrix
  subject), rustc/cargo 1.99.1. (The clippy-fix rebuild changed
  the artifact after matrix f13a1 passed on `efc14ad1…`, so the
  full matrix was re-run — f13a2 — on the committed image.)
- `matrix.out`, `attempts.txt`, `cmp-*.txt`, `logs/` — matrix
  **f13a2 pass=20 fail=0**: 8 model-reach boots (4 mem sizes ×
  reg/flag) + 12 window/matrix comparisons ALL `VERDICT:
  DIFF-PASS` on image `107041e9e65846d9…` (attempts: flag256 2 —
  one sanctioned pit-class `tsc era pit-fail` flake, every other
  boot attempts=1).

## Gate map (payload §5 endstates → sentinel strings)

- Enable phase 1 (`f13a_acpi_subsystem_init`): SMI transition at
  sanity-retry 0 only (`enable-already`/`enable-slow`/`enable-fail`
  fail loud — C's WARNING/timeout shapes are golden-absent),
  SCI_EN read-back (`sci-en-readback`).
- Phase 2 (window): `facs-absent`/`facs-invalid`, `fixed-init`,
  `gpe-create`/`gpe1-leg`/`gpe0-absent`/`method-cap`,
  `sci-gsi`/`sci-install`/`sci-gsi-unregistered`, `gl-init`,
  `l178-mode`/`l178-sci`/`l178-action`/`l178-desc9`/`l178-gl`,
  `pm1en-post-init` (differential: live ENABLE word vs the OR of
  enabled-slot `enable_bit_mask`s), `gpe-create-state`,
  `gpe-en-read`/`gpe-en-diff` (live bytes vs `enable_for_run`),
  the `l178-print-gate` at the print itself.
- Scan era (L183): `update-all-shape`/`update-all-state`/
  `polling-leg`/`gpe-dispatch` (D-2 seam — never reachable: status
  ∧ enable provably 0)/`gpe-endstate`/`gpe-signal`/
  `gpe-print-width`; the `%02X` pair renders from
  `block_base_number`/`gpe_count`.
- Button (D-6): `btn-clear`/`btn-enable` (the REAL
  acpi_enable_event read-back).
- Endstate (post-button): `end-sci-en`, `end-pm1` (EN vs the
  table, STS == seed minus the exact W1C bits — the 0x0001 TIMER
  seed survives), `end-sci-irq`/`end-desc9`/`end-sci-count`,
  `end-gpe`/`end-gpe-state`, `end-dispatch` (fixed + GPE counters
  all zero).
- IRQ layer: `sci-irq-set` (GSI≠9 is out of the legacy pin
  model — LIVE FADT gate), `sci-nonfresh`/`sci-istate`/
  `sci-level`/`sci-state`/`sci-rte` (pin-9 RTE: fresh vector,
  LEVEL, active-HIGH, unmasked, dest 0 — the fixture polarity,
  distinct from the F.11c edge pair), `gsi-map-shape`/`gsi-chip`/
  `gsi-pins` (the F.7b `pin_2_irq_legacy` + `irq_2_pin` witness).

## Verification summary

- Host cells: `acpi-acpica` 25 (event_core 16 + gpe 9) — green.
- Workspace tests: **979/0**.
- Clippy: payload exactly the 8 baseline sites; acpica/acpi-parse
  0; fmt applied.
- Spot boots: f13spot1 (sentinel evidence) → f13spot2 (full pass,
  L176–L196 byte-identical).
- Matrix f13a2: **20/20** DIFF-PASS (flag256 one sanctioned
  pit-class retry), image
  `107041e9e65846d9570d1718278a4367be70bd8320cc023ba1943560903ca8d4`.
- Registry/console/serial/input censuses untouched by design (no
  console paths); the ioport/port census files unchanged (the new
  port traffic is FADT-declared, never registered by C either).
