# F.13c — ACPI sleep-init (`acpi_sleep_init`) + sys-off registry (evidence)

Design contract: `docs/design/f13-acpi-sci-pm1-gpe.md` §3 (the
L179 `(supports S0 S3 S4 S5)` contract) + §4 (`f13c` sleep-init
cell, the mb36f L179 synthesis retiring) + §5 (sleep_states + the
sys-off registry endstates). Crate slice:
`rust/drivers/acpi/acpica/src/hwxface.rs`; payload cell
`f13c_acpi_sleep_init` (kernel-x86-64 main.rs, F.13 section) at
C's bus.c:1429 position. Matrix label: **f13c1**.

## What is functional (vs the old synthetic L179)

* `acpi_get_sleep_type_data` (hwxface.c:335-444) evaluates the
  LIVE namespace `\_Sx_` Name-packages through the full C switch:
  NOT_FOUND = optional-invalid (no warning), non-Package ⇒
  AE_AML_OPERAND_TYPE, count 0 ⇒ AE_AML_PACKAGE_LIMIT, count 1 ⇒
  (v, v>>8), count>=2 ⇒ (e0, e1) with the Integer gate on
  elements [0..2] ONLY. AML `Zero` elements ARE integers (the
  fixture `\_S5_` shape).
* The cell runs the real legs: dmi-check (fixture BIOS year
  >= 2012 ⇒ the `acpi_nvs_nosave_s3` mirror; `acpisleep_dmi_table`
  matches no fixture identity ⇒ `old_suspend_ordering` false),
  `sleep_states[S0]=1`, `register_syscore`, the S1..S3
  suspend_setup loop (+`suspend_set_ops`), `s2idle_set_ops`,
  the S4 hibernate leg (+`hibernation_set_ops` + the
  `acpi_check_s4_hw_signature = -1` leg capturing the FACS
  `hardware_signature` — the F.13b D-5 word, actbl.h:165), the
  S5 leg's THREE `register_sys_off_handler` entries
  (POWER_OFF_PREPARE/POWER_OFF/RESTART_PREPARE @
  SYS_OFF_PRIO_FIRMWARE=224 with the `acpi_power_off_prepare`/
  `acpi_power_off` identities in C's registration order), the
  L179 print rendered from the LIVE `sleep_states[]` loop, and
  `register_reboot_notifier(&tts_notifier)`.
* Recorded honest absences (no fake success): the suspend/
  hibernate/s2idle ops RUNTIMES, `do_sys_off_handlers` dispatch,
  and `\_TTS` evaluation are the shutdown/PM eras; the reduced-
  hardware disjunct never evaluates (the window's FADT gate
  already pins full HW).

## Artifacts

- `build-record-f13c1.json` — image
  `87ba4b9008eb76f202852db2785e175f7fedcdd2dee2a7e66b9d45f4efac7334`
  (the matrix subject), rustc/cargo 1.99.1.
- `spot-boot-pitflake.log` — the FIRST spot boot died in the
  documented `tsc era pit-fail` flake class (pre-ACPI,
  unrelated); kept as the retry-trail evidence.
- `spot-boot-f13cspot3-pass.log` — the clean full boot (249
  lines, zero sentinels, ends at `FERRINUX-MB5A: done`); all F.13c
  live gates ran (sleep-states bitmap {S0,S3,S4,S5}, sys-off
  registry exact 3-entry match, sleep-ops legs, sleep-types ==
  S3(1,1)/S4(2,2)/S5(0,0), s4-sig == the live FACS word). The
  L176–L196 region is byte-identical to
  `tests/golden/reference-defconfig-boot.log` (21-line
  timestamp-normalized diff; verified on all THREE retry boots —
  f13cspot3-215744Z/215745Z/215746Z, this copy is 215746Z).
- `matrix.out`, `attempts.txt`, `cmp-*.txt`, `logs/` — matrix
  **f13c1 pass=20 fail=0**: 8 model-reach boots + 12 window/
  matrix comparisons ALL `VERDICT: DIFF-PASS` on the committed
  image (attempts: flag256 2 — one sanctioned `tsc era pit-fail`
  flake, every other boot attempts=1).

## Gate map (payload endstates → sentinel strings)

All via `panic_model_f13_acpi_events` (`FERRINUX-PANIC-MODEL:
acpi events <what> out of model <detail>`): `sleep-states` (the
live bitmap must equal {S0,S3,S4,S5} — any other valid-state set
means a different golden `(supports …)` line), `sys-off-count` /
`sys-off-entry` (mode+224+identity per slot), `sleep-ops` (the
suspend/s2idle/hibernate/syscore/tts legs), `sleep-types` (the
fixture-pinned SLP_TYP table), `s4-sig` (capture integrity vs the
live FACS+8), `sleep-supported` (the loop-bound BadParameter /
post-load Impossible statuses — never swallowed), `sys-off-cap`
(registry tripwire).
