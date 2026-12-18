# M-B.37-F evidence — the PCI host-bridge / bus-0 enumeration window (2026-12-18)

Golden lines **L197-L216** (verified byte-identical across all four
goldens; the 2048 golden rendering):

```
pci 0000:00:00.0: [8086:29c0] type 00 class 0x060000 conventional PCI endpoint
pci 0000:00:01.0: [1234:1111] type 00 class 0x030000 conventional PCI endpoint
pci 0000:00:01.0: BAR 0 [mem 0xfd000000-0xfdffffff pref]
pci 0000:00:01.0: BAR 2 [mem 0xfebd4000-0xfebd4fff]
pci 0000:00:01.0: ROM [mem 0xfebc0000-0xfebcffff pref]
pci 0000:00:01.0: Video device with shadowed ROM at [mem 0x000c0000-0x000dffff]
pci 0000:00:02.0: [8086:10d3] type 00 class 0x020000 PCIe Root Complex Integrated Endpoint
pci 0000:00:02.0: BAR 0 [mem 0xfeb80000-0xfeb9ffff]
pci 0000:00:02.0: BAR 1 [mem 0xfeba0000-0xfebbffff]
pci 0000:00:02.0: BAR 2 [io  0xc040-0xc05f]
pci 0000:00:02.0: BAR 3 [mem 0xfebd0000-0xfebd3fff]
pci 0000:00:02.0: ROM [mem 0xfeb40000-0xfeb7ffff pref]
pci 0000:00:02.0: enabling Extended Tags
pci 0000:00:1f.0: [8086:2918] type 00 class 0x060100 conventional PCI endpoint
pci 0000:00:1f.0: quirk: [io  0x0600-0x067f] claimed by ICH6 ACPI/GPIO/TCO
pci 0000:00:1f.2: [8086:2922] type 00 class 0x010601 conventional PCI endpoint
pci 0000:00:1f.2: BAR 4 [io  0xc060-0xc07f]
pci 0000:00:1f.2: BAR 5 [mem 0xfebd5000-0xfebd5fff]
pci 0000:00:1f.3: [8086:2930] type 00 class 0x0c0500 conventional PCI endpoint
pci 0000:00:1f.3: BAR 4 [io  0x0700-0x073f]
```

Every field above is the result of **REAL conf1 config-space traffic
against the live VM**: the payload drives the exact
`arch/x86/pci/direct.c pci_conf1_read/pci_conf1_write` port sequence
(CF8 entry `0x80000000 | bus<<16 | devfn<<8 | reg&~3` —
`PCI_CONF1_ADDRESS` direct.c:18-19 — plus the size-exact CFC+lane
access), performs the baseline's BAR sizing writes
(read orig → write mask → read size → restore, with the
`PCI_COMMAND` decode-disable window), and prints exactly what the
baseline algorithm derived. No device table, no golden constants:
change the VM's devices/BARs and the window changes.

## Producers (payload `mb37f_pci_enumeration_window()`, flag-gated, after mb36f)

Full derivations in `docs/design/boot-mid-window-slice.md` §18; the
frozen-tree mirror sites are `drivers/pci/probe.c`
(`pci_scan_slot`/`next_fn`, `pci_bus_generic_read_dev_vendor_id`
:2575, `pci_scan_device`, `pci_setup_device` :2094 device line,
`__pci_read_base`/`pci_read_bases` :200-373, `decode_bar` :117,
`pci_size` :150, `pci_device_add` :2732 →
`pci_configure_extended_tags` :2279 + `pci_fixup_device(
pci_fixup_header)` :2752), `drivers/pci/pci.c::pci_find_capability`
+ `drivers/pci/pci.h::PCI_FIND_NEXT_CAP` (TTL 48),
`drivers/pci/quirks.c::quirk_io_region`/`ich6_lpc_acpi_gpio`/
`ich7_lpc_generic_decode`/`quirk_ich7_lpc`,
`arch/x86/pci/fixup.c::pci_fixup_video` and
`drivers/pci/pci.c::pci_resource_name`.

* **Scan order/presence**: slots 0..31, `next_fn` multifunction rule
  (fn0 header-type MFD bit; fn>0 forced), fn0 absent ends the slot
  (`hypervisor_isolated_pci_functions` false on x86); present =
  dword 0 ∉ {0xffffffff, 0, 0xffff, 0xffff0000}; the RRS vendor
  0x0001 timeout leg is a sentinel. (Debug capture: this VM's slot
  31 behaves exactly as expected — f8 present MFD, f9 absent,
  fa/fb present — the walk found precisely the golden's 6 functions.)
* **Device lines**: `[%04x:%04x] type %02x class %#08x %s`
  (vendor/device from the presence dword, hdr_type byte & 0x7f,
  class dword >> 8); the type string needs the PCIe capability walk
  (`set_pcie_port_type` runs BEFORE the print) — 00:02.0 resolves
  to cap 0x10, flags>>4 = 9 → "PCIe Root Complex Integrated
  Endpoint", the other five conventional endpoints.
* **BAR/ROM lines**: `pci_read_bases` (decode disable around the
  sizing loop, mask `~0` for BARs / `0xFFFF0000` for ROM, each write
  restored) then `__pci_read_base` (possible-error zeroing,
  `decode_bar` flags: bit0 IO / bit3 PREFETCH / type 0b10 MEM64;
  sizing masks `0xfffc` IO (`IO_SPACE_LIMIT 0xffff`) / `0xfffffff0`
  mem / `0xffff0000` ROM; `pci_size`; `%s %pR` = "BAR n"/"ROM" +
  the mb36f %pR printer + suffixes " 64bit"/" pref"). Upper halves
  consumed only when the lower half SURVIVES with MEM_64 (the
  baseline's return reads res->flags AFTER the fail-leg clear).
* **L209 "enabling Extended Tags"**: `pci_is_pcie` (cap walk) AND
  DevCap `EXT_TAG` (bit 5) AND `!host->no_ext_tags` (quirk set is
  AMD/Samsung legs; 8086:29c0 matches none) AND DevCtl bit 8 clear
  — then the payload PRINTS and WRITES DevCtl|0x0100 like the
  baseline (`pcie_capability_set_word`).
* **L199/L200 (video)**: `pci_fixup_video` — class-match leg
  (`dev->class >> 8 == PCI_CLASS_DISPLAY_VGA 0x0300`), the
  `vga_default_device()` disjunct is NULL at this boot stage on this
  VM (vgaarb not yet registered — the golden prints the line), then
  the PCI_COMMAND IO|MEM leg (SeaBIOS left MEMORY decode on), the
  `pci_disable_rom` config side-effect (ROM BAR enable bit cleared
  read-modify-write) and the fixed shadow-range print
  (`[mem 0x000c0000-0x000dffff]`).
* **L210 (ICH quirk)**: device 8086:2918 ∈ the `quirk_ich7_lpc` id
  set → `ich6_lpc_acpi_gpio`: config byte 0x44 bit 0x80 (ICH6_ACPI_EN)
  → `quirk_io_region(0x40 ICH_PMBASE, 128, "ICH6 ACPI/GPIO/TCO")`:
  config WORD, `&= ~(size-1)`, zero→silent, then
  `pci_claim_resource` must find a containing root IO window parent
  (the M-B.36-F merged `_CRS` windows) else the baseline's "can't
  claim" drift → sentinel. The 0x4c GPIO enable bit is 0 on this VM
  (no "ICH6 GPIO" line) and the four generic-decode dwords' enable
  bits (0x84/0x88/0x8c/0x90 bit 0) are 0 (no "PIO at" lines) — all
  four read live, none hardcoded.

Boundary **B-37-1** (fail loud, never taken on the golden path): the
`pci=` family + `acpi=`/`noacpi`/`noapic` tokens (mb35/mb36 gates
cover them); RRS vendor 0x0001 (timeout leg); any non-normal header
on bus 0 (bridge-window prints + child-bus scan); class 0x060400 on
a normal header (the "ignoring class" discard leg); `pci_size`
failure (the FW_BUG "invalid; can't size" print); a MEM_64 BAR at
index 5 (the baseline's stdbars[6] over-read); a quirk_io_region
region without a root-window parent (the "can't claim" print).

Boundary **B-37-2** (documented, NOT drift): the observable window
is COMPLETE (no deferred lines inside L197-L216). What remains
shadowed is BEHIND the window: the real `struct pci_dev`/`pci_bus`
object lifecycle, the resource-tree insertion + later allocation
pass (`pci_assign_unassigned_root_bus_resources`), the
`pci_init_capabilities` legs (MSI/MSI-X/AER/DPC — observable on
this VM only through later windows), and the vgaarb subsystem whose
absence the `vga_default_device() == NULL` leg documents. Classification
therefore **PARTIAL MODEL**, not INTEGRATED.

## Debug trail (fail-loud in action)

The FIRST draft encoded the CF8 entry as `devfn << 11` instead of
the baseline's `devfn << 8` (direct.c:18-19) — on the wire this
aliases device N to device 8N, so only slot 0 answered and the
window collapsed to one line. Caught by a TEMP `ferrinux.pci37dbg`
re-probe instrument (the walk's very first "is slot 1 alive?"
probe printed `ffffffff` BEFORE any writes, isolating it from the
BAR-sizing theory in one boot) + the window diff; fixed to
`(devfn as u32) << 8`, instrument removed, re-verified. The bug
note lives as a code comment at `conf1_entry`.

## Verification

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`ce4c18d60e47210daf404834b59585555a2df3ae5a0a09dd44b5100c6df94aec`,
record `build-record-mb37f.json`; the 2048 golden is
`reference-defconfig-boot.log`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb37f-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb37f-flag-{...} | check_meminfo.py | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py [1]-[6] (NEW [6]: 20-line enumeration window; [5] replacement tail now cut at the first device-line anchor)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py | DIFF-PASS ×4 |

Gates: workspace green (75 suites, 0 FAILED), kernel clippy at the
8-warning baseline, x86_64-unknown-none check clean. Unlike [5]'s
resource lines (which vary with VM memory), the [6] window is
byte-identical across the four goldens by nature — SeaBIOS pins the
device BARs in fixed low regions — so the functional proof here is
the byte-exact derivation from live config traffic itself (the same
port sequence the reference kernel used, witnessed by the golden's
own "PCI: Using configuration type 1 for base access"). `logs/`
holds the eight boot logs; `cmp-*.txt` the 20 checker reports.
