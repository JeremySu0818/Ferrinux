# IOAPIC resources

Unit id `ioapic-res`. Image `fcb79129…`
(`dist/build-record-ioapic-res.json`).

## What landed

`arch/x86/kernel/apic/ioapic_resources.rs`
(io_apic.c:2500-2602): `ioapic_setup_resources`
(`IOAPIC %u` naming), the 4 KiB window fill, and
`ioapic_insert_resources` over the live tree.

## Verification

- Host cells (`apic/tests/ioapic_resources.rs`, 2/2):
  names/flags, window fill + insert.
- Matrix: `ioapic-res pass=20 fail=0 (of 20)`; workspace
  tests green; `apic` clippy-clean.

## Recorded absences

`memblock_alloc_or_panic` (fixed capacity), 
`mpc_ioapic_addr` discovery (caller-supplied),
`io_apic_set_fixmap`.
