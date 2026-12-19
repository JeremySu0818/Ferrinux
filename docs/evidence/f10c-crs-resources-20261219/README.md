# F.10c — `_CRS` → `struct resource` conversion, platform-device attachment, real tree claims (golden L259 re-earned)

Date: 2026-12-19. Unit: F.10c (inventory 08 F.10); closes the
"pdevinfo .res resource ATTACHMENT (device created resource-less)"
delta RECORDED UNMODELED by F.10b
(`docs/evidence/f10b-button-input-20261219/README.md`). Replaces
the ad-hoc busy-seed model of the leg-1 claim and the resource-less
platform devices of F.10b.

## Key derivations

- **The LARGE descriptor 0x82 is GenericRegister, NOT an EndTag**
  (`drivers/acpi/acpica/aclocal.h:1126-1137`; EndTag is the SMALL
  0x78/0x79). The frozen F.10a-era `walk_pnp_crs` convention that
  stopped at 0x82 is deliberately NOT reproduced in the new
  converter; the `resources_devres.rs` out-of-model-shape cell pins
  the 0x82 leg (fail-loud, like 0x81-0x85/0x89/0x8B/0x8C+ — every
  shape absent from the fixture family).
- **Expected per-device resource tables decoded INDEPENDENTLY of
  the Rust converter**: `decode_crs_independent.py` (this dir) is a
  standalone Python decode of the fixture `_CRS` hex dumps for all
  five resource-bearing namespace devices (PCI0/FWCF/RTC_/HPET/
  PCI0-DRAC) at all four fixture sizes; its tables were pinned in
  the host cells BEFORE the Rust converter was run against them —
  the agreement is a differential check, not a self-confirmation.
- **The `_CRS` wire layouts** pinned to `drivers/acpi/acpica/
  amlresrc.h` (small IO: `min16/max16/alignment/address_length`,
  small bits; `address_length==0`⇒16-bit; large address
  `{rtype,flags,specific,gran,min,max,trans,len}` with
  1/2/4-wide fields for 0x87/0x88/0x8A; Memory32Fixed 0x86) and
  the live fixture dumps; small-IO bounds come from
  `min + address_length - 1` (`acpi_dev_get_ioresource`,
  resource.c:141-163), NOT from the max field.
- **Flag model** per `acpi_decode_space` (resource.c:184-330):
  producer bit0→`IORESOURCE_WINDOW`, translation-offset leg,
  granularity==0xfff⇒`IORESOURCE_IO_DECODE_10`, caching==3⇒
  `IORESOURCE_PREFETCH`, write_protect⇒`IORESOURCE_MEM_WRITEABLE`,
  sparse bit5⇒`IORESOURCE_IO_SPARSE`, `ACPI_IO_ADDRESS`⇒IO else
  MEM|BUS type; `__request_region` derives child flags from the
  PARENT type (IO|BUSY under ioport_root, MEM|BUSY under
  iomem_root — no IO_16BIT inheritance; the first-boot-shape
  failure in the endstate gate corrected the cells to match).
- **Tree endstate gate bounds derived from the LIVE e820 map**
  per boot: mem_lo = the first address after the below-4G
  System RAM footprint plus its contiguous reserved tail (where
  e820 goes to a GAP — equals min(configured, 2G) for this
  family; the first matrix run caught the naive RAM-total sum
  being wrong at 256/512/2048 MiB), q_lo = 4G + above-4G RAM,
  32 GiB PCI0 quad window — not hardcoded per-size constants,
  so the gate stays honest if the fixture memory model changes.
- **`register_gsi` leg** added to `IrqOverridePolicy` (≙
  `acpi_register_gsi` x86): ISA gsids <16 identity (the fixture
  family only emits those); gsi≥16 FAIL-LOUD (panic sentinel /
  host-test panic) — no fabricated routing.
- **`MAX_DEV_RES = 8`** ≙ `platform_device_alloc`'s kzalloc of
  `num` resources (-ENOMEM leg); BUS/IRQ entries are COUNTED into
  `pdev->resource[]` (upstream `num_res` counts all) but never
  tree-inserted (`platform_device_add` routes only IO/MEM by
  `resource_type`).

## What landed

- `rust/drivers/acpi/acpi-parse/src/resources.rs`: the generic
  converter `acpi_dev_resources` (≙
  `__acpi_dev_get_resources` + the `acpi_dev_process_resource`
  table: memory/io/address_space/interrupt legs; DISABLED
  mem/io/address DROPPED vs DISABLED IRQs kept+COUNTED via
  `irqresource_disabled`; per-mask-bit IRQs through the valid_IRQ
  → override → `register_gsi` chain) + `adjust_resources`
  (acpi_platform.c:74-110 crossing-union) + `DevRes`/`DevResList`
  (+ trait `register_gsi` leg). The superseded
  `probe_fixture_crs_bytes` byte-probe was DELETED.
- `rust/kernel/resource/src/lib.rs`: the PnP IRQ/mem/io subtype
  constants (`include/linux/ioport.h:77-118`).
- `rust/drivers/base`: `platform_device_register`'s REAL resource
  loop (`platform.c:806-826`): name=dev_name fill, iomem/ioport
  root routing by resource_type, `insert_resource` against the
  LIVE tree (incl. the kernel/resource.c:925-1017 conf1
  ABSORPTION — the [0xCF8-0xCFF] window adopting the busy
  "PCI conf1" claim as a child), the :835-841 unwind + -EBUSY,
  capacity -ENOMEM; `DeviceRec.nres`/`.res` (`PlatResRec` stores
  with `tree_rid` links, `PlatResDesc` inputs).
- Payload (main.rs mb42f): the default-enumeration loop converts
  each DEVICE-type object's `_CRS` through the real chain
  (nwarn/adjust-merge/capacity sentinels) and registers the
  platform device WITH resources; leg 1
  (`acpi_scan_claim_resources`, scan.c:2703-2759) runs the SAME
  converter + the real `__request_region` against the LIVE iomem
  root with the :2743 `r->flags &= ~IORESOURCE_BUSY` clear — the
  golden L259 "acpi PNP0C01:00: Reserved [mem
  0xb0000000-0xbfffffff]" now prints from a genuine claim (the
  busy-seed model with PCI0/IOAPIC/HPET ad-hoc seeds is DELETED;
  an IOAPIC-collision sentinel guards the DRAC vs IOAPIC windows
  and keeps the `Mb42fIoapic.addr` live read); and a full
  tree-endstate gate runs after the window: ioport/iomem censuses
  (start-sorted), nesting, names, flags, conf1 absorption,
  `events()==0`.

## Fixture tree endstate (pinned in both host cells and the gate)

- ioport root: 3 PCI0 children — `[0x0000-0x0CF7]` IO|WINDOW
  (nests RTC `PNP0B00:00` [0x70-0x77] and
  FWCFG `QEMU0002:00` [0x510-0x51B], both IO|IO_16BIT);
  `[0xCF8-0xCFF]` IO|IO_16BIT (absorbs busy "PCI conf1" IO|BUSY
  as CHILD); `[0x0D00-0xFFFF]` IO|WINDOW, empty.
- iomem root: 4 PCI0 quad windows MEM|WRITEABLE|WINDOW + DRAC
  claim `PNP0C01:00` plain MEM (BUSY cleared per :2743) + HPET
  `PNP0103:00` plain MEM — both OUTSIDE the PCI windows at root
  level.

## Verification

- Host tests: `acpi-parse/tests/resources_devres.rs` 4 cells
  (per-mib expected tables for the 5 namespace devices — the
  independent decode; adjust-noop; out-of-model shapes incl. the
  0x82 leg; disabled-IRQ counted leg) + `drivers-base/tests/
  platform_res_tests.rs` 4 cells (fixture endstate incl.
  absorption + DeviceRec stores; -EBUSY partial-overlap rollback
  with full unwind — no residue; resource-less device unchanged;
  MAX_DEV_RES capacity ENOMEM). Workspace `cargo test
  --workspace --release`: 147 results, 0 failed. The devcore/
  button call-sites were updated for the new register signature.
- Clippy: touched crates (acpi-parse, resource, drivers-base,
  pnp, acpi-button, input) lib + `--all-targets` 0 warnings;
  payload clippy EXACTLY the 8 baseline sites; fmt clean on all
  touched crates.
- Build: `build-record-f10c.json` (xtask), image
  `bfe03888870cb75db35598669dc790f94ea27f30b65f66aeef1f0b910e316a58`.
- Boot matrix **f10c** (first run): FAILED at 256/512/2048 — the
  tree-endstate gate's expected `mem_lo` used the naive
  below-4G-RAM TOTAL, which is wrong whenever the RAM footprint +
  contiguous reserved tail is not simply min(configured, 2G); the
  4096 boots passed only because the 2G cap happened to coincide.
  Evidence preserved in `failed-matrix-20261219/` (attempts ledger,
  the three panic logs, NOTE.md, the first-attempt build record).
- **Fix (same day)**: `mem_lo` is now derived as the e820 GAP walk
  — end of the last below-4G System RAM entry plus its contiguous
  reserved tail = the first gap address (matches
  min(configured, 2G) for the family but is honest for any map);
  `q_lo = 4G + above-4G RAM sum` unchanged. Fixed image
  `fa7ac2fbfb1b1a5f459b5ab4bcaad886318a2967867937aa587e0c9fd242db42`.
- Boot matrix **f10c2** (fixed image):
  `MATRIX f10c2 pass=16 fail=4 (of 20)` — all four failures are the
  flag2048 boot exhausting its 5 retries in the documented
  `tsc era pit-fail` host-preemption flake class (raw attempt logs
  under `matrix-f10c2/logs/attempts/`, ledger
  `matrix-f10c2/attempts.txt`: the other 7 boots all reached-model
  in 1-2 attempts, every non-flag2048 comparator rc=0 incl.
  reg2048). The full-matrix 20/20 verdict for this image family is
  carried by the **f11a1** run (F.11a image, same gate):
  `MATRIX f11a1 pass=20 fail=0 (of 20)` — see
  `docs/evidence/f11a-serial-8250-20261219/matrix-f11a1*`.

## Honest status

FUNCTIONAL for the modeled slice: resource tables now exist as
real per-device objects with upstream flag semantics, are attached
to real platform devices, and are claimed in the LIVE
iomem/ioport trees by real `insert_resource`/`__request_region`
walks whose endstate is asserted independently of the boot log;
L259 is a byproduct of a genuine claim. RECORDED UNMODELED
(inventory 08 F.10c): the e820 System-RAM/ACPI `request_resource`
inserts and `ioapic_insert_resources` (a CLAIM-COLLISION sentinel
guards DRAC vs IOAPIC — the DRAC success holds either way: the
device region is non-busy and MMCONFIG insertion is late_initcall);
the "%pR expanded due to overlap" dev_info renderer (merge>0
sentinel); the "failed to claim resource %d" dev_err renderer (no
fixture leg); IO claims ≥ 0x100 (`ioport_resource` child beyond
the fixture windows); and the fixture-absent descriptor decoders
(fail-loud).
