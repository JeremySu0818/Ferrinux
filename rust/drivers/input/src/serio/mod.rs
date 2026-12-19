//! `drivers/input/serio/` — the F.11c slice: the v7.3.9 thin serio
//! core (`serio.c`), the PS/2 command engine (`libps2.c`) and the
//! i8042 controller driver (`i8042.c` + the ACPI/PNP IO layer's
//! pinned 0x60/0x64 + irq 1/12 resources).
//!
//! Design and the pinned QEMU 11.1.4 behavioral contract:
//! docs/design/f11c-i8042-serio.md + docs/evidence/f11c-qemu-
//! contract-20261219/.

pub mod bus;
pub mod i8042;
pub mod i8042_pnp;
pub mod libps2;
