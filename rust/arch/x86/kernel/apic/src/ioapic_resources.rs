//! IOAPIC resource setup + insertion
//! (arch/x86/kernel/apic/io_apic.c:2498-2602):
//! `ioapic_setup_resources`, the `io_apic_init_mappings`
//! start/end fill, and `ioapic_insert_resources`.
//!
//! Recorded absences: `memblock_alloc_or_panic` (the
//! caller supplies capacity — fixed at 8 IOAPICs),
//! `ioapic_phys` discovery (the caller supplies the
//! `mpc_ioapic_addr` list), and `io_apic_set_fixmap`.

use resource::{ResourceTree, Rid, IORESOURCE_BUSY, IORESOURCE_MEM, IORES_DESC_NONE, NIL};

pub const IOAPIC_RESOURCE_NAME_SIZE: usize = 11;
pub const MAX_IOAPICS_RES: usize = 8;

/// One `ioapic_resources[i]` entry (io_apic.c:2498).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoApicRes {
    pub name: [u8; IOAPIC_RESOURCE_NAME_SIZE],
    pub start: u64,
    pub end: u64,
    pub flags: u64,
}

/// `ioapic_setup_resources()` (io_apic.c:2500-2530):
/// allocate `nr_ioapics` entries named `IOAPIC %u`,
/// flags MEM|BUSY. `None` when there are no IOAPICs.
pub fn ioapic_setup_resources(nr_ioapics: usize) -> Option<[Option<IoApicRes>; MAX_IOAPICS_RES]> {
    if nr_ioapics == 0 {
        return None;
    }
    let mut res: [Option<IoApicRes>; MAX_IOAPICS_RES] = [None; MAX_IOAPICS_RES];
    for (i, entry) in res.iter_mut().take(nr_ioapics.min(MAX_IOAPICS_RES)).enumerate() {
        let mut name = [0u8; IOAPIC_RESOURCE_NAME_SIZE];
        format_name(i, &mut name);
        *entry = Some(IoApicRes {
            name,
            start: 0,
            end: 0,
            flags: IORESOURCE_MEM | IORESOURCE_BUSY,
        });
    }
    Some(res)
}

fn format_name(i: usize, out: &mut [u8; IOAPIC_RESOURCE_NAME_SIZE]) {
    let mut n = 0;
    for &b in b"IOAPIC " {
        out[n] = b;
        n += 1;
    }
    let mut digits = [0u8; 4];
    let mut dn = 0;
    let mut v = i;
    loop {
        digits[dn] = b'0' + (v % 10) as u8;
        dn += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    for d in digits[..dn].iter().rev() {
        out[n] = *d;
        n += 1;
    }
}

/// The `io_apic_init_mappings` start/end fill: each
/// IOAPIC window is 4 KiB at `mpc_ioapic_addr(i)`.
pub fn ioapic_fill_windows(
    res: &mut [Option<IoApicRes>; MAX_IOAPICS_RES],
    addrs: &[u64],
) {
    for (i, addr) in addrs.iter().enumerate() {
        if let Some(r) = &mut res[i] {
            r.start = *addr;
            r.end = addr.wrapping_add(0xfff);
        }
    }
}

/// `ioapic_insert_resources()` (io_apic.c:2587-2602):
/// insert each entry into `iomem_resource`. Returns the
/// number of failed inserts (the C ignores `insert_resource`
/// returns; the count is observable state here).
pub fn ioapic_insert_resources(
    tree: &mut ResourceTree,
    iomem_root: Rid,
    res: &[Option<IoApicRes>; MAX_IOAPICS_RES],
) -> usize {
    let mut failed = 0;
    for entry in res.iter().flatten() {
        // The C name is a NUL-terminated "IOAPIC %u" string.
        let n = entry
            .name
            .iter()
            .rposition(|&b| b != 0)
            .map_or(0, |i| i + 1);
        let rid = tree.new_resource(entry.start, entry.end, &entry.name[..n], entry.flags, IORES_DESC_NONE);
        if rid == NIL || tree.insert_resource(iomem_root, rid) != 0 {
            if rid != NIL {
                tree.free_resource(rid);
            }
            failed += 1;
        }
    }
    failed
}
