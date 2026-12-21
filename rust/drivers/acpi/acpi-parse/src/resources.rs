//! ResourceTemplate descriptor decode (Resource MANifest buffer walk).
//!
//! Mirrors the baseline consumer chain for host-bridge `_CRS`:
//! `acpi_walk_resources` (rsxface) + the AML descriptor layouts the
//! QEMU 11.1.4 AmlBuilder emits and `acpi_dev_get_resources`
//! (drivers/... acpi_dev_resource_* path) converts into struct
//! resource. Descriptor headers:
//!
//! - small items: byte0 = (type << 3) | data_len (type 0x08 = Word
//!   Address Space via 0x47 = 0b01000_111 with len 7: 0x47, dec,
//!   min16, max16, alignment8, length8 — QEMU aml_io writer);
//! - large items: byte0 = type | 0x80, byte1..2 = data length LE16.
//!   WordAddressSpace 0x88: {usage_type, flags, type_specific,
//!   gran16, min16, max16, trans16, len16} (QEMU aml_word_as_desc);
//!   DWord 0x87 (32-bit fields, QEMU aml_dword_as_desc, len 23);
//!   QWord 0x8A (64-bit fields, len 43);
//! - Memory32Fixed 0x86 {flags, base32, len32};
//! - EndTag 0x78/0x79 {len} (+ optional PID — QEMU writes 0x79 0x00).
//!
//! Address-space `type` byte (QEMU AmlResourceType / spec):
//! 0 = Memory, 1 = IO (legacy word/dword space), 2 = Bus.

use super::{le16, le32, le64, AcpiErr, AcpiResult};
use resource::{
    IORESOURCE_BUS, IORESOURCE_DISABLED, IORESOURCE_IO, IORESOURCE_IO_16BIT_ADDR,
    IORESOURCE_IO_SPARSE, IORESOURCE_IRQ, IORESOURCE_IRQ_HIGHEDGE, IORESOURCE_IRQ_HIGHLEVEL,
    IORESOURCE_IRQ_LOWEDGE, IORESOURCE_IRQ_LOWLEVEL, IORESOURCE_IRQ_SHAREABLE,
    IORESOURCE_IRQ_WAKECAPABLE, IORESOURCE_MEM, IORESOURCE_MEM_WRITEABLE, IORESOURCE_PREFETCH,
    IORESOURCE_TYPE_BITS, IORESOURCE_UNSET, IORESOURCE_WINDOW,
};

/// Address-space type (QEMU aml_as_desc_header first byte / spec
/// ResourceType field: 0 Memory 1 IO 2 Bus).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ResType {
    Memory,
    Io,
    Bus,
}

/// A decoded descriptor (window bounds normalized: [min, min+len-1];
/// `max` retained for diagnostics — the baseline consumer uses min+len).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ResDesc {
    pub kind: ResType,
    pub min: u64,
    pub len: u64,
    /// Producer vs consumer flag (WordSpace info bit0; io flag byte
    /// bit0=1 means "consumer" is NOT how QEMU writes it — this bit is
    /// recorded verbatim from info.flags bit0 for consumers needing it).
    pub consumer: bool,
    /// 64-bit-capable address leg (QWord): consumer-side MEM64 flag.
    pub wide: bool,
    // Memory window cacheable/prefetch hint not modeled in this slice
    // (not needed by the M-B.36-F consumers; descriptors carrying
    // unmodeled flags are still decoded, never dropped).
}

/// Decode a full ResourceTemplate payload (the buffer data bytes).
/// Stops at EndTag; fails loud on truncation/unknown descriptors
/// (baseline: acpi_walk_resources AE_AML_* on malformed lists).
pub fn walk_resources(data: &[u8]) -> AcpiResult<ResList> {
    let mut out = ResList::new();
    let mut i = 0usize;
    loop {
        if i >= data.len() {
            // No EndTag reached (acpi_walk_resources: AE_AML_NO_RESOURCE_END_TAG
            // family — fail loud here).
            return Err(AcpiErr::AmlTruncated);
        }
        let b0 = data[i];
        if b0 & 0x80 == 0 {
            // Small item: type = b0>>3, data bytes = b0 & 7.
            let small_type = b0 >> 3;
            let dlen = (b0 & 7) as usize;
            if i + 1 + dlen > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            if small_type == 0x0F {
                // EndTag (0x78 / QEMU's 0x79 form): baseline
                // acpi_walk_resources stops here and requires it to
                // be last (AE_AML_NO_RESOURCE_END_TAG otherwise).
                if i + 1 + dlen != data.len() {
                    return Err(AcpiErr::AmlPackageLimit);
                }
                return Ok(out);
            }
            match b0 {
                0x47 => {
                    // Word Address Space (IO): info, min16, max16, aln, len
                    let min = le16(data, i + 2)? as u64;
                    let len = data[i + 7] as u64;
                    out.push(ResDesc {
                        kind: ResType::Io,
                        min,
                        len,
                        consumer: data[i + 1] & 1 == 0,
                        wide: false,
                    })?;
                }
                0x22 => {
                    // IRQ2 (2-byte mask) — recorded as an Io-classified
                    // pin resource? NO: the baseline maps it to
                    // IORESOURCE_IRQ. This slice's consumers never see
                    // one in host-bridge _CRS; reject loudly instead of
                    // misclassifying.
                    return Err(AcpiErr::AmlBadOpcode(0x22));
                }
                _ => {
                    let _ = small_type;
                    return Err(AcpiErr::AmlBadOpcode(b0 as u16));
                }
            }
            i += 1 + dlen; // small format: 1 header byte + dlen data
        } else {
            // Large item.
            if i + 3 > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            let dlen = le16(data, i + 1)? as usize;
            if i + 3 + dlen > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            match b0 {
                0x86 => {
                    // Memory32Fixed: flags, base32, len32 (8 bytes).
                    if dlen < 8 {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let base = le32(data, i + 4)? as u64;
                    let len = le32(data, i + 8)? as u64;
                    out.push(ResDesc {
                        kind: ResType::Memory,
                        min: base,
                        len,
                        consumer: data[i + 3] & 1 == 1,
                        wide: false,
                    })?;
                }
                0x87 | 0x88 | 0x8A => {
                    // Word/DWord/QWord Address Space:
                    // {type, flags, type_specific, gran, min, max,
                    //  trans, len} with w = 2/4/8.
                    if dlen < 6 {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let w = if b0 == 0x88 {
                        2
                    } else if b0 == 0x87 {
                        4
                    } else {
                        8
                    };
                    let need = 6usize + 5 * w;
                    if dlen + 3 < need {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let rtype = data[i + 3];
                    let info = data[i + 4];
                    let j = i + 6; // skip gran at i+6? layout: i+3 type, i+4 flags, i+5 tsf, i+6.. gran
                    let gran_off = j;
                    let min_off = gran_off + w;
                    let len_off = min_off + 3 * w;
                    let rd = |off: usize| -> AcpiResult<u64> {
                        Ok(match w {
                            2 => le16(data, off)? as u64,
                            4 => le32(data, off)? as u64,
                            _ => {
                                let mut a = [0u8; 8];
                                a.copy_from_slice(&data[off..off + 8]);
                                u64::from_le_bytes(a)
                            }
                        })
                    };
                    let _ = rd(gran_off)?; // granularity (recorded, unused here)
                    let min = rd(min_off)?;
                    let len = rd(len_off)?;
                    let kind = match rtype {
                        0 => ResType::Memory,
                        1 => ResType::Io,
                        2 => ResType::Bus,
                        _ => return Err(AcpiErr::AmlBadOpcode(b0 as u16)),
                    };
                    out.push(ResDesc {
                        kind,
                        min,
                        len,
                        consumer: info & 1 == 1,
                        wide: b0 == 0x8A,
                    })?;
                }
                _ => return Err(AcpiErr::AmlBadOpcode(b0 as u16)),
            }
            i += 3 + dlen;
        }
    }
}

/// First active IRQ over a ResourceTemplate buffer — the
/// `acpi_pci_link_check_current` (drivers/acpi/pci_link.c) consumer of
/// an `acpi_walk_resources` walk, mirrored: START/END_DEPENDENT and
/// every other non-IRQ descriptor pass (the callback's AE_OK arms),
/// blank (count==0 / mask==0) IRQ descriptors pass, the FIRST
/// descriptor with a non-empty IRQ list wins (AE_CTRL_TERMINATE);
/// EndTag terminates with 0 (the baseline leaves *irq=0 → the caller
/// still prints "for IRQ 0"). EndTag must terminate the buffer;
/// malformed/unknown-length descriptors fail loud.
pub fn first_link_irq(data: &[u8]) -> AcpiResult<u32> {
    // The baseline decodes the ENTIRE descriptor list
    // (acpi_rs_create_resource_list) before acpi_walk_resources runs
    // the callback, so a malformed buffer fails even when an IRQ
    // descriptor preceded the defect: record the first IRQ and
    // terminate only at a valid trailing EndTag.
    let mut first: Option<u32> = None;
    let mut i = 0usize;
    loop {
        if i >= data.len() {
            // No EndTag (acpi_walk_resources AE_AML_NO_RESOURCE_END_TAG
            // family — fail loud here, same posture as walk_resources).
            return Err(AcpiErr::AmlTruncated);
        }
        let b0 = data[i];
        if b0 & 0x80 == 0 {
            // Small item: type = b0>>3, data bytes = b0 & 7.
            let small_type = b0 >> 3;
            let dlen = (b0 & 7) as usize;
            if i + 1 + dlen > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            if small_type == 0x0F {
                // EndTag: stops the walk; must be last.
                if i + 1 + dlen != data.len() {
                    return Err(AcpiErr::AmlPackageLimit);
                }
                return Ok(first.unwrap_or(0));
            }
            if small_type == 0x04 {
                // Interrupt Mask descriptor (ACPI_RESOURCE_NAME_IRQ):
                // u16 irq_mask at +1 (+ optional flags). ACPICA's
                // bitmask conversion fills interrupts[] from bit 0
                // upward → interrupts[0] = lowest set bit.
                if dlen < 2 {
                    return Err(AcpiErr::AmlTruncated);
                }
                let mask = le16(data, i + 1)?;
                if mask != 0 {
                    first = first.or(Some(mask.trailing_zeros()));
                }
                // "Blank _CRS IRQ resource" → AE_OK continue.
            }
            // START_DEPENDENT / END_DEPENDENT / small address space /
            // DMA etc.: default arm → AE_OK continue.
            i += 1 + dlen;
        } else {
            // Large item.
            if i + 3 > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            let dlen = le16(data, i + 1)? as usize;
            if i + 3 + dlen > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            if b0 == 0x89 {
                // Extended IRQ (AML_RESOURCE_EXTENDED_IRQ): the
                // aml_resource_extended_irq payload is flags(u8),
                // interrupt_count(u8), then u32×count interrupts
                // (amlresrc.h:261-269 — no reserved/link byte absent
                // an optional resource_source, size = 2 + 4n).
                if dlen < 2 {
                    return Err(AcpiErr::AmlTruncated);
                }
                let count = data[i + 4] as usize;
                if dlen < 2 + 4 * count {
                    // count overruns the descriptor: the baseline
                    // decode posture for this is undefined — fail loud
                    // rather than read across descriptor boundaries.
                    return Err(AcpiErr::AmlTruncated);
                }
                if count > 0 {
                    // interrupts[0] — the check_current leg.
                    first = first.or(Some(le32(data, i + 5)?));
                }
                // "Blank _CRS EXT IRQ resource" → AE_OK continue.
            } else if b0 == 0x82 {
                // Large EndTag form: stops the walk; must be last.
                if i + 3 + dlen != data.len() {
                    return Err(AcpiErr::AmlPackageLimit);
                }
                return Ok(first.unwrap_or(0));
            }
            i += 3 + dlen;
        }
    }
}

/// All possible IRQs over a `_PRS` ResourceTemplate buffer — the
/// `acpi_pci_link_check_possible` (pci_link.c:82-151) callback
/// mirrored onto the raw descriptor walk: START_DEPENDENT /
/// END_DEPENDENT / every other non-IRQ descriptor continue
/// (AE_OK arms); a blank (count==0 / mask==0) IRQ or ExtIRQ
/// descriptor continues ("Blank _PRS IRQ resource"); the FIRST
/// descriptor with a non-empty IRQ list fills `out` and TERMINATES
/// the walk (AE_CTRL_TERMINATE → walk success). Upstream fills
/// `link->irq.possible[i]` at the RAW index i with a
/// `continue`-on-zero (`"Invalid _PRS IRQ %d"`), so a zero
/// interrupts[i] entry (only reachable as bit 0 of a small mask —
/// acpi_rs_decode_bitmask stores the bit index, rsutils.c:28-47)
/// leaves a HOLE in possible[] while possible_count counts only
/// non-zero entries; preserved verbatim. Cap = out.len()
/// (ACPI_PCI_LINK_MAX_POSSIBLE). EndTag stops with the count so
/// far; malformed buffers fail loud (same posture as
/// first_link_irq).
/// The first non-blank IRQ/ExtIRQ descriptor's flag decode
/// (`acpi_pci_link_check_possible`, pci_link.c:113-115 /
/// :137-139): the descriptor flag byte — bits 0-1
/// triggering (0 edge / 1 level), bits 2-3 polarity
/// (0 active high / 1 active low).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkFlags {
    pub triggering: u32,
    pub polarity: u32,
    /// 1 = `ACPI_RESOURCE_TYPE_IRQ`, 2 =
    /// `ACPI_RESOURCE_TYPE_EXTENDED_IRQ`.
    pub resource_type: u32,
}

impl Default for LinkFlags {
    fn default() -> Self {
        LinkFlags {
            triggering: 0,
            polarity: 0,
            resource_type: 0,
        }
    }
}

fn record_link_flags(data: &[u8], i: usize, flags: &mut LinkFlags, resource_type: u32) {
    if i + 3 < data.len() {
        let f = data[i + 3];
        flags.triggering = (f & 0x3) as u32;
        flags.polarity = ((f >> 2) & 0x3) as u32;
        flags.resource_type = resource_type;
    }
}

pub fn link_possible(data: &[u8], out: &mut [u32]) -> AcpiResult<usize> {
    link_possible_full(data, out, &mut LinkFlags::default())
}

/// `link_possible` + the first descriptor's flag decode.
pub fn link_possible_full(
    data: &[u8],
    out: &mut [u32],
    flags: &mut LinkFlags,
) -> AcpiResult<usize> {
    let max = out.len();
    let mut count = 0usize;
    let mut i = 0usize;
    loop {
        if i >= data.len() {
            return Err(AcpiErr::AmlTruncated);
        }
        let b0 = data[i];
        if b0 & 0x80 == 0 {
            let small_type = b0 >> 3;
            let dlen = (b0 & 7) as usize;
            if i + 1 + dlen > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            if small_type == 0x0F {
                // EndTag: the walk stops here (callback AE_OK arm,
                // walk loop ends) — must be last.
                if i + 1 + dlen != data.len() {
                    return Err(AcpiErr::AmlPackageLimit);
                }
                return Ok(count);
            }
            if small_type == 0x04 {
                if dlen < 2 {
                    return Err(AcpiErr::AmlTruncated);
                }
                record_link_flags(data, i, flags, 1);
                let mask = le16(data, i + 1)?;
                if mask == 0 {
                    i += 1 + dlen; // "Blank _PRS IRQ resource"
                    continue;
                }
                // acpi_rs_decode_bitmask: interrupts[k] = k-th
                // set-bit index, ascending; interrupt_count =
                // popcount. Upstream loop index i walks interrupts[]
                // AND possible[] at the same index.
                let mut k = 0usize;
                for bit in 0..16usize {
                    if mask & (1u16 << bit) == 0 {
                        continue;
                    }
                    if k >= max {
                        break; // i < ACPI_PCI_LINK_MAX_POSSIBLE
                    }
                    if bit == 0 {
                        k += 1; // "Invalid _PRS IRQ 0" → hole
                        continue;
                    }
                    out[k] = bit as u32;
                    count += 1;
                    k += 1;
                }
                return Ok(count); // AE_CTRL_TERMINATE
            }
            // START/END_DEPENDENT, small address space, DMA…: the
            // callback's AE_OK arms (default: "not IRQ").
            i += 1 + dlen;
        } else {
            if i + 3 > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            let dlen = le16(data, i + 1)? as usize;
            if i + 3 + dlen > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            if b0 == 0x89 {
                if dlen < 2 {
                    return Err(AcpiErr::AmlTruncated);
                }
                let n = data[i + 4] as usize;
                if dlen < 2 + 4 * n {
                    return Err(AcpiErr::AmlTruncated);
                }
                if n == 0 {
                    i += 3 + dlen; // "Blank _PRS EXT IRQ resource"
                    continue;
                }
                record_link_flags(data, i, flags, 2);
                let mut off = i + 5;
                for slot in out.iter_mut().take(n.min(max)) {
                    let v = le32(data, off)?;
                    off += 4;
                    if v == 0 {
                        continue; // "Invalid _PRS IRQ 0" → hole
                    }
                    *slot = v;
                    count += 1;
                }
                return Ok(count); // AE_CTRL_TERMINATE
            } else if b0 == 0x82 {
                // Large EndTag form: stops the walk; must be last.
                if i + 3 + dlen != data.len() {
                    return Err(AcpiErr::AmlPackageLimit);
                }
                return Ok(count);
            }
            i += 3 + dlen;
        }
    }
}

/// Fixed-capacity descriptor list (fail-loud overflow).
pub struct ResList {
    pub descs: [ResDesc; 16],
    pub count: usize,
}

impl ResList {
    fn new() -> Self {
        ResList {
            descs: [ResDesc {
                kind: ResType::Memory,
                min: 0,
                len: 0,
                consumer: false,
                wide: false,
            }; 16],
            count: 0,
        }
    }
    fn push(&mut self, d: ResDesc) -> AcpiResult<()> {
        if self.count >= self.descs.len() {
            return Err(AcpiErr::AmlPackageLimit);
        }
        self.descs[self.count] = d;
        self.count += 1;
        Ok(())
    }
    pub fn iter(&self) -> core::slice::Iter<'_, ResDesc> {
        self.descs[..self.count].iter()
    }
}

// ===========================================================================
// F.10a: the pnpacpi consumer walk — `acpi_walk_resources` +
// `pnpacpi_allocated_resource` (drivers/pnp/pnpacpi/rsparser.c:164-267)
// with the `acpi_dev_resource_*` translations (drivers/acpi/resource.c)
// and the legacy-IRQ MADT-override chain
// (`acpi_dev_get_irqresource` :761-799 + `acpi_dev_irq_override`
// :720-759; the x86-specific inputs are the caller's policy).
// ===========================================================================

/// The descriptor classes the pnp consumer records.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PnpResKind {
    Io,
    Mem,
    Bus,
    Irq,
    Dma,
}

/// One resource the pnpacpi walk added to the device list
/// (`struct resource` subset; IRQ legs carry the FINAL
/// triggering/polarity — the override, if taken, is already applied).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PnpRes {
    pub kind: PnpResKind,
    pub start: u64,
    pub end: u64,
    /// Irq: the gsi; Dma: the channel.
    pub gsi: u32,
    /// Irq: 0 = level, 1 = edge (ACPI_LEVEL/EDGE_SENSITIVE).
    pub trig: u8,
    /// Irq: 0 = active high, 1 = active low (ACPI_ACTIVE_*).
    pub pol: u8,
    /// Irq: 0 = exclusive, 1 = shared (ACPI_EXCLUSIVE/SHARED).
    pub share: u8,
    /// IORESOURCE_DISABLED (the irqresource_disabled leg, resource.c
    /// :690-700: a counted, never-printed entry with start = gsi).
    pub disabled: bool,
}

const fn pnp_res_blank() -> PnpRes {
    PnpRes {
        kind: PnpResKind::Bus,
        start: 0,
        end: 0,
        gsi: 0,
        trig: 0,
        pol: 0,
        share: 0,
        disabled: false,
    }
}

/// The `pr_warn("ACPI: IRQ %d override to %s%s, %s%s")` leg
/// (resource.c:787-793) rendered from these fields:
/// `level/low` select the words, the `(!)` marks fire iff the
/// overridden value differs from the descriptor's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct IrqWarn {
    pub gsi: u32,
    pub level: bool,
    pub low: bool,
    pub trig_mark: bool,
    pub pol_mark: bool,
}

/// The x86-specific inputs of the override chain (arch side; the
/// payload supplies them from the LIVE MADT/io-apic/mp_irqs state).
pub trait IrqOverridePolicy {
    /// `dmi_check_system` for the four `override_table` rows
    /// (resource.c:711-716: row 0..2 = irq1_level_low_skip_override
    /// for gsis 1/10/11, row 3 = irq1_edge_low_force_override gs
    /// i1).
    fn dmi_match(&self, row: usize) -> bool;
    /// `acpi_int_src_ovr[]` (arch/x86/kernel/acpi/boot.c:59, set by
    /// acpi_parse_int_src_ovr for each MADT INT_SRC_OVR source).
    fn int_src_ovr(&self, gsi: u32) -> bool;
    /// `boot_cpu_has(X86_FEATURE_ZEN)`.
    fn zen(&self) -> bool;
    /// `acpi_get_override_irq(gsi, &is_level, &active_low)` (x86
    /// io_apic.c): `Some((is_level, active_low))`, `None` = the -1
    /// error legs (no ioapic / pin / mp_INT entry → override
    /// silently skipped).
    fn override_irq(&self, gsi: u32) -> Option<(bool, bool)>;
    /// `acpi_register_gsi(&dev, gsi, triggering, polarity)`
    /// (resource.c:792 acpi_dev_get_irqresource): `Some(irq)` the
    /// mapped irq, `None` = the < 0 error legs (the
    /// irqresource_disabled path). The model is the legacy
    /// identity map the IO-APIC pin programming gives for the
    /// 8259-routed gsids; gsids outside the implemented pin model
    /// are out-of-model (the consumers fail loud).
    fn register_gsi(&self, gsi: u32) -> Option<u64>;
}

/// `valid_IRQ` (resource.c, the IO-APIC-model leg; the
/// ACPI_IRQ_MODEL_PLATFORM wildcard is out of this fixture family —
/// the payload gates acpi_irq_model == IO-APIC).
pub fn valid_irq(gsi: u32) -> bool {
    gsi != 0 && gsi != 2
}

/// `acpi_dev_irq_override` (resource.c:720-759).
pub fn dev_irq_override(
    gsi: u32,
    triggering: u8,
    polarity: u8,
    shareable: u8,
    policy: &dyn IrqOverridePolicy,
) -> bool {
    // override_table rows (gsi, triggering, polarity, shareable,
    // override); ACPI_LEVEL_SENSITIVE=0 EDGE=1, ACTIVE_HIGH=0 LOW=1,
    // EXCLUSIVE=0 SHARED=1.
    const ROWS: [(u32, u8, u8, u8, bool); 4] = [
        (1, 0, 1, 0, false),
        (10, 0, 1, 1, false),
        (11, 0, 1, 1, false),
        (1, 1, 1, 1, true),
    ];
    for (i, (irq, trig, pol, shr, ovr)) in ROWS.iter().enumerate() {
        if *irq == gsi
            && *trig == triggering
            && *pol == polarity
            && *shr == shareable
            && policy.dmi_match(i)
        {
            return *ovr;
        }
    }
    // The generic x86 policy (CONFIG_X86 block): always honor the
    // MADT except for the i8042 PS/2 gsis 1 and 12.
    if gsi != 1 && gsi != 12 {
        return true;
    }
    if policy.int_src_ovr(gsi) {
        return true;
    }
    if policy.zen() {
        return false;
    }
    true
}

/// The decoded pnp-consumer resource list + override warnings
/// (fixed capacity, fail-loud overflow).
pub struct PnpCrsList {
    pub res: [PnpRes; 16],
    pub nres: usize,
    pub warns: [IrqWarn; 8],
    pub nwarn: usize,
}

impl PnpCrsList {
    pub const fn new() -> Self {
        PnpCrsList {
            res: [pnp_res_blank(); 16],
            nres: 0,
            warns: [IrqWarn {
                gsi: 0,
                level: false,
                low: false,
                trig_mark: false,
                pol_mark: false,
            }; 8],
            nwarn: 0,
        }
    }
    fn push_res(&mut self, r: PnpRes) -> AcpiResult<()> {
        if self.nres == self.res.len() {
            return Err(AcpiErr::DevIdsLimit); // capacity — explicit
        }
        self.res[self.nres] = r;
        self.nres += 1;
        Ok(())
    }
    fn push_warn(&mut self, w: IrqWarn) -> AcpiResult<()> {
        if self.nwarn == self.warns.len() {
            return Err(AcpiErr::DevIdsLimit);
        }
        self.warns[self.nwarn] = w;
        self.nwarn += 1;
        Ok(())
    }
    pub fn res_iter(&self) -> core::slice::Iter<'_, PnpRes> {
        self.res[..self.nres].iter()
    }
}

impl Default for PnpCrsList {
    fn default() -> Self {
        Self::new()
    }
}

/// The pnpacpi `_CRS` walk (see the section header). The consumer-
/// visible address bounds follow the `acpi_dev_resource_*` form:
/// address-space descriptors are [minimum, maximum] (acpi_decode_space),
/// Memory32Fixed is [base, base+len-1]. Small IRQ descriptors expand
/// one resource per mask bit, ascending (acpi_dev_resource_interrupt
/// over the ACPICA interrupt list, rsirq.c mask-to-list conversion).
/// START/END_DEPENDENT (+FUNCTIONS) legs continue (the consumer's
/// break arms); VendorTyped continues (only the HP CCSR uuid has a
/// leg — none in this fixture family). ExtIRQ (would be a
/// check_override=false leg with ACPICA ext-irq flag decoding) and
/// every other descriptor shape never occur in this fixture family:
/// fail loud, never silently drop.
pub fn walk_pnp_crs(data: &[u8], policy: &dyn IrqOverridePolicy) -> AcpiResult<PnpCrsList> {
    let mut out = PnpCrsList::new();
    let mut i = 0usize;
    loop {
        if i >= data.len() {
            return Err(AcpiErr::AmlTruncated); // no EndTag
        }
        let b0 = data[i];
        if b0 & 0x80 == 0 {
            let small_type = b0 >> 3;
            let dlen = (b0 & 7) as usize;
            if i + 1 + dlen > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            if small_type == 0x0F {
                if i + 1 + dlen != data.len() {
                    return Err(AcpiErr::AmlPackageLimit);
                }
                return Ok(out);
            }
            match small_type {
                0x08 => {
                    // Small Word Address Space (IO): info@1, min16@2,
                    // max16@4, alignment@6, len@7.
                    if dlen < 7 {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    out.push_res(PnpRes {
                        kind: PnpResKind::Io,
                        start: le16(data, i + 2)? as u64,
                        end: le16(data, i + 4)? as u64,
                        ..pnp_res_blank()
                    })?;
                }
                0x04 | 0x05 => {
                    // IRQ (mask16 [+flags when dlen>=3]) / IRQNoFlags
                    // (mask16, ACPICA defaults EDGE/HIGH/EXCLUSIVE —
                    // rsirq.c:20-58).
                    if dlen < 2 {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let (mut trig, mut pol, share) = if dlen >= 3 {
                        let fl = data[i + 3];
                        (fl & 1, (fl >> 3) & 1, (fl >> 4) & 1)
                    } else {
                        (1u8, 0u8, 0u8)
                    };
                    let mask = le16(data, i + 1)? as u32;
                    for bit in 0..16u32 {
                        if mask & (1u32 << bit) == 0 {
                            continue;
                        }
                        if !valid_irq(bit) {
                            // irqresource_disabled: counted, printed
                            // never.
                            out.push_res(PnpRes {
                                kind: PnpResKind::Irq,
                                start: bit as u64,
                                end: bit as u64,
                                gsi: bit,
                                disabled: true,
                                ..pnp_res_blank()
                            })?;
                            continue;
                        }
                        if dev_irq_override(bit, trig, pol, share, policy) {
                            if let Some((level, low)) = policy.override_irq(bit) {
                                let ntrig: u8 = if level { 0 } else { 1 };
                                let npol: u8 = if low { 1 } else { 0 };
                                if trig != ntrig || pol != npol {
                                    out.push_warn(IrqWarn {
                                        gsi: bit,
                                        level,
                                        low,
                                        trig_mark: ntrig != trig,
                                        pol_mark: npol != pol,
                                    })?;
                                    trig = ntrig;
                                    pol = npol;
                                }
                            }
                        }
                        out.push_res(PnpRes {
                            kind: PnpResKind::Irq,
                            start: bit as u64,
                            end: bit as u64,
                            gsi: bit,
                            trig,
                            pol,
                            share,
                            disabled: false,
                        })?;
                    }
                }
                0x09 => {
                    // DMA: channel mask @1; the consumer records
                    // channels[0] (lowest set bit) or a disabled
                    // resource when the mask is blank
                    // (rsparser.c:238-245).
                    if dlen < 1 {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let mask = data[i + 1];
                    if mask == 0 {
                        out.push_res(PnpRes {
                            kind: PnpResKind::Dma,
                            start: u64::from(u8::MAX), // (u8)-1
                            end: 0,
                            disabled: true,
                            ..pnp_res_blank()
                        })?;
                    } else {
                        let ch = mask.trailing_zeros();
                        out.push_res(PnpRes {
                            kind: PnpResKind::Dma,
                            start: ch as u64,
                            end: ch as u64,
                            gsi: ch,
                            ..pnp_res_blank()
                        })?;
                    }
                }
                _ => {
                    // START/END_DEPENDENT (+FUNCTIONS) and the other
                    // small types the consumer skips or never sees.
                    let _ = small_type;
                }
            }
            i += 1 + dlen;
        } else {
            if i + 3 > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            let dlen = le16(data, i + 1)? as usize;
            if i + 3 + dlen > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            match b0 {
                0x86 => {
                    if dlen < 9 {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let base = le32(data, i + 4)? as u64;
                    let len = le32(data, i + 8)? as u64;
                    out.push_res(PnpRes {
                        kind: PnpResKind::Mem,
                        start: base,
                        end: base + len - 1,
                        ..pnp_res_blank()
                    })?;
                }
                0x87 | 0x88 | 0x8A => {
                    // DWord/Word/QWord Address Space: rtype@3,
                    // gran@6 then w-wide min,max,trans,len (w =
                    // 4/2/8); the consumer sees [min, max].
                    if dlen < 6 {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let w = if b0 == 0x88 {
                        2usize
                    } else if b0 == 0x87 {
                        4
                    } else {
                        8
                    };
                    if dlen + 3 < 6 + 5 * w {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let rtype = data[i + 3];
                    let rd = |off: usize| -> AcpiResult<u64> {
                        Ok(match w {
                            2 => le16(data, off)? as u64,
                            4 => le32(data, off)? as u64,
                            _ => {
                                if off + 8 > data.len() {
                                    return Err(AcpiErr::AmlTruncated);
                                }
                                let mut a = [0u8; 8];
                                a.copy_from_slice(&data[off..off + 8]);
                                u64::from_le_bytes(a)
                            }
                        })
                    };
                    let min = rd(i + 6 + w)?;
                    let max = rd(i + 6 + 2 * w)?;
                    let kind = match rtype {
                        0 => PnpResKind::Mem,
                        1 => PnpResKind::Io,
                        2 => PnpResKind::Bus,
                        _ => return Err(AcpiErr::AmlBadOpcode(b0 as u16)),
                    };
                    out.push_res(PnpRes {
                        kind,
                        start: min,
                        end: max,
                        ..pnp_res_blank()
                    })?;
                }
                0x82 => {
                    // Large EndTag form: stops the walk; must be last
                    // (same posture as first_link_irq).
                    if i + 3 + dlen != data.len() {
                        return Err(AcpiErr::AmlPackageLimit);
                    }
                    return Ok(out);
                }
                0x8D => {
                    // VendorTyped: only the HP CCSR uuid has a
                    // consumer leg (rsparser.c:246-251 +
                    // pnpacpi_parse_allocated_vendor) — none in this
                    // fixture family: the silent AE_OK arm.
                }
                _ => return Err(AcpiErr::AmlBadOpcode(b0 as u16)),
            }
            i += 3 + dlen;
        }
    }
}

// =========================================================================
// F.10c: `acpi_dev_get_resources()` — the generic-device `_CRS` →
// `struct resource` conversion (drivers/acpi/resource.c:910-977
// acpi_dev_process_resource/__acpi_dev_get_resources + the
// converters acpi_dev_resource_memory :107-139,
// acpi_dev_resource_io :166-201, acpi_dev_resource_address_space
// /acpi_decode_space :184-330, acpi_dev_resource_interrupt
// :828-870 with acpi_dev_get_irqresource :761-807). Wire layouts
// are pinned to drivers/acpi/acpica/amlresrc.h and the LIVE
// fixtures — the same byte shapes walk_pnp_crs above verified.
// Descriptor kinds that convert upstream but never occur in this
// fixture family (Memory24 0x81, GenericRegister 0x82,
// WordBusNumber 0x83, Vendor 0x84, Memory32 0x85, ExtInterrupt
// 0x89, ExtAddressSpace 0x8B, GPIO 0x8C, …) FAIL LOUD — the
// upstream legs exist but the byte decoding is unverified here.
// (Wire codes per drivers/acpi/acpica/aclocal.h:1126-1137.)
//
// Consumer differences vs walk_pnp_crs (the pnpacpi consumer):
//  - the IO legs build `min + address_length - 1`
//    (acpi_dev_get_ioresource), not the [min, max] fields;
//  - address-space entries carry the full flag set (wire
//    Consumer/Producer bit 0: 0 ⇒ ACPI_PRODUCER ⇒ translation
//    offset added to min/max + IORESOURCE_WINDOW; _MTR caching
//    ==ACPI_PREFETCHABLE_MEMORY(3) ⇒ PREFETCH; granularity 0xfff
//    ⇒ 10-bit decode else IORESOURCE_IO_16BIT_ADDR; io
//    translation_type bit 5 set ⇒ IORESOURCE_IO_SPARSE; memory
//    write_protect bit 0 ==ACPI_READ_WRITE_MEMORY(1) ⇒
//    IORESOURCE_MEM_WRITEABLE), and BusNumber entries ARE
//    produced (they count in pdev->resource[];
//    platform_device_add just never inserts them);
//  - IORESOURCE_DISABLED memory/io/address results are NOT
//    counted (acpi_dev_resource_* return false); IRQ results ARE
//    (acpi_dev_resource_interrupt returns true for the valid
//    index regardless, so irqresource_disabled entries count);
//  - IRQ legs run acpi_register_gsi through the policy's
//    register_gsi leg (None ≙ the < 0 error leg ⇒
//    irqresource_disabled);
//  - unconvertible descriptors fall through AE_OK upstream
//    (they produce no entry); here the fixture-known shapes
//    convert, DMA/dependent-range markers skip silently and the
//    fixture-absent shapes error as stated above.
// =========================================================================

// drivers/acpi/acpica/amlresrc.h + include/acpi/acrestyp.h values.
const ACPI_EDGE_SENSITIVE: u8 = 1; // acrestyp.h:59 (LEVEL = 0)
const ACPI_ACTIVE_LOW: u8 = 1; // acrestyp.h:64 (HIGH = 0)
const ACPI_SHARED: u8 = 1; // acrestyp.h:70 (EXCLUSIVE = 0)
const ACPI_WAKE_CAPABLE: u8 = 1; // acrestyp.h:75
const ACPI_DECODE_16: u8 = 1; // acrestyp.h:50 (DECODE_10 = 0)
const ACPI_SPARSE_TRANSLATION: u8 = 1; // acrestyp.h:44
const ACPI_READ_WRITE_MEMORY: u8 = 1; // acrestyp.h:23
const ACPI_PREFETCHABLE_MEMORY: u8 = 3; // acrestyp.h:28
const ACPI_PRODUCER: u8 = 0; // acrestyp.h:114 (wire Consumer/Producer bit: 0 = producer)

/// `struct resource` subset (start/end/flags) — list entries are
/// exactly what `acpi_create_platform_device` copies into
/// `pdevinfo.res` (acpi_platform.c:178-191); upstream's `name` is
/// NULL (resource_list_create_entry(NULL, 0), resource.c:891-906)
/// and platform_device_add fills it with dev_name (platform.c:
/// 809-810), so no name field is carried here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DevRes {
    pub start: u64,
    pub end: u64,
    pub flags: u64,
}

const DEV_RES_BLANK: DevRes = DevRes {
    start: 0,
    end: 0,
    flags: 0,
};

/// The list + the override warnings (fixed capacity, fail-loud
/// overflow — the PnpCrsList posture).
pub struct DevResList {
    pub res: [DevRes; 16],
    pub nres: usize,
    pub warns: [IrqWarn; 8],
    pub nwarn: usize,
}

impl DevResList {
    pub const fn new() -> Self {
        DevResList {
            res: [DEV_RES_BLANK; 16],
            nres: 0,
            warns: [IrqWarn {
                gsi: 0,
                level: false,
                low: false,
                trig_mark: false,
                pol_mark: false,
            }; 8],
            nwarn: 0,
        }
    }
    fn push_res(&mut self, r: DevRes) -> AcpiResult<()> {
        if self.nres == self.res.len() {
            return Err(AcpiErr::DevIdsLimit); // capacity — explicit
        }
        self.res[self.nres] = r;
        self.nres += 1;
        Ok(())
    }
    fn push_warn(&mut self, w: IrqWarn) -> AcpiResult<()> {
        if self.nwarn == self.warns.len() {
            return Err(AcpiErr::DevIdsLimit);
        }
        self.warns[self.nwarn] = w;
        self.nwarn += 1;
        Ok(())
    }
    pub fn iter(&self) -> core::slice::Iter<'_, DevRes> {
        self.res[..self.nres].iter()
    }
}

impl Default for DevResList {
    fn default() -> Self {
        Self::new()
    }
}

/// `resource_type()` (ioport.h) for the flag bits this consumer
/// routes on.
#[inline]
pub const fn resource_type(flags: u64) -> u64 {
    flags & IORESOURCE_TYPE_BITS
}

/// `acpi_dev_resource_len_valid()` (resource.c:52-70): the `io`
/// argument only selects the pr_debug text — the condition is
/// identical.
fn res_len_valid(start: u64, end: u64, len: u64) -> bool {
    let reslen = end.wrapping_sub(start).wrapping_add(1);
    len != 0 && reslen != 0 && start <= end
}

/// `acpi_dev_memresource_flags()` (resource.c:73-83).
fn memresource_flags(start: u64, end: u64, len: u64, write_protect: u8) -> u64 {
    let mut flags = IORESOURCE_MEM;
    if !res_len_valid(start, end, len) {
        flags |= IORESOURCE_DISABLED | IORESOURCE_UNSET;
    }
    if write_protect == ACPI_READ_WRITE_MEMORY {
        flags |= IORESOURCE_MEM_WRITEABLE;
    }
    flags
}

/// `acpi_dev_ioresource_flags()` (resource.c:141-156) with the
/// x86 `acpi_iospace_resource_valid` (`res->end < 0x10003`,
/// resource.c:24-28).
fn ioresource_flags(start: u64, end: u64, len: u64, io_decode: u8, translation_type: u8) -> u64 {
    let mut flags = IORESOURCE_IO;
    if !res_len_valid(start, end, len) {
        flags |= IORESOURCE_DISABLED | IORESOURCE_UNSET;
    }
    if end >= 0x10003 {
        flags |= IORESOURCE_DISABLED | IORESOURCE_UNSET;
    }
    if io_decode == ACPI_DECODE_16 {
        flags |= IORESOURCE_IO_16BIT_ADDR;
    }
    if translation_type == ACPI_SPARSE_TRANSLATION {
        flags |= IORESOURCE_IO_SPARSE;
    }
    flags
}

/// `acpi_dev_irq_flags()` (resource.c:342-360).
fn dev_irq_flags(triggering: u8, polarity: u8, shareable: u8, wake_capable: u8) -> u64 {
    let mut flags = if triggering == 0 {
        // ACPI_LEVEL_SENSITIVE
        if polarity == ACPI_ACTIVE_LOW {
            IORESOURCE_IRQ_LOWLEVEL
        } else {
            IORESOURCE_IRQ_HIGHLEVEL
        }
    } else if polarity == ACPI_ACTIVE_LOW {
        IORESOURCE_IRQ_LOWEDGE
    } else {
        IORESOURCE_IRQ_HIGHEDGE
    };
    if shareable == ACPI_SHARED {
        flags |= IORESOURCE_IRQ_SHAREABLE;
    }
    if wake_capable == ACPI_WAKE_CAPABLE {
        flags |= IORESOURCE_IRQ_WAKECAPABLE;
    }
    flags | IORESOURCE_IRQ
}

/// `irqresource_disabled()` (ioport.h:455-460) — note the `|=`:
/// on the register-failure leg the irq flags set earlier STAY.
fn irq_disabled(start: u64, prev_flags: u64) -> DevRes {
    DevRes {
        start,
        end: start,
        flags: prev_flags | IORESOURCE_IRQ | IORESOURCE_DISABLED | IORESOURCE_UNSET,
    }
}

/// `acpi_dev_get_irqresource()` (resource.c:761-807) for the
/// legacy IRQ()/IRQNoFlags() descriptors (`check_override = true`
/// per acpi_dev_resource_interrupt:845-850).
fn get_irqresource(
    out: &mut DevResList,
    policy: &dyn IrqOverridePolicy,
    gsi: u32,
    mut triggering: u8,
    mut polarity: u8,
    shareable: u8,
    wake_capable: u8,
) -> AcpiResult<()> {
    if !valid_irq(gsi) {
        return out.push_res(irq_disabled(u64::from(gsi), 0));
    }
    if dev_irq_override(gsi, triggering, polarity, shareable, policy) {
        if let Some((level, low)) = policy.override_irq(gsi) {
            let ntrig: u8 = if level { 0 } else { 1 };
            let npol: u8 = if low { 1 } else { 0 };
            if triggering != ntrig || polarity != npol {
                out.push_warn(IrqWarn {
                    gsi,
                    level,
                    low,
                    trig_mark: ntrig != triggering,
                    pol_mark: npol != polarity,
                })?;
                triggering = ntrig;
                polarity = npol;
            }
        }
    }
    let flags = dev_irq_flags(triggering, polarity, shareable, wake_capable);
    match policy.register_gsi(gsi) {
        Some(irq) => out.push_res(DevRes {
            start: irq,
            end: irq,
            flags,
        }),
        None => out.push_res(irq_disabled(u64::from(gsi), flags)), // acpi_register_gsi < 0
    }
}

/// The `_CRS` buffer → `struct resource` list
/// (≙ `__acpi_dev_get_resources(adev, list, NULL, NULL,
/// METHOD_NAME__CRS)` with the acpi_dev_process_resource
/// conversion table; the caller supplies the buffer only when the
/// device HAS the method — !acpi_has_method ⇒ count 0,
/// resource.c:957).
pub fn acpi_dev_resources(data: &[u8], policy: &dyn IrqOverridePolicy) -> AcpiResult<DevResList> {
    let mut out = DevResList::new();
    let mut i = 0usize;
    loop {
        if i >= data.len() {
            return Err(AcpiErr::AmlTruncated); // no EndTag
        }
        let b0 = data[i];
        if b0 & 0x80 == 0 {
            let small_type = b0 >> 3;
            let dlen = (b0 & 7) as usize;
            if i + 1 + dlen > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            if small_type == 0x0F {
                if i + 1 + dlen != data.len() {
                    return Err(AcpiErr::AmlPackageLimit);
                }
                return Ok(out);
            }
            match small_type {
                0x04 | 0x05 => {
                    // IRQ (mask16 [+flags byte when dlen >= 3]) /
                    // IRQNoFlags — the rsirq.c bit legs (triggering
                    // 0, polarity 3, sharing 4, wake 5) and the
                    // ACPICA no-flags defaults (EDGE/HIGH/
                    // EXCLUSIVE/WAKE = 1,0,0,0, rsirq.c:20-64).
                    if dlen < 2 {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let (trig, pol, share, wake) = if dlen >= 3 {
                        let fl = data[i + 3];
                        (fl & 1, (fl >> 3) & 1, (fl >> 4) & 1, (fl >> 5) & 1)
                    } else {
                        (ACPI_EDGE_SENSITIVE, 0u8, 0u8, 0u8)
                    };
                    let mask = le16(data, i + 1)? as u32;
                    for bit in 0..16u32 {
                        if mask & (1u32 << bit) == 0 {
                            continue;
                        }
                        get_irqresource(&mut out, policy, bit, trig, pol, share, wake)?;
                    }
                }
                0x08 => {
                    // Small IO (aml_resource_io): flags@1 (bit 0 =
                    // decode: 1 = ACPI_DECODE_16), min16@2,
                    // max16@4 (unused — the LENGTH drives the
                    // bounds), alignment@6, address_length8@7
                    // (acpi_dev_get_ioresource:158-163,
                    // amlresrc.h:145-151).
                    if dlen < 7 {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let io_decode = data[i + 1] & 1;
                    let min = u64::from(le16(data, i + 2)?);
                    let len = u64::from(data[i + 7]);
                    let end = min.wrapping_add(len).wrapping_sub(1);
                    out.push_res(DevRes {
                        start: min,
                        end,
                        flags: ioresource_flags(min, end, len, io_decode, 0),
                    })?;
                }
                0x0A => {
                    // FixedIO (aml_resource_fixed_io: address16@1,
                    // address_length8@3; acpi_dev_resource_io uses
                    // ACPI_DECODE_10 for this leg, resource.c:
                    // 190-195).
                    if dlen < 3 {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let addr = u64::from(le16(data, i + 1)?);
                    let len = u64::from(data[i + 3]);
                    let end = addr.wrapping_add(len).wrapping_sub(1);
                    out.push_res(DevRes {
                        start: addr,
                        end,
                        flags: ioresource_flags(addr, end, len, 0, 0),
                    })?;
                }
                // 0x01/0x02/0x03 dependent-range markers and 0x09
                // FixedDMA produce no entries upstream (the
                // conversion table has no arm — the walk simply
                // continues); DMA small (0x04-vs-0x05 handled
                // above is IRQ per the pinned wire codes) likewise.
                _ => {}
            }
            i += 1 + dlen;
        } else {
            if i + 3 > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            let dlen = le16(data, i + 1)? as usize;
            if i + 3 + dlen > data.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            match b0 {
                0x86 => {
                    // FixedMemory32 (aml_resource_fixed_memory32):
                    // flags@3 (bit 0 write_protect), address32@4,
                    // address_length32@8.
                    if dlen < 9 {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let wp = data[i + 3] & 1;
                    let base = u64::from(le32(data, i + 4)?);
                    let len = u64::from(le32(data, i + 8)?);
                    let end = base.wrapping_add(len).wrapping_sub(1);
                    let flags = memresource_flags(base, end, len, wp);
                    if flags & IORESOURCE_DISABLED == 0 {
                        out.push_res(DevRes {
                            start: base,
                            end,
                            flags,
                        })?;
                    }
                }
                0x87 | 0x88 | 0x8A => {
                    // DWord/Word/QWord Address Space
                    // (aml_resource_address + w-wide fields):
                    // resource_type@3, flags@4 (bit 0: 0 =
                    // PRODUCER per acrestyp.h:114 + rsaddr.c:185),
                    // specific_flags@5, then granularity/min/max/
                    // translation/length each w bytes from @6.
                    let w = if b0 == 0x88 {
                        2usize
                    } else if b0 == 0x87 {
                        4
                    } else {
                        8
                    };
                    if dlen < 5 * w + 3 {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    let rd = |off: usize| -> AcpiResult<u64> {
                        Ok(match w {
                            2 => u64::from(le16(data, off)?),
                            4 => u64::from(le32(data, off)?),
                            _ => le64(data, off)?,
                        })
                    };
                    let rtype = data[i + 3];
                    let producer = data[i + 4] & 1 == ACPI_PRODUCER;
                    let spec = data[i + 5];
                    let gran = rd(i + 6)?;
                    let min0 = rd(i + 6 + w)?;
                    let max0 = rd(i + 6 + 2 * w)?;
                    let trans = rd(i + 6 + 3 * w)?;
                    let len = rd(i + 6 + 4 * w)?;
                    // acpi_decode_space:193-263: producers add the
                    // translation offset; consumers ignore it (the
                    // pr_debug leg).
                    let offset = if producer { trans } else { 0 };
                    let start = min0.wrapping_add(offset);
                    let end = max0.wrapping_add(offset);
                    let mut flags = match rtype {
                        0 => {
                            // ACPI_MEMORY_RANGE: memresource flags
                            // + PREFETCH on caching == 3
                            // (acpi_decode_space:246-252).
                            let mut f = memresource_flags(start, end, len, spec & 1);
                            if (spec >> 1) & 3 == ACPI_PREFETCHABLE_MEMORY {
                                f |= IORESOURCE_PREFETCH;
                            }
                            f
                        }
                        1 => {
                            // ACPI_IO_RANGE: ioresource flags with
                            // the granularity-derived decode and
                            // the translation_type bit-5 sparse
                            // leg (acpi_decode_space:253-258,
                            // rsaddr.c:243-254).
                            let iodec = if gran == 0xfff { 0 } else { ACPI_DECODE_16 };
                            let tt = (spec >> 5) & 1;
                            ioresource_flags(start, end, len, iodec, tt)
                        }
                        2 => IORESOURCE_BUS, // ACPI_BUS_NUMBER_RANGE :259-261
                        _ => 0,              // default: false — no entry
                    };
                    if rtype > 2 {
                        i += 3 + dlen;
                        continue;
                    }
                    if producer {
                        flags |= IORESOURCE_WINDOW; // :263-264
                    }
                    if flags & IORESOURCE_DISABLED == 0 {
                        out.push_res(DevRes { start, end, flags })?;
                    }
                }
                // The EndTag is the SMALL 0x0F form only — the ACPICA
                // walk terminates on ACPI_RESOURCE_NAME_END_TAG 0x78
                // (aclocal.h:1120); a LARGE 0x82 is GenericRegister
                // (aclocal.h:1127), which the upstream conversion
                // table does not list (no entry produced; the walk
                // would CONTINUE). Absent from the fixture family
                // entirely -> fail loud rather than mis-decode.
                // Everything else that converts upstream (Memory24
                // 0x81, GenericRegister 0x82, WordBusNumber 0x83,
                // Vendor 0x84, Memory32 0x85, ExtInterrupt 0x89,
                // ExtAddressSpace 0x8B, GPIO & friends 0x8C+; codes
                // per aclocal.h:1126-1137): the fixture family NEVER
                // contains them — fail loud rather than mis-decode
                // unverified bytes.
                _ => return Err(AcpiErr::AmlBadOpcode(b0 as u16)),
            }
            i += 3 + dlen;
        }
    }
}

/// `acpi_platform_adjust_resources` (acpi_platform.c:74-110):
/// CROSSING same-type io/mem overlaps would make the tree
/// insertion fail down the road, so upstream unions them into one
/// entry and ELIMINATES the earlier one (`dev_info("%pR expanded
/// due to overlap")` — the containment and type-mismatch legs
/// keep both entries). Operates in place on the first `*count`
/// entries; returns the number of merges performed (0 on the whole
/// fixture family — the caller sentinels on more, the dev_info
/// renderer being unmodeled).
pub fn adjust_resources(res: &mut [DevRes], count: &mut usize) -> usize {
    let res_type = |r: &DevRes| resource_type(r.flags);
    // resource_overlaps (ioport.h: resource.c callers): inclusive
    // interval overlap; IORESOURCE_UNSET entries never reach here
    // (the DISABLED legs above already dropped them).
    let overlaps = |a: &DevRes, b: &DevRes| a.start <= b.end && b.start <= a.end;
    // __resource_contains_unbound (ioport.h:316-323): same type +
    // full containment.
    let contains =
        |a: &DevRes, b: &DevRes| res_type(a) == res_type(b) && a.start <= b.start && a.end >= b.end;
    let mut out: [DevRes; 16] = [DEV_RES_BLANK; 16];
    let mut n = 0usize;
    let mut merged = 0usize;
    for &entry in res.iter().take(*count) {
        let mut cur = entry;
        let mut j = 0usize;
        while j < n {
            let r = out[j];
            if contains(&r, &cur)
                || contains(&cur, &r)
                || res_type(&r) != res_type(&cur)
                || !overlaps(&r, &cur)
            {
                j += 1;
                continue;
            }
            // resource_union(new, r, new) (ioport.h:349-357):
            // bounds only (flags NOT merged).
            cur = DevRes {
                start: cur.start.min(r.start),
                end: cur.end.max(r.end),
                flags: cur.flags,
            };
            out.copy_within(j + 1..n, j);
            n -= 1;
            merged += 1;
        }
        out[n] = cur;
        n += 1;
    }
    for (dst, src) in res.iter_mut().zip(out.iter()) {
        *dst = *src;
    }
    *count = n;
    merged
}
