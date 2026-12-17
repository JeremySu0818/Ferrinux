# M-B.8 setup.c reservation-flows evidence — 2026-12-17

Unit **M-B.8**: the four remaining setup.c reservation flows
(`memblock_x86_reserve_range_setup_data`, `reserve_bios_regions`,
`trim_snb_memory`, `reserve_brk`) — the §6 ledger item "brk/setup_data/
bios/snb reservations not modeled". Design:
`docs/design/x86-memory-slice.md` §3.7 (line-verified call graph +
probe results + decisions D1-D5). Payload: `rust/kernel-x86-64/src/main.rs`
(`mb8_reserve_setup_data` / `mb8_reserve_bios_regions` /
`mb8_trim_snb_memory` + the recorded reserve_brk no-op; diagnostic
instrument `mb8_probe` gated by `ferrinux.probe`).

Baseline: linux-stable v7.3.9 `d88db0afbbce` (frozen
`/home/jeremy/ferrinux-ref/linux`). Harness: q35/qemu64/2048M-default/
4smp, QEMU 11.1.4 TCG; golden conditions `console=ttyS0 panic=-1`.

## Evidence table

| # | artifact | leg | verdict |
|---|----------|-----|---------|
| 1 | `probe-capture-1.log{,.meta}` + `probe-capture-2.log{,.meta}` | `mb8_probe` instrument: raw gating facts (setup_data head, hardware_subarch, 0x40E/0x413 firmware words + ebda.c arithmetic result, PCI 0:2.0 vendor/device). Capture 1 = pre-implementation image, capture 2 = FINAL image (values identical — image-independent firmware facts) | probe RAN-TO-END ×2; **values identical across captures** |
| 2 | `qemu-monitor-info-pci.txt` | one-off QEMU monitor `info pci` (same conditions, isa-debug-exit removed to keep QEMU alive): the 0:2.0 device identity (Ethernet controller 8086:10d3 = the default NIC) + the full bus-0 topology | topology fact recorded |
| 3 | `boot-compare-report.txt` | `ferrinux-mb8-reg` (golden conditions, NO flag) vs `tests/golden/reference-defconfig-boot.log` — `compare_boot.py` strict protocol | **DIFF-PASS** — conditions 7/7, e820 9/9 + gaps 5/5, 14 protocol lines byte-exact; **zero emission** (the flows live behind the meminfo gate; no RAMDISK/Memory/PROBE lines without a flag) |
| 4 | `meminfo-compare-m2048.txt` | `ferrinux-mb8-flag-2048` (+`ferrinux.meminfo`) vs the same golden — `check_meminfo.py` | **DIFF-PASS** — RAMDISK identical, format identical, total 2096628K == 524157 pages, invariant available+reserved==total holds |
| 5 | `oracle-dump.txt` / `rust-dump.txt` / `oracle-provenance.json` / `oracle-run.log` | **M-B.8 addendum** — C-oracle differential (tools/oracle/reservation-flows/): 16 frozen fragments (setup.c flows + ebda.c + bios_ebda.h + platform-quirks.c + the memblock reserved-list engine) vs the Rust crate + labeled flow mirror, 20-scenario shared corpus (QEMU-actual composition + bios/snb/setup_data/brk variations), every scenario hand-derived first | **DIFF-PASS** — 102 dump lines byte-identical, 20/20 scenarios |

## Probe values (both captures)

```
FERRINUX-PROBE: setup_data=0x00000000 subarch=0
FERRINUX-PROBE: bios_kb=639 ebda_seg=0x9fc0
FERRINUX-PROBE: bios_start=0x0009f000 reserve=[0x0009f000-0xfffff] len_pages=97
FERRINUX-PROBE: pci 0:2.0 vendor=0x8086 device=0x10d3
```

Derived (design §3.7 decisions): flow 1 no-op (head 0); flow 2 ACTIVE
(gate open: subarch 0 = X86_SUBARCH_PC) reserving [0x9F000, 0x100000)
= 97 pages; flow 3 gate FALSE (0x10d3 ∉ snb_ids); flow 4 recorded
no-op (no brk mechanism in the slice — D4).

## Recorded observations (not failures)

- **The 97-page cross-validation**: the BIOS reservation span
  [0x9F000, 0x100000) = pfn [159, 256) = the golden's "On node 0,
  zone DMA: 97 pages in unavailable ranges" (§3.5). Structural: e820
  RAM ends 0x9fc00 (page 159 partial → memory page coverage ends pfn
  158); the BIOS reservation starts at pfn 159. The zone mechanism
  (init_unavailable_range) is the zone/memmap unit's to resolve — the
  1-page/33-page ranges remain open there.
- **Memory: figures**: the BIOS reservation adds ZERO pages to
  reserved∩memory (the intersection [0x9F000, 0x9fc00) is the partial
  page 159: `pfn_down(0x9fc00) = 159 = pfn_up(0x9F000)` → 0; verified
  against `intersect_page_count` semantics). The mb8 flag-2048 figures
  moved vs mb7b (code 20K→27K, reserved 144K→152K, available
  2096484K→2096476K) PURELY from image growth (+~7K payload code —
  §3.4 image-specific class; the same class as mb7b's 140K→144K).
  Totals/RAMDISK/format/invariant unchanged. The model value of flow 2
  is reserved-LIST fidelity (future allocations keep [0x9F000, 0x9fc00)
  out of region A's free part), not the current figure.
- **build warnings**: the two pre-existing `bad_asm_style` att_syntax
  warnings (main.rs:89 boot stub — REQUIRED per the crate header;
  xtask-generated piggy_gen.rs) remain; no new warnings from M-B.8
  (one `unused_parens` in the probe was fixed before commit).
- **Image**: 17b9cd40e5bdb01017fe36c078cc768bde7745751c7fe4d434307a63631f290e
  (final, probe-capture-2 + reg + flag-2048 all ran this image;
  round-trip gate passes; record not kept — verification build, same
  policy as the M-B.7a/M-B.7b builds).

## Reproduction

```sh
# probe instrument (any image):
tools/qemu/run_kernel.sh --kernel rust/dist/ferrinux-mb1-x86_64.bin \
  --tag <tag> --append "console=ttyS0 panic=-1 ferrinux.probe" \
  --marker "FERRINUX-MB5A: done"
# boot comparisons: as in docs/evidence/mb7-initrd-relocate-20261217/README.md
```

## Not claimed

- The early_memremap-failure branches (unmodelable in the payload —
  direct identity-map reads are infallible; trigger: the
  early_ioremap/memory-content unit).
- The SNB print paths (no printk infrastructure — console unit
  trigger; no control-flow effect).
- reserve_brk behavior with a real brk mechanism (D4 recorded no-op;
  trigger: the page-table unit).
- Universal behavioral equivalence — finite differential evidence
  only (AGENTS.md).