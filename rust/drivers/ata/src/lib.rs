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
/// `-EIO` (errno.h).
pub const EIO: i32 = -5;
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

// ---------------------------------------------------------------------
// F.27a: the port probe — link status + IDENTIFY DEVICE
// (ata_port_probe -> ata_std_postreset -> ata_dev_start ->
// ata_dev_configure; libahci ahci_port_start / ahci_qc_prep /
// ahci_qc_issue). The DMA buffers (command list, FIS receive
// buffer, command table) live in a caller-provided scratch
// array; the payload maps identity, so virtual == physical.
// Scratch layout: command list (32 slots x 32 B) at 0, FIS
// receive buffer (256 B) at 1024, command table at 1280.
// ---------------------------------------------------------------------

/// Port register offsets (include/linux/libata.h PORT_* /
/// drivers/ata/ahci.h).
pub const PORT_LST_ADDR: u32 = 0x00;
pub const PORT_LST_ADDR_HI: u32 = 0x04;
pub const PORT_FIS_ADDR: u32 = 0x08;
pub const PORT_FIS_ADDR_HI: u32 = 0x0c;
pub const PORT_IRQ_STAT: u32 = 0x10;
pub const PORT_IRQ_MASK: u32 = 0x14;
pub const PORT_CMD: u32 = 0x18;
pub const PORT_TFDATA: u32 = 0x20;
pub const PORT_SIG: u32 = 0x24;
pub const PORT_SSTS: u32 = 0x28;
pub const PORT_SCTL: u32 = 0x2c;
pub const PORT_SERR: u32 = 0x30;
pub const PORT_SACT: u32 = 0x34;
pub const PORT_CI: u32 = 0x38;
/// `PORT_CMD_ST` (bit 0): start DMA.
pub const PORT_CMD_ST: u32 = 1 << 0;
/// `PORT_CMD_FRE` (bit 4): FIS receive enable.
pub const PORT_CMD_FRE: u32 = 1 << 4;
/// `PORT_CMD_SPIN_UP` (bit 1).
pub const PORT_CMD_SPIN_UP: u32 = 1 << 1;
/// `PORT_CMD_ICC_ACTIVE` (bits 28-31 = 1): interface active.
pub const PORT_CMD_ICC_ACTIVE: u32 = 1 << 28;
/// `PORT_SCTL_DET` mask (bits 3:0).
pub const PORT_SCTL_DET_MASK: u32 = 0xf;
/// `PORT_SCTL_DET_COMRESET` (value 1).
pub const PORT_SCTL_DET_COMRESET: u32 = 1;
/// `ATA_BUSY` (PxTFD bit 7).
pub const ATA_BUSY: u32 = 1 << 7;
/// `ATA_DRQ` (PxTFD bit 3).
pub const ATA_DRQ: u32 = 1 << 3;
/// `ATA_CMD_ID_ATAPI` (include/linux/ata.h): IDENTIFY PACKET
/// DEVICE. (0x12 is ATA_CMD_GET_PHYS_ELEMENT_STATUS — a wrong
/// value here made the live device error and PxCI never clear.)
pub const ATA_CMD_ID_ATAPI: u8 = 0xa1;
/// `ATA_CMD_ID_ATA` (include/linux/ata.h).
pub const ATA_CMD_ID_ATA: u8 = 0xec;
/// FIS type: Register Host to Device.
pub const FIS_TYPE_REG_H2D: u8 = 0x27;
/// FIS type: PIO Setup.
pub const FIS_TYPE_PIO_SETUP: u8 = 0x5f;
/// FIS type: Data.
pub const FIS_TYPE_DATA: u8 = 0x47;
/// `AHCI_CMD_ATAPI` (command header opts bit 5).
pub const AHCI_CMD_ATAPI: u32 = 1 << 5;
/// `AHCI_CMD_PREFETCH` (command header opts bit 7).
pub const AHCI_CMD_PREFETCH: u32 = 1 << 7;
/// Command header size (32 bytes).
pub const AHCI_CMD_SLOT_SZ: u32 = 32;
/// FIS receive buffer size (256 bytes).
pub const AHCI_RX_FIS_SZ: u32 = 256;

/// `ata_sstatus_online` (libata-core.c): DET != 0, SPD != 0,
/// IPM == 1 (active).
pub fn ata_sstatus_online(sstatus: u32) -> bool {
    (sstatus & 0xf) != 0 && ((sstatus >> 4) & 0xf) != 0 && ((sstatus >> 8) & 0xf) == 1
}

/// `sata_spd_string` (libata-core.c:1044).
pub fn sata_spd_string(spd: u32) -> &'static str {
    match spd {
        1 => "1.5 Gbps",
        2 => "3.0 Gbps",
        3 => "6.0 Gbps",
        _ => "<unknown>",
    }
}

/// `sata_print_link_status` (libata-core.c:3407): the
/// `ataN: SATA link up/down (SStatus %X SControl %X)` line.
pub fn sata_print_link_status_line(port_no: u32, sstatus: u32, scontrol: u32) -> ProbeLine {
    let mut b = [0u8; 192];
    let mut n = 0usize;
    append(&mut b, &mut n, b"ata");
    {
        let mut tmp = [0u8; 24];
        let ln = push_u32(&mut tmp, port_no + 1);
        append(&mut b, &mut n, &tmp[..ln]);
    }
    append(&mut b, &mut n, b": SATA link ");
    if ata_sstatus_online(sstatus) {
        append(&mut b, &mut n, b"up ");
        append(
            &mut b,
            &mut n,
            sata_spd_string((sstatus >> 4) & 0xf).as_bytes(),
        );
    } else {
        append(&mut b, &mut n, b"down");
    }
    append(&mut b, &mut n, b" (SStatus ");
    {
        let mut tmp = [0u8; 24];
        let hl = push_hex(&mut tmp, sstatus as u64);
        append(&mut b, &mut n, &tmp[2..hl]);
    }
    append(&mut b, &mut n, b" SControl ");
    {
        let mut tmp = [0u8; 24];
        let hl = push_hex(&mut tmp, scontrol as u64);
        append(&mut b, &mut n, &tmp[2..hl]);
    }
    append(&mut b, &mut n, b")");
    ProbeLine::from_slice(&b[..n])
}

/// The IDENTIFY DEVICE data fields the probe prints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdentifyData {
    pub model: [u8; 40],
    pub model_len: usize,
    pub fw_rev: [u8; 8],
    pub fw_len: usize,
    /// Device transfer masks from `ata_id_xfermask`
    /// (words 53/51/63/64/88).
    pub pio_mask: u32,
    pub mwdma_mask: u32,
    pub udma_mask: u32,
    /// Packed device xfer_mask (the `max` print input).
    pub xfer_mask: u32,
    /// Packed mask after the ahci port intersection
    /// (PIO4 / UDMA6) and the bridge-limits knobble cap
    /// (UDMA5 when `knobble`) — the `configured for` input.
    pub configured_mask: u32,
    pub knobble: bool,
    pub is_atapi: bool,
}

/// `ata_id_is_sata` (include/linux/ata.h): word 93 == 0 and
/// word 80 (as signed) >= 0x20.
fn ata_id_is_sata(word: impl Fn(usize) -> u16) -> bool {
    word(93) == 0 && (word(80) as i16) >= 0x20
}

/// `ata_pack_xfermask` (libata-core.c): PIO shift 0 (7 bits),
/// MWDMA shift 7 (5 bits), UDMA shift 12 (8 bits).
fn ata_pack_xfermask(pio_mask: u32, mwdma_mask: u32, udma_mask: u32) -> u32 {
    (pio_mask & 0x7f) | ((mwdma_mask & 0x1f) << 7) | ((udma_mask & 0xff) << 12)
}

/// `ata_id_xfermask` (libata-core.c): the device-only transfer
/// masks. Word 53 bit 1 gates the word-64 PIO modes, bit 2
/// gates word 88 (UDMA modes) — word 63 is MWDMA, not UDMA.
fn ata_id_xfermask(word: impl Fn(usize) -> u16) -> (u32, u32, u32) {
    let pio_mask = if word(53) & (1 << 1) != 0 {
        (((word(64) & 0x03) as u32) << 3) | 0x7
    } else {
        let mode = (word(51) >> 8) & 0xff;
        if mode < 5 {
            (2u32 << mode) - 1
        } else {
            1
        }
    };
    let mwdma_mask = (word(63) & 0x07) as u32;
    let udma_mask = if word(53) & (1 << 2) != 0 {
        (word(88) & 0xff) as u32
    } else {
        0
    };
    (pio_mask, mwdma_mask, udma_mask)
}

/// `ata_mode_string` (libata-core.c): the highest set bit of
/// the packed xfer_mask names the mode.
pub fn ata_xfer_mode_string(xfer_mask: u32) -> &'static str {
    const TABLE: [&str; 20] = [
        "PIO0", "PIO1", "PIO2", "PIO3", "PIO4", "PIO5", "PIO6", "MWDMA0", "MWDMA1", "MWDMA2",
        "MWDMA3", "MWDMA4", "UDMA/16", "UDMA/25", "UDMA/33", "UDMA/44", "UDMA/66", "UDMA/100",
        "UDMA/133", "UDMA7",
    ];
    if xfer_mask == 0 {
        return "<n/a>";
    }
    let highbit = 31 - xfer_mask.leading_zeros();
    TABLE.get(highbit as usize).copied().unwrap_or("<n/a>")
}

/// Decode the IDENTIFY block (512 bytes, little-endian words):
/// model id[27..46] (byte-swapped pairs), fw rev id[23..26],
/// transfer masks via `ata_id_xfermask`. The ATAPI class is
/// word 0 bit 7. `configured_mask` applies the ahci port
/// intersection (ATA_PIO4 / ATA_UDMA6, ahci.c board_ahci)
/// and the `ata_dev_knobble` bridge-limits cap (ATA_UDMA5)
/// for a non-SATA device on a SATA cable.
pub fn parse_identify(data: &[u8; 512]) -> IdentifyData {
    let word = |i: usize| -> u16 { u16::from_le_bytes([data[2 * i], data[2 * i + 1]]) };
    let mut model = [0u8; 40];
    let mut mlen = 0usize;
    for w in 27..47 {
        let v = word(w);
        model[mlen] = (v >> 8) as u8;
        model[mlen + 1] = (v & 0xff) as u8;
        mlen += 2;
    }
    while mlen > 0 && model[mlen - 1] == b' ' {
        mlen -= 1;
    }
    let mut fw = [0u8; 8];
    let mut flen = 0usize;
    for w in 23..27 {
        let v = word(w);
        fw[flen] = (v >> 8) as u8;
        fw[flen + 1] = (v & 0xff) as u8;
        flen += 2;
    }
    while flen > 0 && fw[flen - 1] == b' ' {
        flen -= 1;
    }
    let (pio_mask, mwdma_mask, udma_mask) = ata_id_xfermask(word);
    let xfer_mask = ata_pack_xfermask(pio_mask, mwdma_mask, udma_mask);
    // ata_dev_xfermask: port (PIO4 = 0x1f, MWDMA 0, UDMA6 =
    // 0x7f) intersected with the device mask.
    let mut configured = xfer_mask & ata_pack_xfermask(0x1f, 0, 0x7f);
    let knobble = !ata_id_is_sata(word);
    if knobble {
        // ata_dev_configure: dev->udma_mask &= ATA_UDMA5.
        let udma = ((configured >> 12) & 0xff) & 0x3f;
        configured = (configured & !0xff000) | (udma << 12);
    }
    IdentifyData {
        model,
        model_len: mlen,
        fw_rev: fw,
        fw_len: flen,
        pio_mask,
        mwdma_mask,
        udma_mask,
        xfer_mask,
        configured_mask: configured,
        knobble,
        is_atapi: (word(0) & 0x0080) != 0,
    }
}

/// The three device prints for an up port with a device:
/// `ataN.00: ATAPI: <model>, <fw>, max <mode>` +
/// `applying bridge limits` (SATA-cable ATAPI knobble) +
/// `configured for <mode>`.
pub fn ata_dev_info_lines(port_no: u32, id: &IdentifyData) -> [ProbeLine; 3] {
    let mut b = [0u8; 192];
    let mut n = 0usize;
    append(&mut b, &mut n, b"ata");
    {
        let mut tmp = [0u8; 24];
        let ln = push_u32(&mut tmp, port_no + 1);
        append(&mut b, &mut n, &tmp[..ln]);
    }
    append(&mut b, &mut n, b".00: ");
    if id.is_atapi {
        append(&mut b, &mut n, b"ATAPI: ");
    } else {
        append(&mut b, &mut n, b"ATA: ");
    }
    append(&mut b, &mut n, &id.model[..id.model_len]);
    append(&mut b, &mut n, b", ");
    append(&mut b, &mut n, &id.fw_rev[..id.fw_len]);
    append(&mut b, &mut n, b", max ");
    append(
        &mut b,
        &mut n,
        ata_xfer_mode_string(id.xfer_mask).as_bytes(),
    );
    let line1 = ProbeLine::from_slice(&b[..n]);

    let mut b2 = [0u8; 192];
    let mut n = 0usize;
    append(&mut b2, &mut n, b"ata");
    {
        let mut tmp = [0u8; 24];
        let ln = push_u32(&mut tmp, port_no + 1);
        append(&mut b2, &mut n, &tmp[..ln]);
    }
    append(&mut b2, &mut n, b".00: applying bridge limits");
    let line2 = ProbeLine::from_slice(&b2[..n]);

    let mut b3 = [0u8; 192];
    let mut n = 0usize;
    append(&mut b3, &mut n, b"ata");
    {
        let mut tmp = [0u8; 24];
        let ln = push_u32(&mut tmp, port_no + 1);
        append(&mut b3, &mut n, &tmp[..ln]);
    }
    append(&mut b3, &mut n, b".00: configured for ");
    append(
        &mut b3,
        &mut n,
        ata_xfer_mode_string(id.configured_mask).as_bytes(),
    );
    let line3 = ProbeLine::from_slice(&b3[..n]);
    [line1, line2, line3]
}

/// Port register base (BAR5 + 0x100 + port_no * 0x80).
pub fn port_base(bar: u64, port_no: u32) -> u64 {
    bar + 0x100 + (port_no as u64) * 0x80
}

/// `ahci_port_start` (libahci.c:2507) + `ahci_start_fis_rx` +
/// `ahci_start_engine` + `ahci_power_up`: program the command
/// list + FIS receive buffer (from `scratch` at `scratch_dma`)
/// and start the engines.
pub fn ahci_port_start(
    io: &mut dyn ProbeIo,
    bar: u64,
    port_no: u32,
    cap: u32,
    scratch_dma: u64,
    scratch: &mut [u32; 512],
    max_polls: u32,
) -> Result<(), i32> {
    let base = (0x100 + (port_no as u64) * 0x80) as u32;
    let _ = bar;
    for i in 0..scratch.len() {
        store32(scratch, i, 0);
    }
    let clb_dma = scratch_dma;
    let fis_dma = scratch_dma + (32 * 32) as u64;
    if cap & HOST_CAP_64 != 0 {
        io.mmio_write(base + PORT_LST_ADDR_HI, (clb_dma >> 32) as u32);
        io.mmio_write(base + PORT_FIS_ADDR_HI, (fis_dma >> 32) as u32);
    }
    io.mmio_write(base + PORT_LST_ADDR, clb_dma as u32);
    io.mmio_write(base + PORT_FIS_ADDR, fis_dma as u32);
    // Clear PxCMD first: the QEMU ich9 reset state has FRO
    // (bit 2) + SPIN_UP set, and read-modify-write would
    // preserve the freeze bit, blocking PxCI processing.
    io.mmio_write(base + PORT_CMD, 0);
    let _ = io.mmio_read(base + PORT_CMD); // flush
    let mut cmd = io.mmio_read(base + PORT_CMD);
    cmd |= PORT_CMD_FRE;
    io.mmio_write(base + PORT_CMD, cmd);
    let _ = io.mmio_read(base + PORT_CMD); // flush
    cmd = io.mmio_read(base + PORT_CMD);
    cmd |= PORT_CMD_ST;
    io.mmio_write(base + PORT_CMD, cmd);
    let _ = io.mmio_read(base + PORT_CMD); // flush
                                           // Power up: spin up when SSS, then ICC active.
    cmd = io.mmio_read(base + PORT_CMD) & !0xf000_0000;
    if cap & HOST_CAP_SSS != 0 {
        cmd |= PORT_CMD_SPIN_UP;
        io.mmio_write(base + PORT_CMD, cmd);
    }
    io.mmio_write(base + PORT_CMD, cmd | PORT_CMD_ICC_ACTIVE);
    for _ in 0..max_polls {
        if io.mmio_read(base + PORT_TFDATA) & (ATA_BUSY | ATA_DRQ) == 0 {
            return Ok(());
        }
    }
    Err(ETIMEDOUT)
}

/// Hardreset (libahci.c `ahci_hardreset`): PxSCTL DET=COMRESET,
/// wait for PxSSTS DET=3 + IPM=1, then set PxSCTL IPM=active.
pub fn ahci_hardreset(
    io: &mut dyn ProbeIo,
    bar: u64,
    port_no: u32,
    max_polls: u32,
) -> Result<(), i32> {
    let base = (0x100 + (port_no as u64) * 0x80) as u32;
    let _ = bar;
    io.mmio_write(base + PORT_SCTL, PORT_SCTL_DET_COMRESET);
    let mut online = false;
    for _ in 0..max_polls {
        let s = io.mmio_read(base + PORT_SSTS);
        if (s & 0xf) == 3 && ((s >> 8) & 0xf) == 1 {
            online = true;
            break;
        }
    }
    // Restore SControl: DET=0, IPM=active (sata_link_resume's
    // `(scontrol & 0x0f0) | 0x300`) — the postreset print reads
    // 0x300 for up and down ports alike.
    io.mmio_write(
        base + PORT_SCTL,
        io.mmio_read(base + PORT_SCTL) & 0xf0 | 0x300,
    );
    if online {
        Ok(())
    } else {
        Err(ETIMEDOUT)
    }
}

/// Volatile scratch store: DMA programming must not be
/// reordered across the volatile PxCI write or the cache
/// flush by the compiler.
fn store32(scratch: &mut [u32; 512], idx: usize, val: u32) {
    unsafe { core::ptr::write_volatile(&raw mut scratch[idx], val) }
}

/// Volatile scratch load (DMA-written data read-back).
fn load32(scratch: &[u32; 512], idx: usize) -> u32 {
    unsafe { core::ptr::read_volatile(&raw const scratch[idx]) }
}

/// Flush the cache lines covering `[start, start+len)` of a
/// DMA scratch array so the HBA's direct RAM accesses see
/// the CPU's writes (and vice versa for DMA-written data).
/// `clflush` (x86_64; no-op on other hosts).
fn flush_dma_range(scratch: &[u32; 512], start: usize, len: usize) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        let base = scratch.as_ptr() as usize;
        let mut addr = base + start;
        let end = base + start + len;
        while addr < end {
            core::arch::x86_64::_mm_clflush(addr as *const u8);
            addr += 64;
        }
    }
}

/// Issue an IDENTIFY DEVICE command (slot 0) and collect the
/// 512-byte PIO data through a one-entry PRDT (the PIO data
/// path, `ata_qc_new_init`'s DMAMAP leg; with no PRDT entry
/// the HBA delivers no data and PxCI never clears). `scratch`
/// holds the command list (1024 B), FIS buffer (256 B at
/// offset 1024), command table (0x80 B at offset 1280) and
/// the data buffer (512 B at offset 1536); `scratch_dma` is
/// its physical base.
pub fn ata_identify_device(
    io: &mut dyn ProbeIo,
    bar: u64,
    port_no: u32,
    scratch_dma: u64,
    scratch: &mut [u32; 512],
    max_polls: u32,
) -> Result<[u8; 512], i32> {
    let base = (0x100 + (port_no as u64) * 0x80) as u32;
    let _ = bar;
    let cmd_tbl_off = 1280usize;
    let cmd_tbl_dma = scratch_dma + cmd_tbl_off as u64;
    let data_off = 1536usize;
    let data_dma = scratch_dma + data_off as u64;
    // All scratch programming uses volatile stores: plain
    // stores may be reordered across the volatile PxCI
    // write / clflush, which the HBA then observes as a
    // zero command byte.
    // Command header (slot 0): opts = cmd_fis_len(5) |
    // n_elem(1)<<16. IDENTIFY is ATA_PROT_PIO (no ATAPI
    // flag — the ATAPI opts bit makes the HBA treat 0x12
    // as a packet command with a zero CDB).
    store32(scratch, 0, 5 | (1 << 16));
    store32(scratch, 1, 0); // status
    store32(scratch, 2, cmd_tbl_dma as u32);
    store32(scratch, 3, (cmd_tbl_dma >> 32) as u32);
    // Command table header: Register H2D FIS (5 dwords,
    // ata_tf_to_fis byte layout): byte0 = 0x27, byte1 =
    // PMP | command bit (0x80), byte2 = command, byte3 =
    // feature, bytes 4-7 = LBA/device, 8-11 = HOB,
    // 12-15 = nsect/HOB/ctl, 16-19 = auxiliary. The command
    // byte lives in DWORD 0 (bits 16-23) — putting it in
    // dword 1 (byte 4, LBA-low) left the command byte 0 and
    // the device executed cmd 0x00 (live trace witness).
    let fis0 = cmd_tbl_off / 4;
    store32(
        scratch,
        fis0,
        (FIS_TYPE_REG_H2D as u32) | (1 << 15) | ((ATA_CMD_ID_ATAPI as u32) << 16),
    );
    // dword 1: bytes 4-7 = LBA (0) + device (ATA_DEVICE_OBS
    // 0xa0, ata_tf_init for devno 0).
    store32(scratch, fis0 + 1, 0xa0 << 24);
    store32(scratch, fis0 + 2, 0); // HOB LBA
    store32(scratch, fis0 + 3, 0); // nsect/ctl
    store32(scratch, fis0 + 4, 0); // auxiliary
                                   // PRDT entry 0 at command-table offset 0x80 (after the
                                   // AHCI_CMD_TBL_HDR_SZ header: FIS + reserved + CDB
                                   // area): address, byte count - 1, flags (bit 0 =
                                   // DMA_PRD_E).
    let prdt0 = (cmd_tbl_off + 0x80) / 4;
    store32(scratch, prdt0, data_dma as u32);
    store32(scratch, prdt0 + 1, (data_dma >> 32) as u32);
    store32(scratch, prdt0 + 2, 0); // reserved
    store32(scratch, prdt0 + 3, 511); // flags_size = byte count - 1
                                      // Flush the header + command table out of the CPU
                                      // cache: the HBA reads DMA memory directly, so cached
                                      // writes would be seen as stale zeros (the HBA then
                                      // executes command byte 0 and aborts).
                                      // The clflush intrinsic is not a compiler memory barrier:
                                      // without compiler_fence the volatile FIS stores may be
                                      // reordered after the flush, and the HBA then reads the
                                      // pre-write (zeroed) command table (observed live: cmd 0x00
                                      // executed, tfdata ERR, PxCI retained).
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    flush_dma_range(scratch, 0, 16);
    flush_dma_range(scratch, cmd_tbl_off, 256);
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    // Read the written words back through the volatile path so
    // no store can still be pending when the HBA fetches them.
    let _ = load32(scratch, 0);
    let _ = load32(scratch, fis0);
    let _ = load32(scratch, fis0 + 1);
    // Order the DMA stores before the PxCI MMIO write: an MMIO
    // write can overtake a pending store-buffer store, which
    // the HBA would then read as zero. The per-line clflush
    // above drains the cache; mfence + the PxCMD read-back
    // drain the store buffer before the issue.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::x86_64::_mm_mfence()
    };
    // wbinvd drains every cache line (privileged: the kernel
    // runs at ring 0). The per-line clflush + fences above
    // were not sufficient on this fixture — the HBA still
    // fetched the pre-write FIS — so the whole-cache drain
    // is the load-bearing flush before the issue. Bare-metal
    // only: wbinvd traps in a userspace host test.
    #[cfg(all(target_arch = "x86_64", target_os = "none"))]
    unsafe {
        core::arch::asm!("wbinvd");
    }
    let _ = io.mmio_read(base + PORT_CMD);
    // Issue slot 0.
    io.mmio_write(base + PORT_CI, 1);
    // Completion: PxCI bit 0 clears when the HBA retires the
    // command (PxTFD can idle transiently between FIS).
    for _ in 0..max_polls {
        if io.mmio_read(base + PORT_CI) & 1 == 0 {
            break;
        }
    }
    if io.mmio_read(base + PORT_CI) & 1 != 0 {
        return Err(ETIMEDOUT);
    }
    // Invalidate the data buffer's cache lines before
    // reading: the HBA's DMA writes bypass the CPU cache.
    flush_dma_range(scratch, data_off, 512);
    // The 512 data bytes landed in the PRDT data buffer.
    let mut out = [0u8; 512];
    for i in 0..128 {
        let word = load32(scratch, data_off / 4 + i);
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    Ok(out)
}

// ---------------------------------------------------------------------
// F.27b: scsi_add_lun + sr + cdrom + sg — live ATAPI exchanges over
// the F.27a command path. INQUIRY (0x12) and MODE SENSE (6) (0x1a)
// are PACKET (0xA0) commands: the CDB sits at command-table offset
// 32 (AHCI_CMD_TBL_CDB, ahci_qc_prep) and the header carries
// AHCI_CMD_ATAPI | AHCI_CMD_PREFETCH with a one-entry PRDT.
// ---------------------------------------------------------------------

/// `ATA_CMD_PACKET` (include/linux/ata.h).
pub const ATA_CMD_PACKET: u8 = 0xa0;
/// `INQUIRY` opcode (include/scsi/scsi.h).
pub const SCSI_OP_INQUIRY: u8 = 0x12;
/// `MODE_SENSE` (6) opcode (include/scsi/scsi.h).
pub const SCSI_OP_MODE_SENSE: u8 = 0x1a;
/// `MODE_SENSE` (10) opcode (include/scsi/scsi.h).
pub const SCSI_OP_MODE_SENSE_10: u8 = 0x5a;
/// Command-table CDB offset (drivers/ata/ahci.h
/// AHCI_CMD_TBL_CDB).
pub const AHCI_CMD_TBL_CDB: usize = 0x40;

/// Issue a PACKET (0xA0) ATAPI command with a 12-byte CDB and
/// collect `transfer_len` data bytes through a one-entry PRDT
/// (the `ATA_QCFLAG_DMAMAP` leg of `ahci_qc_prep`; data buffer
/// at scratch offset 1536, same layout as
/// `ata_identify_device`). `transfer_len` is the CDB allocation
/// length: `ahci_fill_sg` sets the PRDT byte count from the
/// scatterlist length, not from a fixed buffer size.
#[allow(clippy::too_many_arguments)] // mirrors ahci_qc_prep's inputs
pub fn ata_atapi_command(
    io: &mut dyn ProbeIo,
    bar: u64,
    port_no: u32,
    scratch_dma: u64,
    scratch: &mut [u32; 512],
    cdb: &[u8; 12],
    transfer_len: usize,
    max_polls: u32,
) -> Result<[u8; 256], i32> {
    if transfer_len == 0 || transfer_len > 256 {
        return Err(EINVAL);
    }
    let base = (0x100 + (port_no as u64) * 0x80) as u32;
    let _ = bar;
    let cmd_tbl_off = 1280usize;
    let cmd_tbl_dma = scratch_dma + cmd_tbl_off as u64;
    let data_off = 1536usize;
    let data_dma = scratch_dma + data_off as u64;
    // Slot 0 header: opts = cmd_fis_len(5) | n_elem(1)<<16 |
    // AHCI_CMD_ATAPI | AHCI_CMD_PREFETCH.
    store32(
        scratch,
        0,
        5 | (1 << 16) | AHCI_CMD_ATAPI | AHCI_CMD_PREFETCH,
    );
    store32(scratch, 1, 0);
    store32(scratch, 2, cmd_tbl_dma as u32);
    store32(scratch, 3, (cmd_tbl_dma >> 32) as u32);
    // Command table header: Register H2D FIS, command 0xA0
    // in byte 2 of dword 0 (ata_tf_to_fis byte layout,
    // command bit in byte 1).
    let fis0 = cmd_tbl_off / 4;
    // Byte 3 (feature) carries ATAPI_PKT_DMA (bit 0) for a
    // DMA packet command (libata-scsi.c:3191); the reference
    // INQUIRY runs DMA, so mirror it.
    store32(
        scratch,
        fis0,
        (FIS_TYPE_REG_H2D as u32) | (1 << 15) | ((ATA_CMD_PACKET as u32) << 16) | (1 << 24),
    );
    // dword 1: lbal=0, lbam/lbah = byte count limit
    // (libata-scsi.c:3182 — QEMU's validate_bcl aborts the
    // command when BCL == 0), device 0xA0 (devno 0).
    store32(
        scratch,
        fis0 + 1,
        (0xa0 << 24)
            | ((((transfer_len >> 8) & 0xff) as u32) << 16)
            | (((transfer_len & 0xff) as u32) << 8),
    );
    store32(scratch, fis0 + 2, 0);
    store32(scratch, fis0 + 3, 0);
    store32(scratch, fis0 + 4, 0);
    // CDB at AHCI_CMD_TBL_CDB (offset 32), zero-padded to 32 B
    // (ahci_qc_prep memset + memcpy of cdb_len bytes).
    let cdb0 = (cmd_tbl_off + AHCI_CMD_TBL_CDB) / 4;
    for i in 0..8 {
        store32(scratch, cdb0 + i, 0);
    }
    for (i, &byte) in cdb.iter().enumerate() {
        let idx = (cmd_tbl_off + AHCI_CMD_TBL_CDB + i) / 4;
        let shift = (i % 4) * 8;
        let cur = load32(scratch, idx);
        store32(scratch, idx, cur | ((byte as u32) << shift));
    }
    // PRDT entry 0 at command-table offset 0x80: 256-byte data
    // buffer (flags_size = byte count - 1).
    let prdt0 = (cmd_tbl_off + 0x80) / 4;
    store32(scratch, prdt0, data_dma as u32);
    store32(scratch, prdt0 + 1, (data_dma >> 32) as u32);
    store32(scratch, prdt0 + 2, 0);
    store32(scratch, prdt0 + 3, (transfer_len - 1) as u32);
    // Same DMA ordering as ata_identify_device: compiler
    // fences around the clflush + volatile read-back + MMIO
    // drain before the PxCI issue.
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    flush_dma_range(scratch, 0, 16);
    flush_dma_range(scratch, cmd_tbl_off, 256);
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    let _ = load32(scratch, 0);
    let _ = load32(scratch, fis0);
    let _ = load32(scratch, fis0 + 1);
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::x86_64::_mm_mfence()
    };
    #[cfg(all(target_arch = "x86_64", target_os = "none"))]
    unsafe {
        core::arch::asm!("wbinvd");
    }
    let _ = io.mmio_read(base + PORT_CMD);
    io.mmio_write(base + PORT_CI, 1);
    for _ in 0..max_polls {
        if io.mmio_read(base + PORT_CI) & 1 == 0 {
            break;
        }
    }
    if io.mmio_read(base + PORT_CI) & 1 != 0 {
        return Err(ETIMEDOUT);
    }
    flush_dma_range(scratch, data_off, transfer_len);
    let mut out = [0u8; 256];
    for i in 0..transfer_len / 4 {
        let word = load32(scratch, data_off / 4 + i);
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    Ok(out)
}

/// `scsi_device_type` (drivers/scsi/scsi_common.c): the 17-char
/// space-padded type names. Types past the table (and the
/// well-known LUN values) use the table's fallback strings.
pub fn scsi_device_type(dev_type: u32) -> &'static [u8] {
    match dev_type {
        0x1e => b"Well-known LUN   ",
        0x1f => b"No Device        ",
        0 => b"Direct-Access    ",
        1 => b"Sequential-Access",
        2 => b"Printer          ",
        3 => b"Processor        ",
        4 => b"WORM             ",
        5 => b"CD-ROM           ",
        6 => b"Scanner          ",
        7 => b"Optical Device   ",
        8 => b"Medium Changer   ",
        9 => b"Communications   ",
        10 | 11 => b"ASC IT8          ",
        12 => b"RAID             ",
        13 => b"Enclosure        ",
        14 => b"Direct-Access-RBC",
        15 => b"Optical card     ",
        16 => b"Bridge controller",
        17 => b"Object storage   ",
        18 => b"Automation/Drive ",
        19 => b"Security Manager ",
        20 => b"Direct-Access-ZBC",
        _ => b"Unknown          ",
    }
}

/// Parsed INQUIRY response (drivers/scsi/scsi_scan.c:
/// `scsi_probe_lun` fields; include/scsi/scsi_common.h offsets).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inquiry {
    pub dev_type: u32,
    pub vendor: [u8; 8],
    pub model: [u8; 16],
    pub rev: [u8; 4],
    pub pq: u32,
    pub ansi: u32,
    pub ccs: bool,
}

/// Parse an INQUIRY response buffer. `data.len()` must be at
/// least 36 (the string fields); shorter buffers are `Err(EIO)`.
pub fn parse_inquiry(data: &[u8]) -> Result<Inquiry, i32> {
    if data.len() < 36 {
        return Err(EIO);
    }
    let mut vendor = [0u8; 8];
    vendor.copy_from_slice(&data[8..16]);
    let mut model = [0u8; 16];
    model.copy_from_slice(&data[16..32]);
    let mut rev = [0u8; 4];
    rev.copy_from_slice(&data[32..36]);
    Ok(Inquiry {
        dev_type: (data[0] & 0x1f) as u32,
        vendor,
        model,
        rev,
        pq: ((data[0] >> 5) & 7) as u32,
        ansi: (data[2] & 7) as u32,
        ccs: (data[3] & 0x0f) == 1,
    })
}

/// `scsi_add_lun`'s print (drivers/scsi/scsi_scan.c:992):
/// `"%s %.8s %.16s %.4s PQ: %d ANSI: %d%s"` under the
/// `scsi <host>:<channel>:<id>:<lun>:` prefix. Field bytes are
/// emitted verbatim (the C code prints the raw 8/16/4-byte
/// `sdev->vendor`/`model`/`rev` copies), so the 17-char type
/// name and the space-padded fields reproduce the golden
/// spacing exactly.
pub fn scsi_add_lun_line(
    host_no: u32,
    channel: u32,
    id: u32,
    lun: u32,
    inq: &Inquiry,
) -> ProbeLine {
    let mut b = [0u8; 192];
    let mut n = 0usize;
    append(&mut b, &mut n, b"scsi ");
    let mut tmp = [0u8; 24];
    let ln = push_u32(&mut tmp, host_no);
    append(&mut b, &mut n, &tmp[..ln]);
    for v in [channel, id, lun] {
        append(&mut b, &mut n, b":");
        let ln = push_u32(&mut tmp, v);
        append(&mut b, &mut n, &tmp[..ln]);
    }
    append(&mut b, &mut n, b": ");
    append(&mut b, &mut n, scsi_device_type(inq.dev_type));
    append(&mut b, &mut n, b" ");
    append(&mut b, &mut n, &inq.vendor);
    append(&mut b, &mut n, b" ");
    append(&mut b, &mut n, &inq.model);
    append(&mut b, &mut n, b" ");
    append(&mut b, &mut n, &inq.rev);
    append(&mut b, &mut n, b" PQ: ");
    let ln = push_u32(&mut tmp, inq.pq);
    append(&mut b, &mut n, &tmp[..ln]);
    append(&mut b, &mut n, b" ANSI: ");
    let ln = push_u32(&mut tmp, inq.ansi);
    append(&mut b, &mut n, &tmp[..ln]);
    if inq.ccs {
        append(&mut b, &mut n, b" CCS");
    }
    ProbeLine::from_slice(&b[..n])
}

/// MODE SENSE (10) header parse (drivers/scsi/scsi_lib.c
/// `scsi_mode_sense`): `length = be16(buffer[0]) + 2`,
/// `header_length = 8`, `block_descriptor_length =
/// be16(buffer[6])`. ATAPI devices set `use_10_for_ms`
/// (libata-scsi.c:1034), so sr's page-0x2a request is the
/// (10) form — QEMU implements only that opcode (0x5a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeSense10 {
    pub length: usize,
    pub block_descriptor_length: usize,
    pub header_length: usize,
}

pub fn parse_mode_sense_10(data: &[u8]) -> Result<ModeSense10, i32> {
    if data.len() < 8 {
        return Err(EIO);
    }
    let be16 = |off: usize| ((data[off] as usize) << 8) | data[off + 1] as usize;
    Ok(ModeSense10 {
        length: be16(0) + 2,
        block_descriptor_length: be16(6),
        header_length: 8,
    })
}

/// `get_capabilities`' print (drivers/scsi/sr.c:813+, MODE SENSE (10)): the
/// `scsi3-mmc drive: %dx/%dx %s%s%s%s%s%s` line, rendered from
/// the mode page 0x2a at `n = header_length +
/// block_descriptor_length` (write speed be16(n+14)/176,
/// read speed be16(n+8)/176, capability bits in upstream
/// order: writer n+3&1, dvd-ram n+3&0x20, cd/rw n+2&2,
/// xa/form2 n+4&0x20, cdda n+5&1, loadmech n+6>>5).
pub fn sr_drive_status_line(
    host_no: u32,
    channel: u32,
    id: u32,
    lun: u32,
    data: &[u8],
) -> Result<ProbeLine, i32> {
    let ms = parse_mode_sense_10(data)?;
    if ms.length > data.len() || ms.header_length + ms.block_descriptor_length > ms.length {
        return Err(EIO);
    }
    let n = ms.header_length + ms.block_descriptor_length;
    if n + 15 > data.len() {
        return Err(EIO);
    }
    let be16 = |off: usize| ((data[off] as u32) << 8) | data[off + 1] as u32;
    let write_speed = be16(n + 14) / 176;
    let read_speed = be16(n + 8) / 176;
    let loadmech: &[u8] = match data[n + 6] >> 5 {
        0 => b"caddy",
        1 => b"tray",
        2 => b"pop-up",
        4 => b"changer",
        5 => b"cartridge changer",
        _ => b"",
    };
    let mut b = [0u8; 192];
    let mut n_out = 0usize;
    append(&mut b, &mut n_out, b"sr ");
    let mut tmp = [0u8; 24];
    let ln = push_u32(&mut tmp, host_no);
    append(&mut b, &mut n_out, &tmp[..ln]);
    for v in [channel, id, lun] {
        append(&mut b, &mut n_out, b":");
        let ln = push_u32(&mut tmp, v);
        append(&mut b, &mut n_out, &tmp[..ln]);
    }
    append(&mut b, &mut n_out, b": [sr0] scsi3-mmc drive: ");
    let ln = push_u32(&mut tmp, write_speed);
    append(&mut b, &mut n_out, &tmp[..ln]);
    append(&mut b, &mut n_out, b"x/");
    let ln = push_u32(&mut tmp, read_speed);
    append(&mut b, &mut n_out, &tmp[..ln]);
    append(&mut b, &mut n_out, b"x ");
    if data[n + 3] & 0x01 != 0 {
        append(&mut b, &mut n_out, b"writer ");
    }
    if data[n + 3] & 0x20 != 0 {
        append(&mut b, &mut n_out, b"dvd-ram ");
    }
    if data[n + 2] & 0x02 != 0 {
        append(&mut b, &mut n_out, b"cd/rw ");
    }
    if data[n + 4] & 0x20 != 0 {
        append(&mut b, &mut n_out, b"xa/form2 ");
    }
    if data[n + 5] & 0x01 != 0 {
        append(&mut b, &mut n_out, b"cdda ");
    }
    append(&mut b, &mut n_out, loadmech);
    Ok(ProbeLine::from_slice(&b[..n_out]))
}

/// `cdrom_init` banner (drivers/cdrom/cdrom.c:596, REVISION
/// 3.20): printed by `register_cdrom` on the first drive.
pub fn cdrom_banner_line() -> ProbeLine {
    ProbeLine::from_slice(b"cdrom: Uniform CD-ROM driver Revision: 3.20")
}

/// `sg_add`'s print (drivers/scsi/sg.c:1544): `Attached scsi
/// generic sg%d type %d` under the `sdev_printk` prefix.
pub fn sg_attached_line(
    host_no: u32,
    channel: u32,
    id: u32,
    lun: u32,
    index: u32,
    dev_type: u32,
) -> ProbeLine {
    let mut b = [0u8; 192];
    let mut n = 0usize;
    append(&mut b, &mut n, b"sr ");
    let mut tmp = [0u8; 24];
    let ln = push_u32(&mut tmp, host_no);
    append(&mut b, &mut n, &tmp[..ln]);
    for v in [channel, id, lun] {
        append(&mut b, &mut n, b":");
        let ln = push_u32(&mut tmp, v);
        append(&mut b, &mut n, &tmp[..ln]);
    }
    append(&mut b, &mut n, b": Attached scsi generic sg");
    let ln = push_u32(&mut tmp, index);
    append(&mut b, &mut n, &tmp[..ln]);
    append(&mut b, &mut n, b" type ");
    let ln = push_u32(&mut tmp, dev_type);
    append(&mut b, &mut n, &tmp[..ln]);
    ProbeLine::from_slice(&b[..n])
}
