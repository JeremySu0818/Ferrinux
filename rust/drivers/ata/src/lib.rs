//! AHCI + libata probe subset — the `ahci_init_one` registration
//! era (drivers/ata/ahci.c:2873-3145, `module_init` device_initcall,
//! pinned v7.3.9) plus the libata host/port machinery it drives:
//! `ahci_print_info` (libahci.c:2630-2690), `ata_port_desc` /
//! `ata_port_pbar_desc` / `ata_port_desc_misc` (libata-eh.c:256-308,
//! include/linux/libata.h:1655-1662), `ata_host_activate`'s
//! scsi_add_hosts + per-port report (libata-core.c:6275-6430) and
//! `scsi_add_host_with_dma`'s host print (drivers/scsi/hosts.c:208+).
//!
//! Scope: the boot-visible probe surface over LIVE register reads
//! (HBA version/cap/cap2/port_map from BAR5, class code + IRQ line
//! from config space). The HBA reset/init register writes are
//! implemented (HOST_CTL reset poll, HCTRL FRE/IE). Device
//! detection (`ata_port_start` / async_port_probe) is not
//! exercised — no devices are attached on the fixture — and is
//! the recorded honest absence (next sub-unit).
//!
//! Pinned facts: `ahci_nr_ports(cap) = (cap & 0x1f) + 1`
//! (ahci.h:470); `n_ports = max(ahci_nr_ports(cap), fls(port_map))`
//! (ahci.c:3079-3082); `ahci_port_info[board_ahci]` =
//! pio ATA_PIO4 + udma ATA_UDMA6 (ahci.c:127-134) →
//! `ata_mode_string` = "UDMA/133"; `ahci_sht` name "ahci"
//! (ahci.c:108-110).

#![no_std]

/// `-ETIMEDOUT` (errno.h): the HBA reset poll deadline expired.
pub const ETIMEDOUT: i32 = -110;
/// `-ENOMEM` (errno.h).
pub const ENOMEM: i32 = -12;
/// `-EINVAL` (errno.h).
pub const EINVAL: i32 = -22;

/// AHCI HBA register offsets (include/linux/ahci.h).
pub const HOST_VERSION: u32 = 0x10;
pub const HOST_CTL: u32 = 0x04;
pub const HOST_CAP: u32 = 0x00;
pub const HOST_CAP2: u32 = 0x24;
pub const HOST_IRQ_STAT: u32 = 0x08;
pub const HOST_PORTS_IMPL: u32 = 0x0c;
/// `HOST_RESET` (HOST_CTL bit 0).
pub const HOST_RESET: u32 = 1 << 0;
/// `HOST_CAP_NP` mask (bits 0-4): implemented ports - 1.
pub const HOST_CAP_NP_MASK: u32 = 0x1f;
/// `HOST_CAP_64` (bit 2): 64-bit DMA.
pub const HOST_CAP_64: u32 = 1 << 31;
/// `HOST_CAP_NCQ` (bit 6).
pub const HOST_CAP_NCQ: u32 = 1 << 30;
/// `HOST_CAP_SNTF` (bit 7).
pub const HOST_CAP_SNTF: u32 = 1 << 29;
/// `HOST_CAP_MPS` (bit 8).
pub const HOST_CAP_MPS: u32 = 1 << 28;
/// `HOST_CAP_SSS` (bit 9).
pub const HOST_CAP_SSS: u32 = 1 << 27;
/// `HOST_CAP_ALPM` (bit 10).
pub const HOST_CAP_ALPM: u32 = 1 << 26;
/// `HOST_CAP_LED` (bit 11).
pub const HOST_CAP_LED: u32 = 1 << 25;
/// `HOST_CAP_CLO` (bit 12).
pub const HOST_CAP_CLO: u32 = 1 << 24;
/// `HOST_CAP_ONLY` (bit 13).
pub const HOST_CAP_ONLY: u32 = 1 << 18;
/// `HOST_CAP_PMP` (bit 14).
pub const HOST_CAP_PMP: u32 = 1 << 17;
/// `HOST_CAP_FBS` (bit 15).
pub const HOST_CAP_FBS: u32 = 1 << 16;
/// `HOST_CAP_PIO_MULTI` (bit 16).
pub const HOST_CAP_PIO_MULTI: u32 = 1 << 15;
/// `HOST_CAP_SSC` (bit 17).
pub const HOST_CAP_SSC: u32 = 1 << 14;
/// `HOST_CAP_PART` (bit 18).
pub const HOST_CAP_PART: u32 = 1 << 13;
/// `HOST_CAP_CCC` (bit 19).
pub const HOST_CAP_CCC: u32 = 1 << 7;
/// `HOST_CAP_EMS` (bit 20).
pub const HOST_CAP_EMS: u32 = 1 << 6;
/// `HOST_CAP_SXS` (bit 21).
pub const HOST_CAP_SXS: u32 = 1 << 5;
/// `HOST_CAP2_DESO` (bit 0).
pub const HOST_CAP2_DESO: u32 = 1 << 5;
/// `HOST_CAP2_SADM` (bit 1).
pub const HOST_CAP2_SADM: u32 = 1 << 4;
/// `HOST_CAP2_SDS` (bit 2).
pub const HOST_CAP2_SDS: u32 = 1 << 3;
/// `HOST_CAP2_APST` (bit 3).
pub const HOST_CAP2_APST: u32 = 1 << 2;
/// `HOST_CAP2_NVMHCI` (bit 4).
pub const HOST_CAP2_NVMHCI: u32 = 1 << 1;
/// `HOST_CAP2_BOH` (bit 5).
pub const HOST_CAP2_BOH: u32 = 1 << 0;
/// `HOST_IRQ_EN` (HOST_CTL bit 1): global IRQ enable.
pub const HOST_IRQ_EN: u32 = 1 << 1;
/// `HOST_MRSM` (HOST_CTL bit 2): MSI Revert to Single Message.
pub const HOST_MRSM: u32 = 1 << 2;

/// `PCI_CLASS_STORAGE_IDE` (include/linux/pci_ids.h).
pub const PCI_CLASS_STORAGE_IDE: u16 = 0x0101;
/// `PCI_CLASS_STORAGE_SATA` (include/linux/pci_ids.h).
pub const PCI_CLASS_STORAGE_SATA: u16 = 0x0106;
/// `PCI_CLASS_STORAGE_RAID` (include/linux/pci_ids.h).
pub const PCI_CLASS_STORAGE_RAID: u16 = 0x0104;
/// `PCI_COMMAND` register.
pub const PCI_COMMAND: u32 = 0x04;
/// `PCI_COMMAND_IO` (bit 0).
pub const PCI_COMMAND_IO: u32 = 1 << 0;
/// `PCI_COMMAND_MEMORY` (bit 1).
pub const PCI_COMMAND_MEMORY: u32 = 1 << 1;
/// `PCI_INTERRUPT_LINE` register (include/linux/pci.h).
pub const PCI_INTERRUPT_LINE: u32 = 0x3c;
/// `PCI_INTERRUPT_PIN` register (include/linux/pci.h).
pub const PCI_INTERRUPT_PIN: u32 = 0x3d;
/// `PCI_CLASS_PROG` / class code register (word at 0x0a).
pub const PCI_CLASS: u32 = 0x0a;
/// `IORESOURCE_MEM` (include/linux/ioport.h).
pub const IORESOURCE_MEM: u64 = 0x200;
/// `IORESOURCE_IO` (include/linux/ioport.h).
pub const IORESOURCE_IO: u64 = 0x001;

/// `fls` (include/asm-generic/bitops/builtin-__fls.h): 1-based
/// index of the most significant set bit (0 if v == 0).
pub fn fls(v: u32) -> u32 {
    if v == 0 {
        0
    } else {
        32 - v.leading_zeros()
    }
}

/// `hweight32` (include/asm-generic/bitops/builtin-__fls.h).
pub fn hweight32(v: u32) -> u32 {
    v.count_ones()
}

/// `ahci_nr_ports(cap)` (ahci.h:470).
pub fn ahci_nr_ports(cap: u32) -> u32 {
    (cap & HOST_CAP_NP_MASK) + 1
}

/// The HBA state read from BAR5 (libahci.c `ahci_host_priv`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AhciHba {
    pub version: u32,
    pub cap: u32,
    pub cap2: u32,
    pub port_map: u32,
    pub n_ports: u32,
}

impl AhciHba {
    /// `n_ports = max(ahci_nr_ports(cap), fls(port_map))`
    /// (ahci.c:3079-3082).
    pub fn compute_n_ports(cap: u32, port_map: u32) -> u32 {
        ahci_nr_ports(cap).max(fls(port_map))
    }
}

/// The probe's IO surface (config space + BAR5 MMIO). The payload
/// implements it over the F.9b-1 conf1 ops + physical MMIO; the
/// host tests implement it over a register file.
pub trait ProbeIo {
    /// `pci_read_config_*` (dword, byte, word).
    fn cfg_read(&mut self, reg: u32, len: u8) -> (i32, u32);
    /// `pci_write_config_*`.
    fn cfg_write(&mut self, reg: u32, len: u8, val: u32) -> i32;
    /// `readl(mmio + off)` (BAR5).
    fn mmio_read(&self, off: u32) -> u32;
    /// `writel(val, mmio + off)` (BAR5).
    fn mmio_write(&mut self, off: u32, val: u32);
}

/// `pci_read_config_word(pdev, 0x0a, &cc)` → the storage class
/// string (ahci_pci_print_info, ahci.c:2032-2044).
pub fn storage_class_string(cc: u16) -> &'static str {
    match cc {
        PCI_CLASS_STORAGE_IDE => "IDE",
        PCI_CLASS_STORAGE_SATA => "SATA",
        PCI_CLASS_STORAGE_RAID => "RAID",
        _ => "unknown",
    }
}

/// `ata_mode_string` (libata-core.c) for the masks ahci_port_info
/// sets (PIO4 + UDMA6): the highest set mode wins.
pub fn ata_mode_string(pio_mask: u32, mwdma_mask: u32, udma_mask: u32) -> &'static str {
    // ATA_UDMA6 (bit 12) -> UDMA/133; UDMA5 -> UDMA/100; UDMA4 -> UDMA/66.
    if udma_mask & (1 << 12) != 0 {
        return "UDMA/133";
    }
    if udma_mask & (1 << 11) != 0 {
        return "UDMA/100";
    }
    if udma_mask & (1 << 10) != 0 {
        return "UDMA/66";
    }
    if udma_mask & (1 << 9) != 0 {
        return "UDMA/33";
    }
    if mwdma_mask & (1 << 1) != 0 {
        return "MWDMA/33";
    }
    if pio_mask & (1 << 4) != 0 {
        return "PIO/4";
    }
    "unknown"
}

/// Append `fmt` bytes to a desc buffer (ata_port_desc's space-join:
/// a space separator is pushed when the buffer is non-empty).
fn desc_append(desc: &mut [u8; 160], len: &mut usize, bytes: &[u8]) {
    if *len > 0 {
        desc[*len] = b' ';
        *len += 1;
    }
    let n = bytes.len().min(160 - *len);
    desc[*len..*len + n].copy_from_slice(&bytes[..n]);
    *len += n;
}

fn push_u32(buf: &mut [u8; 24], v: u32) -> usize {
    let len = buf.len();
    let mut n = len;
    let mut x = v;
    loop {
        n -= 1;
        buf[n] = b'0' + (x % 10) as u8;
        x /= 10;
        if x == 0 {
            break;
        }
    }
    buf.copy_within(n..len, 0);
    len - n
}

fn push_hex(buf: &mut [u8; 24], v: u64) -> usize {
    // %#llx: "0x" + minimal hex digits.
    let mut digits = [0u8; 16];
    let mut nd = 0usize;
    let mut x = v;
    loop {
        digits[nd] = match (x & 0xf) as u8 {
            0..=9 => b'0' + (x & 0xf) as u8,
            _ => b'a' + ((x & 0xf) - 10) as u8,
        };
        x >>= 4;
        nd += 1;
        if x == 0 {
            break;
        }
    }
    buf[0] = b'0';
    buf[1] = b'x';
    for (i, d) in digits[..nd].iter().rev().enumerate() {
        buf[2 + i] = *d;
    }
    nd + 2
}

/// One ATA port's description accumulator (ap->link.eh_info.desc).
#[derive(Clone, Copy, Debug)]
pub struct AtaPortDesc {
    pub port_no: u32,
    pub desc: [u8; 160],
    pub desc_len: usize,
    pub target_lpm_policy: u32,
}

impl AtaPortDesc {
    pub fn new(port_no: u32) -> Self {
        AtaPortDesc {
            port_no,
            desc: [0; 160],
            desc_len: 0,
            target_lpm_policy: 0,
        }
    }

    /// `ata_port_desc` (libata-eh.c:256-270): append fmt text.
    pub fn append(&mut self, bytes: &[u8]) {
        desc_append(&mut self.desc, &mut self.desc_len, bytes);
    }

    /// `ata_port_pbar_desc` (libata-eh.c:287-308): offset < 0 →
    /// `"%s %s%llu@0x%llx"` (name, type m/i, len, start); offset
    /// >= 0 → `"%s 0x%llx"` (name, start + offset).
    pub fn pbar_desc(
        &mut self,
        bar_start: u64,
        bar_len: u64,
        bar_flags: u64,
        offset: i64,
        name: &[u8],
    ) {
        let mut tmp = [0u8; 24];
        let mut out = [0u8; 160];
        let mut n = 0usize;
        out[..name.len()].copy_from_slice(name);
        n += name.len();
        if offset < 0 {
            out[n] = b' ';
            n += 1;
            out[n] = if bar_flags & IORESOURCE_MEM != 0 {
                b'm'
            } else if bar_flags & IORESOURCE_IO != 0 {
                b'i'
            } else {
                b' '
            };
            n += 1;
            let ln = push_u32(&mut tmp, bar_len as u32);
            out[n..n + ln].copy_from_slice(&tmp[..ln]);
            n += ln;
            out[n] = b'@';
            n += 1;
            let hl = push_hex(&mut tmp, bar_start);
            out[n..n + hl].copy_from_slice(&tmp[..hl]);
            n += hl;
        } else {
            out[n] = b' ';
            n += 1;
            let hl = push_hex(&mut tmp, bar_start + offset as u64);
            out[n..n + hl].copy_from_slice(&tmp[..hl]);
            n += hl;
        }
        desc_append(&mut self.desc, &mut self.desc_len, &out[..n]);
    }

    /// `ata_port_desc_misc` (include/linux/libata.h:1655-1662):
    /// append `irq %d` and `lpm-pol %d` (the ext leg is a
    /// PFLAG_EXTERNAL check the fixture's ports lack).
    pub fn desc_misc(&mut self, irq: u32) {
        let mut tmp = [0u8; 24];
        let mut out = [0u8; 32];
        out[..4].copy_from_slice(b"irq ");
        let ln = push_u32(&mut tmp, irq);
        out[4..4 + ln].copy_from_slice(&tmp[..ln]);
        desc_append(&mut self.desc, &mut self.desc_len, &out[..4 + ln]);
        let mut out2 = [0u8; 32];
        out2[..8].copy_from_slice(b"lpm-pol ");
        let ln = push_u32(&mut tmp, self.target_lpm_policy);
        out2[8..8 + ln].copy_from_slice(&tmp[..ln]);
        desc_append(&mut self.desc, &mut self.desc_len, &out2[..8 + ln]);
    }

    /// `ata_port_info(ap, "%cATA max %s %s\n", 'S', mode, desc)`
    /// (libata-core.c:6320-6324) — the rendered ataN line.
    pub fn info_line(&self, mode: &str) -> [u8; 192] {
        let mut out = [0u8; 192];
        let mut n = 0usize;
        append(&mut out, &mut n, b"ata");
        let mut tmp = [0u8; 24];
        let ln = push_u32(&mut tmp, self.port_no + 1);
        append(&mut out, &mut n, &tmp[..ln]);
        append(&mut out, &mut n, b": SATA max ");
        append(&mut out, &mut n, mode.as_bytes());
        append(&mut out, &mut n, b" ");
        append(&mut out, &mut n, &self.desc[..self.desc_len]);
        append(&mut out, &mut n, b"\n");
        out
    }
}

/// The `scsi host%d: %s` registry (drivers/scsi/hosts.c:
/// scsi_add_host_with_dma's shost_printk, sht->name "ahci").
#[derive(Clone, Debug)]
pub struct ScsiHostRegistry {
    pub next_host_no: u32,
    pub names: [[u8; 16]; 16],
    pub count: usize,
}

impl Default for ScsiHostRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ScsiHostRegistry {
    pub const fn new() -> Self {
        ScsiHostRegistry {
            next_host_no: 0,
            names: [[0; 16]; 16],
            count: 0,
        }
    }

    /// `scsi_add_host` (ata_scsi_add_hosts, libata-scsi.c:5287+):
    /// assign the global host number and render the print line.
    pub fn add_host(&mut self, name: &[u8]) -> Result<u32, i32> {
        if self.count >= self.names.len() {
            return Err(ENOMEM);
        }
        let no = self.next_host_no;
        self.next_host_no += 1;
        let n = name.len().min(15);
        self.names[self.count][..n].copy_from_slice(&name[..n]);
        self.count += 1;
        Ok(no)
    }
}

/// One probe output line (the payload records each).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProbeLine {
    pub bytes: [u8; 192],
    pub len: usize,
}

impl ProbeLine {
    pub fn from_slice(bytes: &[u8]) -> Self {
        let mut b = [0u8; 192];
        let n = bytes.len().min(191);
        b[..n].copy_from_slice(&bytes[..n]);
        ProbeLine { bytes: b, len: n }
    }
    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// The `ahci_probe` result: the ordered output lines + the live
/// state summary the payload's endstate gate re-reads.
#[derive(Clone, Debug)]
pub struct ProbeOutput {
    pub lines: [Option<ProbeLine>; 32],
    pub n_lines: usize,
    pub hba: AhciHba,
    pub n_hosts: usize,
    pub irq: u32,
    pub bar_start: u64,
    pub bar_len: u64,
}

impl ProbeOutput {
    pub fn line(&self, i: usize) -> Option<ProbeLine> {
        self.lines.get(i).copied().flatten()
    }
    pub fn push(&mut self, line: ProbeLine) -> Result<(), i32> {
        if self.n_lines >= self.lines.len() {
            return Err(ENOMEM);
        }
        self.lines[self.n_lines] = Some(line);
        self.n_lines += 1;
        Ok(())
    }
}

/// Append `bytes` at `*n` and advance. Panics only on a 192-byte
/// overflow (the banner lines are < 100 bytes by construction).
fn append(buf: &mut [u8; 192], n: &mut usize, bytes: &[u8]) {
    buf[*n..*n + bytes.len()].copy_from_slice(bytes);
    *n += bytes.len();
}

/// `ahci_print_info` (libahci.c:2630-2690): the three banner lines
/// rendered from the live HBA state + the storage class string.
pub fn ahci_banner_lines(hba: &AhciHba, scc_s: &str) -> [ProbeLine; 3] {
    let speed = (hba.cap >> 20) & 0xf;
    let speed_s = match speed {
        1 => "1.5",
        2 => "3",
        3 => "6",
        _ => "?",
    };
    // Line 1: "AHCI vers %02x%02x.%02x%02x, %u command slots, %s
    // Gbps, %s mode"
    let mut hx = [0u8; 192];
    let mut m = 0usize;
    append(&mut hx, &mut m, b"AHCI vers ");
    for shift in [24u32, 16, 8, 0] {
        let b = ((hba.version >> shift) & 0xff) as u8;
        for nib in [(b >> 4) & 0xf, b & 0xf] {
            hx[m] = match nib {
                0..=9 => b'0' + nib,
                _ => b'a' + (nib - 10),
            };
            m += 1;
        }
        if shift == 16 {
            hx[m] = b'.';
            m += 1;
        }
    }
    append(&mut hx, &mut m, b", ");
    let mut tmp = [0u8; 24];
    let ln = push_u32(&mut tmp, ((hba.cap >> 8) & 0x1f) + 1);
    append(&mut hx, &mut m, &tmp[..ln]);
    append(&mut hx, &mut m, b" command slots, ");
    append(&mut hx, &mut m, speed_s.as_bytes());
    append(&mut hx, &mut m, b" Gbps, ");
    append(&mut hx, &mut m, scc_s.as_bytes());
    append(&mut hx, &mut m, b" mode\n");
    let line1 = ProbeLine::from_slice(&hx[..m]);

    // Line 2: "%u/%u ports implemented (port mask 0x%x)"
    let mut l2 = [0u8; 192];
    let mut n = 0usize;
    let ln = push_u32(&mut tmp, hweight32(hba.port_map));
    append(&mut l2, &mut n, &tmp[..ln]);
    append(&mut l2, &mut n, b"/");
    let ln = push_u32(&mut tmp, ahci_nr_ports(hba.cap));
    append(&mut l2, &mut n, &tmp[..ln]);
    append(&mut l2, &mut n, b" ports implemented (port mask 0x");
    let hl = push_hex(&mut tmp, hba.port_map as u64);
    append(&mut l2, &mut n, &tmp[2..hl]);
    append(&mut l2, &mut n, b")\n");
    let line2 = ProbeLine::from_slice(&l2[..n]);

    // Line 3: "flags: " + each set cap/cap2 bit's name + "\n".
    const CAP_FLAGS: &[(u32, &[u8])] = &[
        (HOST_CAP_64, b"64bit "),
        (HOST_CAP_NCQ, b"ncq "),
        (HOST_CAP_SNTF, b"sntf "),
        (HOST_CAP_MPS, b"ilck "),
        (HOST_CAP_SSS, b"stag "),
        (HOST_CAP_ALPM, b"pm "),
        (HOST_CAP_LED, b"led "),
        (HOST_CAP_CLO, b"clo "),
        (HOST_CAP_ONLY, b"only "),
        (HOST_CAP_PMP, b"pmp "),
        (HOST_CAP_FBS, b"fbs "),
        (HOST_CAP_PIO_MULTI, b"pio "),
        (HOST_CAP_SSC, b"slum "),
        (HOST_CAP_PART, b"part "),
        (HOST_CAP_CCC, b"ccc "),
        (HOST_CAP_EMS, b"ems "),
        (HOST_CAP_SXS, b"sxs "),
    ];
    const CAP2_FLAGS: &[(u32, &[u8])] = &[
        (HOST_CAP2_DESO, b"deso "),
        (HOST_CAP2_SADM, b"sadm "),
        (HOST_CAP2_SDS, b"sds "),
        (HOST_CAP2_APST, b"apst "),
        (HOST_CAP2_NVMHCI, b"nvmp "),
        (HOST_CAP2_BOH, b"boh "),
    ];
    let mut l3 = [0u8; 192];
    let mut n = 0usize;
    append(&mut l3, &mut n, b"flags: ");
    for (bit, name) in CAP_FLAGS {
        if hba.cap & bit != 0 {
            append(&mut l3, &mut n, name);
        }
    }
    for (bit, name) in CAP2_FLAGS {
        if hba.cap2 & bit != 0 {
            append(&mut l3, &mut n, name);
        }
    }
    append(&mut l3, &mut n, b"\n");
    let line3 = ProbeLine::from_slice(&l3[..n]);

    [line1, line2, line3]
}

/// `HOST_AHCI_EN` (HOST_CTL bit 31): AHCI mode enable.
pub const HOST_AHCI_EN: u32 = 1 << 31;

/// `ahci_enable_ahci` (libahci.c:963-985): turn on AHCI_EN if
/// not already set (up to 5 attempts). On the fixture the BIOS
/// already enables AHCI mode — the read-and-return leg.
pub fn ahci_enable_ahci(io: &mut dyn ProbeIo) {
    let mut tmp = io.mmio_read(HOST_CTL);
    if tmp & HOST_AHCI_EN != 0 {
        return;
    }
    for _ in 0..5 {
        io.mmio_write(HOST_CTL, tmp | HOST_AHCI_EN);
        tmp = io.mmio_read(HOST_CTL); // flush && sanity check
        if tmp & HOST_AHCI_EN != 0 {
            return;
        }
    }
    // C's WARN_ON(1) — the fixture never reaches it; the reset
    // poll below fails loud instead.
}

/// `ahci_reset_controller` (libahci.c:983-1029): the global host
/// reset (HOST_CTL.HOST_RESET set + poll to clear). Returns
/// -ETIMEDOUT if the bit does not clear.
pub fn ahci_reset_controller(io: &mut dyn ProbeIo, max_polls: u32) -> Result<(), i32> {
    ahci_enable_ahci(io);
    let mut tmp = io.mmio_read(HOST_CTL);
    if tmp & HOST_RESET == 0 {
        io.mmio_write(HOST_CTL, tmp | HOST_RESET);
        let _ = io.mmio_read(HOST_CTL); // flush
    }
    for _ in 0..max_polls {
        tmp = io.mmio_read(HOST_CTL);
        if tmp & HOST_RESET == 0 {
            return Ok(());
        }
    }
    Err(ETIMEDOUT)
}

/// `ahci_init_controller` (libahci.c:1305-1329): global IRQ
/// enable — `writel(readl(HOST_CTL) | HOST_IRQ_EN, HOST_CTL)`.
pub fn ahci_init_controller(io: &mut dyn ProbeIo) {
    io.mmio_write(HOST_CTL, io.mmio_read(HOST_CTL) | HOST_IRQ_EN);
}

/// `ahci_init_one` (ahci.c:2873-3145) at the registration level:
/// `pcim_enable_device` (PCI_COMMAND I/O|MEM), `pcim_iomap`
/// (BAR5), `ahci_validate_bar_size` (len >= 0x1000),
/// `ahci_save_initial_config` (enable_ahci + register reads),
/// `ahci_pci_reset_controller` + `ahci_pci_init_controller` +
/// `ahci_pci_print_info`, then `ahci_host_activate`'s
/// `ata_host_activate` sequence: per-port desc_misc, scsi_add_
/// hosts, per-port report. `bar_start`/`bar_len`/`bar_flags` come
/// from the F.9b-2 resource record (live scan); `irq` is the
/// driver-core `pci_assign_irq` result (assigned before probe).
pub fn ahci_probe(
    io: &mut dyn ProbeIo,
    bar_start: u64,
    bar_len: u64,
    bar_flags: u64,
    irq: u32,
    scsi: &mut ScsiHostRegistry,
    max_polls: u32,
) -> Result<ProbeOutput, i32> {
    // pcim_enable_device: PCI_COMMAND |= IO | MEMORY.
    let (rc, cmd) = io.cfg_read(PCI_COMMAND, 2);
    if rc != 0 {
        return Err(EINVAL);
    }
    if io.cfg_write(PCI_COMMAND, 2, cmd | PCI_COMMAND_IO | PCI_COMMAND_MEMORY) != 0 {
        return Err(EINVAL);
    }

    // ahci_validate_bar_size: the BAR must hold the HBA register
    // block (0x1000).
    if bar_len < 0x1000 {
        return Err(EINVAL);
    }

    // ahci_save_initial_config (ahci.c:2990s, before the reset):
    // make sure AHCI mode is enabled BEFORE accessing CAP, then
    // read the HBA state.
    ahci_enable_ahci(io);
    let version = io.mmio_read(HOST_VERSION);
    let cap = io.mmio_read(HOST_CAP);
    let cap2 = io.mmio_read(HOST_CAP2);
    let port_map = io.mmio_read(HOST_PORTS_IMPL);
    let hba = AhciHba {
        version,
        cap,
        cap2,
        port_map,
        n_ports: AhciHba::compute_n_ports(cap, port_map),
    };

    // ahci_pci_reset_controller + ahci_pci_init_controller.
    ahci_reset_controller(io, max_polls)?;
    ahci_init_controller(io);

    // ahci_pci_print_info: class code word -> "SATA" etc.
    let (rc, cc) = io.cfg_read(PCI_CLASS, 2);
    if rc != 0 {
        return Err(EINVAL);
    }
    let scc_s = storage_class_string(cc as u16);

    let mut out = ProbeOutput {
        lines: [None; 32],
        n_lines: 0,
        hba,
        n_hosts: 0,
        irq: 0,
        bar_start,
        bar_len,
    };
    for line in ahci_banner_lines(&hba, scc_s) {
        out.push(line)?;
    }

    // The IRQ line (assigned by the driver core before probe).
    out.irq = irq;

    // Per-port: ata_port_pbar_desc(abar) + (port) + desc_misc,
    // then scsi_add_hosts, then the per-port report.
    let mut descs: VecLike<AtaPortDesc> = VecLike::new();
    for port_no in 0..hba.n_ports {
        let mut d = AtaPortDesc::new(port_no);
        d.pbar_desc(bar_start, bar_len, bar_flags, -1, b"abar");
        d.pbar_desc(
            bar_start,
            bar_len,
            bar_flags,
            0x100 + (port_no as i64) * 0x80,
            b"port",
        );
        d.target_lpm_policy = 1; // ahci_update_initial_lpm_policy (BIOS default)
        d.desc_misc(irq);
        descs.push(d)?;
    }
    for _ in 0..hba.n_ports {
        let no = scsi.add_host(b"ahci")?;
        let mut line = [0u8; 192];
        let mut n = 0usize;
        append(&mut line, &mut n, b"scsi host");
        let mut tmp = [0u8; 24];
        let ln = push_u32(&mut tmp, no);
        append(&mut line, &mut n, &tmp[..ln]);
        append(&mut line, &mut n, b": ahci\n");
        out.push(ProbeLine::from_slice(&line[..n]))?;
        out.n_hosts += 1;
    }
    for d in descs.iter() {
        let raw = d.info_line(ata_mode_string(1 << 4, 0, 1 << 12));
        out.push(ProbeLine::from_slice(
            &raw[..raw.iter().position(|&b| b == 0).unwrap_or(192)],
        ))?;
    }
    Ok(out)
}

/// A tiny no-alloc Vec stand-in (the probe allocates at most 32
/// port descriptors; the payload pins n_ports via the HBA state).
struct VecLike<T> {
    items: [Option<T>; 32],
    n: usize,
}
impl<T: Copy> VecLike<T> {
    fn new() -> Self {
        VecLike {
            items: [None; 32],
            n: 0,
        }
    }
    fn push(&mut self, v: T) -> Result<(), i32> {
        if self.n >= self.items.len() {
            return Err(ENOMEM);
        }
        self.items[self.n] = Some(v);
        self.n += 1;
        Ok(())
    }
    fn iter(&self) -> impl Iterator<Item = &T> {
        self.items[..self.n].iter().flatten()
    }
}
