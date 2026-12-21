# GSIA/GSIG `acpi_pci_link_allocate` (penalty selection + `_SRS`)

Unit id `gsia-gsig`. Image `843cad29…`
(`dist/build-record-gsia-gsig.json`).

## What landed

The real `acpi_pci_link_allocate` core (drivers/acpi/pci_link.c:534-599)
in `acpi-parse::link`:

- `link_possible_full` (resources.rs): the first non-blank `_PRS`
  IRQ/ExtIRQ descriptor's flag decode — triggering, polarity,
  resource_type — alongside the possible-IRQ list.
- Penalty tables and selection: `isa_irq_penalty` (pci_link.c:433-452),
  `pci_sharing_penalty`, `irq_get_penalty` (with the SCI penalty),
  balance-mode reverse iteration, strict-better promotion only.
- `build_link_resource` + `link_set` (pci_link.c:275-388): one-descriptor
  resource buffer, `_SRS` evaluation, `_STA` query, `_CRS` re-read,
  ISA penalty bump. The q35 GSIA-H `_SRS` methods are empty no-ops
  (static-buffer links), so allocation is determined by the possible
  list + penalties; LNKA-H `_SRS` bodies are fail-loud.
- `allocate_irq`: picks the best possible IRQ, sets it, marks
  `initialized`, returns the allocated ISA IRQ.

Payload wiring: the `acpi_link_list` persists in `F38_LINK_LIST`
(built by the F.38 window); `f38_allocate_link` runs
`acpi_pci_link_allocate` for the link behind each device's `_PRT`
route — AHCI 00:1f.2 pin 1 → GSIA (index 8) → ISA IRQ 16, e1000e
00:02.0 pin 1 → GSIG (index 14) → ISA IRQ 22 — and prints
`acpi_handle_info`'s `Enabled at IRQ %d` from the actual allocation.

## Verification

- Host cells (`acpi-parse` `link_devices`): GSIA→16, GSIG→22, LNKA
  keeps its `_CRS`-active 10 on the penalty tie; `_PRS` flag decode
  (EXTENDED_IRQ, level, active-low) pinned. 5/5 pass.
- 2048 MiB boot: `ACPI: \_SB_.GSIA: Enabled at IRQ 16` before the
  AHCI banner and `ACPI: \_SB_.GSIG: Enabled at IRQ 22` before the
  e1000e probe, byte-identical to the golden.
- Matrix: `gsia-gsig pass=20 fail=0 (of 20)`.

## Adjacent defects fixed during verification

- `tools/tests/run_matrix.sh`: the completion sentinel still grepped
  the kernel-side `FERRINUX-MB5A: done` line, removed by the ring-3
  `/init` unit (db25720) in favour of the init's own
  `FERRINUX-INIT: done` marker (already the `run_kernel.sh` default).
  Updated to the current marker — the hang/truncation detection is
  unchanged.
- `run_init` PD split: `core::ptr::write_bytes` on `*mut u64` counts
  in elements, but the USER_PD1/USER_PD127 zeroing passed `512 * 8`,
  zeroing 32 KiB and wiping `IDT_TABLE` (0x12fa850). A timer IRQ
  arriving before ring-3 entry then #GP'd on gate use (~40% of
  boots triple-faulted; `-d int` tracing masked it). Fixed to count
  `512` elements; 15/15 consecutive 2048 MiB boots pass.
