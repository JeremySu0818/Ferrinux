# M-B.8 reservation-flows oracle differential — 2026-12-17

Evidence for the four setup.c reservation flows (M-B.8, payload
`mb8_reserve_setup_data` / `mb8_reserve_bios_regions` /
`mb8_trim_snb_memory` + the recorded reserve_brk no-op; design note
`docs/design/x86-memory-slice.md` §3.7): the **C-oracle differential**
leg of the dual-oracle verification strategy.

## What this directory is

`run.sh` orchestrates the differential:

1. **Generate** — `generate_oracle.py` extracts the baseline fragments
   from the FROZEN reference tree
   (`/home/jeremy/ferrinux-ref/linux`, v7.3.9 `d88db0afbbce`, read-only)
   by unique-anchor + brace-balanced matching: **16 fragments** from
   `include/linux/memblock.h` (reserve inlines + region-node inlines),
   `mm/memblock.c` (cap_size/insert_region/merge_regions/add_range/
   __memblock_reserve), `arch/x86/kernel/platform-quirks.c` (the bios
   gate setup), `arch/x86/kernel/setup.c` (reserve_brk, the setup_data
   walk, snb_gfx_workaround_needed, trim_snb_memory),
   `arch/x86/kernel/ebda.c` (reserve_bios_regions) and
   `arch/x86/include/asm/bios_ebda.h` (get_bios_ebda inline). Every
   fragment is recorded in `out/provenance.json` (source file + line
   range + anchor + sha256). The region-node inlines select occurrence 0
   (the CONFIG_NUMA=y versions — reference defconfig; initrd-oracle
   precedent). The tree is never modified.
2. **Compile** — `oracle_main.c` (harness: env stubs + loud-abort stubs
   + printk capture) + the generated fragments, unmodified bodies.
3. **Run** — the oracle processes the shared scenario corpus
   (`scenarios.txt`, 20 scenarios) → `out/oracle-dump.txt`.
4. **Rust side** — `cargo test -q -p memblock --test
   reservation_flows_oracle_dump` (target filter — both dump tests
   share the test name; a name filter would run both and the last
   writer would clobber the shared dump path) runs the SAME corpus
   through the crate primitives + a labeled flow mirror →
   `out/rust-dump.txt` (via `FERRINUX_MEMBLOCK_DUMP`, absolute path).
5. **Diff** — byte-compare. Any mismatch = FAIL (exit 1); raw dumps +
   provenance kept for evidence.

This is a differential EXPERIMENT using the original as oracle
(AGENTS.md); the oracle is test-only tooling and never enters the
kernel build.

## Harness design (oracle_main.c)

- **Environment model** (recorded):
  - `fw_low[]` = physical [0, 0x1000) — the fragments' only absolute
    addresses (0x40E EBDA segment, 0x413 BIOS RAM size KB).
    `__va`/`phys_to_virt` = direct pointers (the slice's identity-map
    model; the stub's real identity map covers [0, 4GiB) — M-B.6
    D4/D10).
  - `sd_buf[]` = the setup_data list window at physical [0x300000,
    0x310000); `early_memremap` = bounds-checked direct pointer (the
    REAL mechanism mm/early_ioremap.c:263-283 slot-chunked remap; its
    -ENOMEM failure branches are the payload's UNMODELABLE recorded
    branches — design §3.7 D1). Out-of-window = LOUD ABORT (corpus
    discipline).
  - PCI: `read_pci_config_16` serves corpus values for the one
    (bus, slot, func, reg) pair the snb gate reads (the REAL mechanism:
    pci-direct.h:12 + direct.c 0xCF8/0xCFC); `early_pci_allowed`
    serves the corpus value (the REAL mechanism: pci/early.c:54-58
    reads pci_probe — common.c:24-25 default → true; the pci= parsing
    domain recorded). Unexpected config reg = LOUD ABORT.
  - brk globals: corpus-set; the slice state = equal (design §3.7 D4).
    `__pa_symbol` = identity (recorded).
- **Config facts** pinned from the reference defconfig: CONFIG_NUMA=y
  (the extracted region-node inlines are the NUMA versions; add_range's
  nid WARN compiles), CONFIG_PCI=y (the snb PCI read path compiles).
- **Loud-abort stubs** (e820/initrd-oracle precedent — reaching one =
  the scenario/corpus violated a recorded fact = harness bug):
  `memblock_double_array` (fixed-array capacity headroom),
  `memblock_set_current_limit`-class writers (n/a here). WARN_ON/BUG_ON
  firing = list corruption = loud abort.
- **printk capture**: level-prefix strip; the KERN_DEBUG snb entry
  print becomes a dump `L` record (the payload's silence is the
  recorded deviation — console unit trigger; no control-flow effect).
  The KERN_WARNING failure path is unreachable in the harness
  (reservation failures would need array exhaustion — headroom
  discipline).
- **Compile flags** (documented deviations, extracted code unmodified):
  `-Wno-format` (LP64-equivalence vs glibc checker — initrd-oracle
  precedent); `-Wno-unused-variable` (the harness's memblock_dbg no-op
  drops the frozen `__memblock_reserve` debug-only `end` local's only
  use — host-side artifact of the stub). The `end_rgn`
  maybe-uninitialized warning from the FROZEN `__memblock_add_range`
  flow is deliberately NOT suppressed — benign, hand-verified (the
  two-pass `repeat` structure assigns `end_rgn` at both `nr_new++`
  sites whenever `insert` is true; the merge is reached with
  `nr_new > 0 && insert` only on the second pass, where every
  increment assigned it; gcc cannot prove the cross-`goto`
  correlation).

## Corpus discipline (scenarios.txt)

Grammar: `S <name> flows`; `E <subarch> <bios_kb> <ebda_seg> <pci_vendor>
<pci_device> <early_pci_allowed>` (defaults = the QEMU facts: 0 639
0x9fc0 0x8086 0x10d3 1 — the probe captures); `B <addr> <size>`
baseline reserved entries (flags 0 — recorded; applied BEFORE the
flows, the baseline's :805/:819/:821 state); `D <addr> <next> <type>
<len> [<ind_type> <ind_len> <ind_addr>]` setup_data entries; `H <head>`
hdr.setup_data; `K <brk_start> <brk_end>` brk globals (default equal —
the slice state).

20 scenarios: the QEMU-actual composition (probe-verified facts →
[0x9F000, 0x100000) = 97 pages — the boot-evidence cross-validation);
bios clamp/pull-down/boundary/gate-closed variations (640-clamp,
128-min-boundary, below-min, ebda pull-down, ebda zero, ebda above,
XEN + LGUEST gates); snb gate open (two ids) + three closed paths
(vendor/device/early_pci); setup_data single/chain/INDIRECT-target;
the combined composition; brk no-op; overlap-merge (the real engine's
merge across a B/bios overlap). Every scenario's expected structure
was HAND-DERIVED from the frozen algorithms first (the derivations are
pinned in scenarios.txt comments + the Rust test's assertions); the C
oracle matched every derivation.

Rules: D entries DISJOINT from B ranges and from each other (the real
kernel's add_range flags WARN — memblock.c:670 — fires on
RSRV_KERN-over-flags-0 split overlaps; the harness abort encodes the
same expectation); the reserved list stays FAR below
INIT_MEMBLOCK_REGIONS=128; brk globals stay equal unless a scenario
says otherwise (D4).

## Design boundary (recorded)

- **Mirror-vs-payload layering**: the Rust dump side mirrors the frozen
  C control flow on top of the crate primitives; the payload's inline
  flows are the same transcription reviewed against the same
  citations. The differential verifies the ALGORITHMS + gate decisions
  + composition; the layering residual (mirror vs payload drift) is
  recorded with trigger: any future edit to either side without the
  other (initrd-oracle precedent). The boot-level regression + probe
  captures pin the payload on the QEMU facts.
- **Union coverage**: the dump compares the lists as sorted/disjoint/
  minimal region sequences (the Rust RegionList is already minimal);
  the C side interval-merges its raw list. Flag-sensitive merge
  grouping (memblock.c:535-562 merges only same-node+same-flag adjacent
  regions; the corpus mixes flags 0 and RSRV_KERN) is observationally
  inert for the UNION comparison — recorded (initrd-oracle precedent;
  the disjointness discipline keeps flag-mismatched adjacencies from
  arising in the corpus except the overlap-merge scenario, where both
  sides use flags 0... the B/bios merge there is same-flags — grouping
  identical).
- **early_memremap failure branches**: UNMODELABLE on both sides
  (the payload's direct identity-map reads are infallible; the harness
  environment is in-window by corpus discipline) — recorded (design
  §3.7 D1; trigger: the early_ioremap/memory-content unit).
- **reserve_brk**: the mirror transcribes the fragment's guard
  faithfully; the corpus keeps the globals EQUAL (the slice state —
  D4: the payload has no brk mechanism, so the guard's no-op is the
  differentiable behavior; the unequal case is out-of-corpus,
  recorded; trigger: the page-table unit).
- **The setup_data walk's buffer indirection**: the C side reads entry
  fields from `sd_buf` at the entry addresses; the Rust side uses the
  corpus D-entry fields directly — equivalent by construction (the
  harness writes exactly the corpus fields into the buffer); recorded.

## How to run

```sh
./run.sh                 # default out dir; FERRINUX_REF_LINUX override
./run.sh /tmp/some-out   # custom out dir
```

Dependencies: python3, gcc (host), cargo (workspace `rust/`).

## Evidence

- `out/oracle-dump.txt` / `out/rust-dump.txt` / `out/diff.txt` /
  `out/provenance.json` / `out/oracle_generated.c` — raw artifacts.
- Formalized copies + run log:
  `docs/evidence/mb8-reservation-flows-20261217/` (the M-B.8 unit
  evidence — probe captures, monitor topology, boot comparisons).
- Boot level: M-B.8 main evidence (reg strict + flag-2048 content
  DIFF-PASS; the flows are meminfo-gated, zero emission without a
  flag).