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

use super::{le16, le32, AcpiErr, AcpiResult};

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
pub fn link_possible(data: &[u8], out: &mut [u32]) -> AcpiResult<usize> {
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
