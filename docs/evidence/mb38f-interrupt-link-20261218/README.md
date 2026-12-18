# M-B.38-F — the ACPI PCI interrupt-link window (golden L217-L232)

Date: 2026-12-18. Unit: `mb38f_interrupt_link_window`
(rust/kernel-x86-64/src/main.rs), crate work in `rust/acpi-parse`
(retained Method/Region/Field payloads + `resources::first_link_irq`).
Design: docs/design/boot-mid-window-slice.md §19.
Classification: **PARTIAL MODEL** (window FUNCTIONAL from live AML
evaluation + live conf1 traffic; full interpreter/ACPI scan/link
routing obligations recorded in
docs/inventory/07-implementation-classification.md).

## What the window is

The sixteen `ACPI: PCI: Interrupt link LNKA..LNKH/GSIA..GSIH
configured for IRQ N` lines between the M-B.37-F enumeration window
and `iommu: Default domain type:` — byte-identical across all four
goldens (LNK IRQs 10,10,11,11,10,10,11,11; GSI IRQs 16..23; no
"disabled" lines because PIRQRC bit7 = 0 on this VM).

## Baseline chain (frozen tree, drivers/acpi/pci_link.c)

scan handler on `_HID` "PNP0C0F" → per-device `acpi_pci_link_add` in
namespace DFS order; `_STA` via acpi_bus_get_status (AE_NOT_FOUND ⇒
0xF default; `!present` skips the device); get_possible (_PRS,
debug-only, nothing observable); get_current (acpi_strict=0 at boot:
walk `_CRS` + check_current take the FIRST non-blank
IRQ/ExtIRQ `interrupts[0]`; **result ignored** — the print happens
unconditionally, a failed walk still prints IRQ 0); the
"configured for IRQ %d" pr_info (name = acpi_device_bid — NameSeg
with trailing `_` trimmed); "disabled" iff `!status.enabled`;
finally `acpi_evaluate_object("_DIS")` — the LNK bodies perform the
REAL `BitOr(PRQx, 0x80, PRQx)` PIRQRC disable-bit config write.

## Firmware facts (decoded from the live DSDTs)

LNKA-H: `_STA`/`_CRS` are 0-arg Methods `Return (IQST (PRQx))` /
`Return (IQCR (PRQx))` — AML calls encode as NameString immediately
followed by the arg NameSeg. PRQA-H are 8-bit ByteAcc fields of
OperationRegion `PCI0.SF8_.PIRQ` (PCI_Config @ `_ADR` 0x001F0000 =
00:1f.0 offset 0x60 len 0xc; bit offsets 0,8,16,24,64,72,80,88
behind a 32-bit ReservedField). `IQST` = If(BitAnd(0x80,Arg0))
Return(9) else Return(11); `IQCR` = Name(PRR0, Buffer{ExtIRQ
template}) + CreateDWordField(PRR0,5,PRRI) + Store(BitAnd(Arg0,0x0f,
NULL),PRRI) + Return(PRR0). GSIA-H share `_HID` PNP0C0F with STATIC
`_CRS`/`_PRS` ExtIRQ buffers (16..23) and NO `_STA` (= 0xF ⇒ never
disabled). Field-block scope is `_SB_` (fields at `_SB_.PRQx`).

## Implementation

Pinned AML-evaluation subset (constants, Arg0, local Name Buffer/int,
CreateDWord/Word/ByteField, Store, BitAnd/BitOr with Target SuperName
(NULL `00` allowed), If, Return, method calls depth ≤ 2, NamedField
read/write) — region-name resolution follows the acpi_ns_lookup
scope-chain search, PCI_Config addressing mirrors
acpi_ev_pci_config_region_setup (`_ADR` + root `_BBN`-or-0,
cross-checked against MB36F_ROOT) and the field access runs through
the same CF8/CFC conf1 port ops as M-B.37-F, so every IRQ number and
every `_DIS` write is the live VM's own register state. Returned
Buffers materialize into the caller's frame. Descriptor decode =
`acpi_parse::resources::first_link_irq` (record-first +
validate-whole; mask→lowest bit; ExtIRQ interrupts[0]; blanks pass;
no IRQ ⇒ 0; malformed ⇒ fail loud). Out-of-model shapes ⇒ sentinel
`FERRINUX-PANIC-MODEL: interrupt-link window out of model` (B-38-1).

## Debug trail (fail-loud in action)

First draft failed the LNKA `_STA` leg. A host-side REPLICA of the
evaluator with per-Err-site line tracing
(`rust/acpi-parse/examples/eval38.rs`, dev tool, untracked) pinpointed
two bugs in one iteration each:

1. MultiNamePrefix handling did not skip the SegCount byte, so the
   PIRQ region NameSegs decoded misaligned by one and the region
   name never resolved.
2. `Return (Buffer)` handed back the CALLEE's buffer-slot index after
   the callee frame died — the caller's `_CRS` evaluated to an empty
   buffer (the replica printed `len 0`, the golden shape is
   `89 06 00 09 01 [irq] 79 00`).

A temporary stage instrument (`ferrinux.link38dbg`, mb37f-style)
first localized the failure to the `_STA` leg; both fixes verified on
the host replica before the kernel was rebuilt. Instrument removed
before landing.

## Verification

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`e92c9a7971210c0fa05a1a5b4e784bd0df3f79804e023fd2566e8047a0da7355`,
record `build-record-mb38f.json`; the 2048 golden is
`reference-defconfig-boot.log`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb38f-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb38f-flag-{...} | check_meminfo.py | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py [1]-[7] (NEW [7]: 16-line interrupt-link window, golden cut at "iommu: Default domain type:"; [6] replacement tail re-cut at the first link anchor)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py | DIFF-PASS ×4 |

Crate gates: acpi-parse 16 tests pass (4 new: link method bodies
retained verbatim, PIRQ region + PRQx geometry, GSI `_CRS`/`_PRS`
first-IRQ across all four fixtures, first_link_irq semantics incl.
fail-loud legs), lib clippy clean. Kernel clippy at the 8-warning
baseline, x86_64-unknown-none check clean, workspace green (75
suites, 0 FAILED). `logs/` holds the eight boot logs; `cmp-*.txt`
the 20 checker reports.
