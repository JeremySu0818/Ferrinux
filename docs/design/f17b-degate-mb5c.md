# F.17b — de-gate the M-B.5c region: unconditional golden log lines

## The gap (audited 2026-12-20, this session)

`mb5c_memory_accounting` begins with

```rust
if !cmdline_has(zp, b"ferrinux.meminfo") { return; }
```

a historical (M-B.5c-era) harness convenience: the whole body — which
has since grown into the FULL setup_arch :296→ era chain (initrd
geometry, early reservations, F.16a/c/d, TSC-early, M-B.9 max_pfn,
F.16b/e, e820 ingestion, F.15a ACPI tables, NUMA fallback, F.15b,
F.16d-3, zone cluster, F.3b/c, F.17a, M-B.27/14/10/11b/13e,
start_kernel mid window, consoles, APIC/HPET window, TSC init,
calibrate, TLB …) — is skipped ENTIRELY on a plain boot. In C every
line in that chain is UNCONDITIONAL kernel behavior: the golden boot
(cmdline `console=ttyS0 panic=-1`, no project token) prints ~120
more lines than our no-flag boot does. This is the project's
largest known observable-behavior divergence.

## Audit: what is actually PROJECT-only inside the region?

Line-set diff of the full-model flag boot (`f17a-spot4096.log`,
flag token normalized away) vs `reference-m4096-boot.log` — extra
lines on OUR side total NINE, of which:

- 5 are VALUE-DRIFT renderings of golden lines (Linux version build
  metadata — compare_boot already normalizes by policy; tsc Detected
  MHz / clocksource tsc-early max_cycles / Calibrating-delay BogoMIPS
  — live-measured per F.6 contracts; Memory: … available — payload
  geometry, check_meminfo compares structurally not byte-wise);
- 2 are the `ferrinux.meminfo` cmdline-echo token residue (already
  real, checker-tolerated);
- 1 is the `input:` keyboard line present on both sides (position
  variance), 1 is the harness sentinel line (already UNCONDITIONAL —
  it appears in reg logs today).

There is therefore NO project-only debug output left to gate: the
early `return` is pure behavior suppression.

## Change

Delete the flag early-return from `mb5c_memory_accounting` (the
`cmdline_has` check + comment), rename the doc block: the function
becomes the plain `setup_arch`-mid + `start_kernel`-early flow; the
`ferrinux.meminfo` token's ONLY remaining role is (a) the
checker-facing flag-boot identity (the token still echoes in the
real cmdline echo lines) — the flag boot remains byte-identical
inside the region.

### Measured baseline (this binary, image c9c5fe8a…)

Normalized line counts (timestamps + flag token stripped): golden
m4096 = 400, flag boot = 299, **reg boot = 22** — the no-flag boot
jumps from the e820 table straight to the shutdown sentinel: the
ACPI table era, NUMA fallback, CPU topo, zone cluster, percpu,
consoles, APIC/IRQ substrate and the driver-era prints are ALL
inside the gated body (~277 lines suppressed). The residual golden
minus flag-boot gap (400−299) is the separate honest-absent debt
inventory (NODE_DATA, `percpu: Embedded`, later driver eras), not a
gating artifact. De-gating therefore takes reg boots from 22 to ~299
lines: full-model parity on plain boots.

## Harness impact analysis (pre-verified)

- `compare_boot.py` (the reg-boot gate): compares ONLY the protocol
  subset (banner → Command line → RAM map header → BIOS-e820) —
  emitted pre-mb5c today, unchanged. It does not enumerate or
  reject extra lines elsewhere (PCI/ACPI era lines already flow in
  reg logs). Reg compare_boot must re-run to DIFF-PASS ×4 memsizes
  anyway (matrix cmp-reg-*).
- Window checkers (`check_meminfo/zonemap/rcu_window/cmdline_logbuf`):
  the matrix runs them on FLAG boots only — unchanged behavior;
  their contracts are neither weakened nor relocated.
- The matrix's reg boots become full-model runs (their
  reached-model sentinel already unconditional). Boot wall-time
  roughly doubles for reg cases; the 180s QEMU timeout was never
  approached (flag boots complete with margin).
- Golden parity INCREASES: reg logs gain ~120 golden byte-exact
  lines; the only remaining reg-log-vs-golden deltas become the
  documented value-drift lines + the honest-absent debts
  (`percpu: Embedded`, `NODE_DATA(0) allocated`, etc.).

## Verification

fmt/clippy-8/workspace-1028/build → spot 4096/2048 (unchanged byte
windows) → reg4096 compare_boot DIFF-PASS → NEW: reg-log audit
(line-set superset check: golden lines present in reg log modulo the
drift/debt sets — record before/after counts as evidence) → 8
checkers → matrix f17ba (20) → ledgers.
