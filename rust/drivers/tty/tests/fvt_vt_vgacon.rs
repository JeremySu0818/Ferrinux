//! F.VTb host cells (design docs/design/fvt-vt-console.md §8 items
//! 1-2): an emulated std-VGA (CRTC/sequencer/graphics/attribute/
//! DAC register file + VRAM array with an EXACT access ledger)
//! driven through the FULL con_init era — the vgacon_startup
//! probe/palette legs, the shadow save, the csi_J VRAM fill, the
//! (device-inert) do_update_region walk, the switch restore, the
//! cursor ledgers and the object endstate. The ledger is asserted
//! as a COMPLETE, EXACT sequence (design §6 S-4: a port/VRAM write
//! outside the pinned ledger fails the cell).

use drivers_tty::vgacon::{self as vg, ScreenInfo, VgaIo};
use drivers_tty::vt::{self as vt, ConInitErr, DrvTag, VtCore};

// =====================================================================
// The emulated device (QEMU 11.1.4 std-VGA semantics for the
// register file; the attribute flip-flop modeled as the hardware
// contract).
// =====================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
enum Op {
    W(u16, u8),
    W16(u16, u16),
    R(u16),
    VR(usize),
    VW(usize, u16),
    Claim(String, u16, u16),
}

struct VgaDev {
    cr: [u8; 32],
    cr_idx: u8,
    attr: [u8; 32],
    attr_idx: u8,
    attr_index_phase: bool,
    pel_mask: u8,
    pel_ridx: u8,
    pel_rbyte: usize,
    pel_widx: u8,
    pel_wbyte: usize,
    pel: [u8; 768],
    vram: Vec<u16>,
    ops: Vec<Op>,
}

const VRAM_WORDS: usize = 0x1000; // 0x8000 bytes

impl VgaDev {
    /// Initial state: a boot-era register file. The 0x0A/0x0B
    /// CURSOR registers carry the upper mask bits (0x60) so the
    /// read-modify-write masks (0xC0/0xE0) are OBSERVABLY proven
    /// preserved (the pinned QEMU/SeaBIOS values for the live
    /// family are measured and recorded at the payload spot-boot in
    /// F.VTd — the cell asserts the semantics independent of the
    /// absolute inb returns; the payload gates assert the absolute
    /// live values).
    fn new_boot() -> Self {
        let mut cr = [0u8; 32];
        cr[0x0C] = 0xAA; // stale origin words (must be rewritten 0)
        cr[0x0D] = 0xBB;
        cr[0x0E] = 0x11; // stale cursor words
        cr[0x0F] = 0x22;
        cr[0x0A] = 0x68; // (0x60 mask bits | 0x08 start)
        cr[0x0B] = 0x6F; // (0x60 mask bits | 0x0F end)
        VgaDev {
            cr,
            cr_idx: 0,
            attr: [0; 32],
            attr_idx: 0,
            attr_index_phase: true,
            pel_mask: 0xFF,
            pel_ridx: 0,
            pel_rbyte: 0,
            pel_widx: 0,
            pel_wbyte: 0,
            pel: [0; 768],
            // "boot content": ordered, distinguishable words.
            vram: (0..VRAM_WORDS)
                .map(|i| (i as u16).wrapping_mul(31).wrapping_add(0x0F00))
                .collect(),
            ops: Vec::new(),
        }
    }

    /// The saved first two VRAM words (the probe's saved1/saved2 —
    /// assert the probe restores them at the end).
    fn vram_words(&self) -> (u16, u16) {
        (self.vram[0], self.vram[1])
    }
}

impl VgaIo for VgaDev {
    fn in8(&mut self, addr: u16) -> u8 {
        self.ops.push(Op::R(addr));
        match addr {
            0x3D5 => self.cr[(self.cr_idx & 0x1F) as usize],
            0x3CC => 0x00,
            0x3C1 => self.attr[(self.attr_idx & 0x1F) as usize],
            0x3C6 => {
                // Real VGA / QEMU: the index register addresses a
                // 256-entry palette; the internal pointer walks the
                // 768-byte RAM (entry*3) with auto-increment.
                let v = self.pel[self.pel_rbyte];
                self.pel_rbyte = (self.pel_rbyte + 1) % 768;
                self.pel_ridx = ((self.pel_rbyte / 3) & 0xFF) as u8;
                v
            }
            0x3C7 => self.pel_ridx,
            0x3DA => {
                self.attr_index_phase = true; // input status 1 resets
                0x00
            }
            _ => 0x00,
        }
    }
    fn out8(&mut self, addr: u16, v: u8) {
        self.ops.push(Op::W(addr, v));
        match addr {
            0x3D4 => self.cr_idx = v & 0x1F,
            0x3D5 => self.cr[(self.cr_idx & 0x1F) as usize] = v,
            0x3C0 => {
                if self.attr_index_phase {
                    self.attr_idx = v & 0x3F;
                    self.attr_index_phase = false;
                } else {
                    let i = (self.attr_idx & 0x1F) as usize;
                    self.attr[i] = v;
                    self.attr_index_phase = true;
                }
            }
            0x3C6 => self.pel_mask = v,
            0x3C7 => {
                self.pel_ridx = v;
                self.pel_rbyte = v as usize * 3;
            }
            0x3C8 => {
                self.pel_widx = v;
                self.pel_wbyte = v as usize * 3;
                // QEMU clears the addressed entry on the index
                // write (guest-visible; the kernel always rewrites
                // all three components immediately after).
                for k in 0..3 {
                    self.pel[v as usize * 3 + k] = 0;
                }
            }
            0x3C9 => {
                self.pel[self.pel_wbyte] = v;
                self.pel_wbyte = (self.pel_wbyte + 1) % 768;
                self.pel_widx = ((self.pel_wbyte / 3) & 0xFF) as u8;
            }
            _ => {}
        }
    }
    fn out16(&mut self, addr: u16, v: u16) {
        self.ops.push(Op::W16(addr, v));
        // QEMU splits the word access to the 2-port region into the
        // index/data byte pair (index port gets the LOW byte = the
        // CRTC register number, data port the HIGH).
        self.cr_idx = (v & 0xFF) as u8 & 0x1F;
        self.cr[(self.cr_idx & 0x1F) as usize] = (v >> 8) as u8;
    }
    fn vram_rd16(&mut self, off: usize) -> u16 {
        self.ops.push(Op::VR(off));
        self.vram[off / 2]
    }
    fn vram_wr16(&mut self, off: usize, val: u16) {
        self.ops.push(Op::VW(off, val));
        self.vram[off / 2] = val;
    }
    fn claim_ioport(&mut self, name: &[u8], start: u16, end: u16) {
        self.ops.push(Op::Claim(
            core::str::from_utf8(name).unwrap().to_string(),
            start,
            end,
        ));
    }
}

/// Assert two op ledgers are identical; on mismatch print a window
/// around the FIRST divergence (full-Vec asserts over 8000-entry
/// ledgers are unreadable in terminal output).
fn assert_ops_eq(got: &[Op], want: &[Op], ctx: &str) {
    let n = got.len().min(want.len());
    for i in 0..n {
        if got[i] != want[i] {
            let g = &got[i..(i + 6).min(got.len())];
            let w = &want[i..(i + 6).min(want.len())];
            panic!(
                "{ctx}: ops[{i}] divergence\n  got  {g:?}\n  want {w:?}\n  (counts got {} want {})",
                got.len(),
                want.len()
            );
        }
    }
    assert_eq!(got.len(), want.len(), "{ctx}: op count");
}

fn golden_si() -> ScreenInfo {
    // The pinned zeropage family (SeaBIOS 80x25 text under QEMU q35;
    // the payload reads these LIVE — these values are the host-cell
    // stand-in for the documented contract, mode 3 color text,
    // isVGA 0x03 (not 0 → VGAC arm), ega_bx 0x1a (bx&0xff != 0x10),
    // points 16, flags 0 (VIDEO_FLAGS_NOCURSOR absent), origin
    // 0,0).
    ScreenInfo {
        orig_x: 0,
        orig_y: 0,
        orig_video_mode: 3,
        orig_video_cols: 80,
        flags: 0,
        orig_video_ega_bx: 0x1A,
        orig_video_lines: 25,
        orig_video_isvga: 0x03,
        orig_video_points: 16,
    }
}

// =====================================================================
// Cell 1 — the setup-era install leg (idempotence per :1217-1221).
// =====================================================================

#[test]
fn register_screen_installs_once() {
    let mut vga = vg::VgaCon::new();
    assert!(!vga.installed);
    let mut si2 = golden_si();
    si2.orig_video_cols = 90;
    vg::register_screen(&mut vga, golden_si());
    assert!(vga.installed);
    assert_eq!(vga.si.unwrap().orig_video_cols, 80);
    vg::register_screen(&mut vga, si2); // second call is a no-op
    assert_eq!(vga.si.unwrap().orig_video_cols, 80);
}

// =====================================================================
// Cell 2 — the no_vga refusal paths run with ZERO device traffic.
// =====================================================================

#[test]
fn startup_refusals_touch_nothing() {
    let cases: Vec<(ScreenInfo, vg::StartupRefused)> = vec![
        (
            ScreenInfo {
                orig_video_isvga: vg::VIDEO_TYPE_VLFB as u8,
                ..golden_si()
            },
            vg::StartupRefused::VesaLfb,
        ),
        (
            ScreenInfo {
                orig_video_isvga: vg::VIDEO_TYPE_EFI as u8,
                ..golden_si()
            },
            vg::StartupRefused::EfiFb,
        ),
        (
            ScreenInfo {
                orig_video_lines: 0,
                ..golden_si()
            },
            vg::StartupRefused::ZeroLines,
        ),
        (
            ScreenInfo {
                orig_video_cols: 0,
                ..golden_si()
            },
            vg::StartupRefused::ZeroCols,
        ),
        (
            ScreenInfo {
                orig_video_mode: 0x6A,
                ..golden_si()
            },
            vg::StartupRefused::Vga16Mode,
        ),
    ];
    for (si, want) in cases {
        let mut vga = vg::VgaCon::new();
        vg::register_screen(&mut vga, si);
        let mut dev = VgaDev::new_boot();
        let got = vg::startup(&mut vga, &mut dev);
        assert_eq!(got.err(), Some(want), "si {si:?}");
        assert!(dev.ops.is_empty(), "refusal touched the device");
    }
    // conswitchp NULL → con_init refuses before ANY leg.
    let mut vt_core = VtCore::new();
    let mut vga = vg::VgaCon::new();
    let mut dev = VgaDev::new_boot();
    assert_eq!(
        vt::con_init(&mut vt_core, &mut vga, &mut dev, &mut time_timer::wheel::TimerWheel::new()).err(),
        Some(ConInitErr::ConsWithpMissing)
    );
    assert!(dev.ops.is_empty());
}

// =====================================================================
// Cell 3 — vgacon_startup's EXACT device ledger on the golden
// family (claim, attribute normalize, DAC restore, VRAM probe) +
// the state endstate.
// =====================================================================

#[test]
fn startup_golden_ledger_exact() {
    let mut vga = vg::VgaCon::new();
    vg::register_screen(&mut vga, golden_si());
    let mut dev = VgaDev::new_boot();
    let (saved1, saved2) = dev.vram_words();
    let desc = vg::startup(&mut vga, &mut dev).expect("golden registers");
    assert_eq!(desc, b"VGA+");
    assert_eq!(vga.video_type, vg::VIDEO_TYPE_VGAC);
    assert!(vga.can_do_color);
    assert_eq!(vga.vram_size, 0x8000);
    assert_eq!((vga.port_reg, vga.port_val), (0x3D4, 0x3D5));
    assert_eq!(vga.font_height, 16);
    assert_eq!(vga.scan_lines, 400);
    assert_eq!(vga.xres, 640);
    assert_eq!(vga.yres, 400);
    assert!(vga.hardscroll_enabled); // :360 (user default true)

    // Build the EXACT expected ledger.
    let mut want: Vec<Op> = vec![Op::Claim("vga+".into(), 0x3C0, 0x3DF)];
    for i in 0..16u8 {
        want.push(Op::R(0x3DA));
        want.push(Op::W(0x3C0, i));
        want.push(Op::W(0x3C0, i));
    }
    want.push(Op::W(0x3C0, 0x20));
    for i in 0..16usize {
        want.push(Op::W(0x3C8, vg::COLOR_TABLE[i]));
        want.push(Op::W(0x3C9, vg::DEFAULT_RED[i]));
        want.push(Op::W(0x3C9, vg::DEFAULT_GRN[i]));
        want.push(Op::W(0x3C9, vg::DEFAULT_BLU[i]));
    }
    // The VRAM probe (:335-357) at the live seed.
    want.extend_from_slice(&[
        Op::VR(0),
        Op::VR(2),
        Op::VW(0, 0xAA55),
        Op::VW(2, 0x55AA),
        Op::VR(0),
        Op::VR(2),
        Op::VW(0, 0x55AA),
        Op::VW(2, 0xAA55),
        Op::VR(0),
        Op::VR(2),
        Op::VW(0, saved1),
        Op::VW(2, saved2),
    ]);
    assert_ops_eq(&dev.ops, &want, "startup ledger");

    // Device endstate: the 16 palette registers normalized, the DAC
    // restored through color_table.
    for i in 0..16usize {
        assert_eq!(dev.attr[i], i as u8, "attr[{i}]");
        assert_eq!(dev.pel[vg::COLOR_TABLE[i] as usize * 3], vg::DEFAULT_RED[i]);
        assert_eq!(
            dev.pel[vg::COLOR_TABLE[i] as usize * 3 + 1],
            vg::DEFAULT_GRN[i]
        );
        assert_eq!(
            dev.pel[vg::COLOR_TABLE[i] as usize * 3 + 2],
            vg::DEFAULT_BLU[i]
        );
    }
    assert_eq!(dev.vram_words(), (saved1, saved2), "probe restore");
}

// =====================================================================
// Cell 4 — THE golden era: con_init over the full device, EXACT
// total ledger + object/device endstate (design §10).
// =====================================================================

#[test]
fn con_init_golden_total_ledger_and_endstate() {
    let mut vga = vg::VgaCon::new();
    vg::register_screen(&mut vga, golden_si());
    let mut vt_core = VtCore::new();
    vt_core.conswitchp = Some(DrvTag::Vga);
    let mut dev = VgaDev::new_boot();
    let (saved1, saved2) = dev.vram_words();
    let seed: Vec<u16> = dev.vram.clone();
    let init0a = 0x68u8;
    let init0b = 0x6Fu8;

    let line = vt::con_init(&mut vt_core, &mut vga, &mut dev, &mut time_timer::wheel::TimerWheel::new()).expect("golden con_init");
    assert!(line.can_do_color);
    assert_eq!(line.desc, b"VGA+");
    assert_eq!((line.cols, line.rows), (80, 25));

    // ---- the COMPLETE ledger, in absolute order ----
    let mut want: Vec<Op> = Vec::new();
    // [A] vgacon_startup (cell 3's sequence verbatim).
    want.push(Op::Claim("vga+".into(), 0x3C0, 0x3DF));
    for i in 0..16u8 {
        want.push(Op::R(0x3DA));
        want.push(Op::W(0x3C0, i));
        want.push(Op::W(0x3C0, i));
    }
    want.push(Op::W(0x3C0, 0x20));
    for i in 0..16usize {
        want.push(Op::W(0x3C8, vg::COLOR_TABLE[i]));
        want.push(Op::W(0x3C9, vg::DEFAULT_RED[i]));
        want.push(Op::W(0x3C9, vg::DEFAULT_GRN[i]));
        want.push(Op::W(0x3C9, vg::DEFAULT_BLU[i]));
    }
    want.extend_from_slice(&[
        Op::VR(0),
        Op::VR(2),
        Op::VW(0, 0xAA55),
        Op::VW(2, 0x55AA),
        Op::VR(0),
        Op::VR(2),
        Op::VW(0, 0x55AA),
        Op::VW(2, 0xAA55),
        Op::VR(0),
        Op::VR(2),
        Op::VW(0, saved1),
        Op::VW(2, saved2),
    ]);
    // [B] the vc loop: NO device legs (invisible gate on
    // set_origin/reset_palette — asserted by ledger absence).
    // [C] the explicit set_origin (:3900): write_vga(12,0).
    want.push(Op::W16(0x3D4, 0x000C)); // CR[0x0C] <- 0 (hi byte)
    want.push(Op::W16(0x3D4, 0x000D)); // CR[0x0D] <- 0
                                       // [D] save_screen: shadow <- VRAM 2000 words.
    for w in 0..2000usize {
        want.push(Op::VR(w * 2));
    }
    // gotoxy: state only. [E] csi_J(CURSOR_TO_END): VRAM erase fill
    // (pos = origin + 0 here; 2000 words 0x0720) ...
    for w in 0..2000usize {
        want.push(Op::VW(w * 2, 0x0720));
    }
    // ... + the do_update_region read walk (vt.c:637-651): EACH of
    // the 25 line iterations runs the outer for(;;) header — a
    // fresh attrib read at the line start — then one compare read
    // per column (word 0 of the line read a SECOND time). All
    // attrs are uniform (0x07) so no :647 transition re-reads.
    // con_putcs EMPTY -> no writes. 25*(1+80) = 2025 reads.
    for r in 0..25usize {
        want.push(Op::VR(r * 160)); // :638 outer attrib read
        for c in 0..80usize {
            want.push(Op::VR(r * 160 + c * 2)); // :641 compare
        }
    }
    // [F] update_screen:
    // hide_cursor: write_vga(14, 0) + set_cursor_size(31,30).
    want.push(Op::W16(0x3D4, 0x000E));
    want.push(Op::W16(0x3D4, 0x000F));
    want.push(Op::W(0x3D4, 0x0A));
    want.push(Op::R(0x3D5));
    want.push(Op::W(0x3D4, 0x0B));
    want.push(Op::R(0x3D5));
    want.push(Op::W(0x3D4, 0x0A));
    want.push(Op::W(0x3D5, (init0a & 0xC0) | 31));
    want.push(Op::W(0x3D4, 0x0B));
    want.push(Op::W(0x3D5, (init0b & 0xE0) | 30));
    // set_origin #2 (redraw_screen).
    want.push(Op::W16(0x3D4, 0x000C));
    want.push(Op::W16(0x3D4, 0x000D));
    // vgacon_switch: the 2000-word shadow -> VRAM restore (the seed
    // content).
    for (w, word) in seed.iter().enumerate().take(2000) {
        want.push(Op::VW(w * 2, *word));
    }
    // set_palette: 0x3C6 mask + the 64-entry DAC stream from the vc
    // palette (>>2).
    want.push(Op::W(0x3C6, 0xFF));
    for i in 0..16usize {
        want.push(Op::W(0x3C8, vg::COLOR_TABLE[i]));
        want.push(Op::W(0x3C9, vg::DEFAULT_RED[i] >> 2));
        want.push(Op::W(0x3C9, vg::DEFAULT_GRN[i] >> 2));
        want.push(Op::W(0x3C9, vg::DEFAULT_BLU[i] >> 2));
    }
    // set_cursor: write_vga(14, 0) + set_cursor_size(h-3, h-2) =
    // (13, 14) at cell_height 16.
    want.push(Op::W16(0x3D4, 0x000E));
    want.push(Op::W16(0x3D4, 0x000F));
    want.push(Op::W(0x3D4, 0x0A));
    want.push(Op::R(0x3D5));
    want.push(Op::W(0x3D4, 0x0B));
    want.push(Op::R(0x3D5));
    want.push(Op::W(0x3D4, 0x0A));
    want.push(Op::W(0x3D5, (init0a & 0xC0) | 13));
    want.push(Op::W(0x3D4, 0x0B));
    want.push(Op::W(0x3D5, (init0b & 0xE0) | 14));

    assert_ops_eq(&dev.ops, &want, "con_init TOTAL ledger");

    // ---- device endstate ----
    assert_eq!((dev.cr[0x0C], dev.cr[0x0D]), (0, 0), "CR start addr");
    assert_eq!((dev.cr[0x0E], dev.cr[0x0F]), (0, 0), "CR cursor pos");
    assert_eq!(
        dev.cr[0x0A],
        (init0a & 0xC0) | 13,
        "CR cursor start (RMW mask preserved)"
    );
    assert_eq!(dev.cr[0x0B], (init0b & 0xE0) | 14, "CR cursor end");
    {
        let mism: Vec<(usize, u16, u16)> = dev.vram[0..2000]
            .iter()
            .zip(seed.iter())
            .enumerate()
            .filter_map(|(i, (a, b))| if a != b { Some((i, *a, *b)) } else { None })
            .collect();
        assert!(
            mism.is_empty(),
            "VRAM != boot content: {} mismatches, first 8: {:?}",
            mism.len(),
            &mism[..mism.len().min(8)]
        );
    }
    assert_eq!(dev.pel_mask, 0xFF);

    // ---- object endstate ----
    let slot = &vt_core.registered[0];
    assert_eq!(slot.con, Some(DrvTag::Vga));
    assert_eq!(slot.desc, b"VGA+");
    assert_eq!(slot.flag, vt::CON_DRIVER_FLAG_INIT);
    assert_eq!((slot.first, slot.last), (0, 62));
    assert!(vt_core.registered[1..].iter().all(|s| s.con.is_none()));
    assert!(vt_core
        .con_driver_map
        .iter()
        .all(|m| *m == Some(DrvTag::Vga)));
    assert_eq!(vt_core.fg_console, 0);
    assert_eq!(vt_core.master_display_fg, Some(0));
    assert!(vt_core.con_is_visible());

    let vc = &vt_core.vc;
    assert_eq!(vc.vc_num, 0);
    assert_eq!(vc.vc_mode, vt::KD_TEXT);
    assert_eq!((vc.vc_cols, vc.vc_rows), (80, 25));
    assert_eq!(vc.vc_size_row, 160);
    assert_eq!(vc.vc_screenbuf_size, 4000);
    assert_eq!(vc.vc_cell_height, 16);
    assert_eq!(vc.vc_scan_lines, 400);
    assert!(vc.vc_can_do_color);
    assert_eq!(vc.vc_complement_mask, 0x7700);
    assert_eq!(vc.vc_hi_font_mask, 0);
    assert_eq!(
        (vc.vc_origin, vc.vc_visible_origin),
        (vg::VGA_VRAM_BASE, vg::VGA_VRAM_BASE)
    );
    assert_eq!(vc.vc_scr_end, vg::VGA_VRAM_BASE + 4000);
    assert_eq!(vc.vc_pos, vg::VGA_VRAM_BASE);
    assert_eq!(
        vc.vc_video_erase_char, 0x0720,
        "erase char (' ' | attr 07 << 8)"
    );
    assert_eq!(vc.vc_cursor_type, vt::CUR_DEFAULT);
    assert_eq!(vc.vc_deccm, 1, "cursor default (flags NOCURSOR absent)");
    assert!(vc.vc_decawm);
    assert!(vc.vc_utf);
    assert_eq!(
        vc.state.gx_charset,
        [vt::LAT1_MAP as u8, vt::GRAF_MAP as u8]
    );
    assert_eq!(vc.vc_translate, vt::LAT1_MAP);
    assert_eq!(vc.vc_state, vt::ESNORMAL);
    assert_eq!(vc.vc_priv, vt::EPECMA);
    assert_eq!(vc.vc_def_color, 7);
    assert_eq!(vc.vc_ulcolor, 3);
    assert_eq!(vc.vc_itcolor, 2);
    assert_eq!(vc.vc_halfcolor, 0x08);
    for j in 0..16usize {
        assert_eq!(vc.vc_palette[j * 3], vg::DEFAULT_RED[j] as u16);
        assert_eq!(vc.vc_palette[j * 3 + 1], vg::DEFAULT_GRN[j] as u16);
        assert_eq!(vc.vc_palette[j * 3 + 2], vg::DEFAULT_BLU[j] as u16);
    }
    // tab stops: every 8th of 256.
    let set: Vec<usize> = (0..vt::VC_TABSTOPS_COUNT)
        .filter(|i| vc.vc_tab_stop[i / 64] >> (i % 64) & 1 == 1)
        .collect();
    assert_eq!(set, (0..32).map(|i| i * 8).collect::<Vec<_>>());
    assert_eq!(vc.vc_bell_pitch, 750);
    assert_eq!(vc.vc_bell_duration, 125);
    assert_eq!(vc.vc_cur_blink_ms, 200);
    assert_eq!(vc.saved_state, vc.state);
    // vgacon state endstate:
    assert_eq!((vga.cursor_lastfrom, vga.cursor_lastto), (13, 14));
    assert_eq!((vga.num_cols, vga.num_lines), (80, 25));
    assert_eq!(vga.rolled_over, 0);
    assert!(vga.bootup_console);
    assert_eq!(vga.global_cursor_default, 1);
    // the shadow holds the boot content (save_screen; csi_J hit
    // VRAM, not the shadow).
    assert_eq!(&vc.vc_screenbuf[0..2000], &seed[0..2000]);
}

// =====================================================================
// Cell 5 — the orig_x/orig_y leg: non-zero boot origin shifts the
// csi_J window and the CR cursor pair (write_vga byte order:
// CR[0x0E] gets the HIGH byte, CR[0x0F] the LOW).
// =====================================================================

#[test]
fn con_init_boot_origin_window() {
    let mut si = golden_si();
    si.orig_x = 37;
    si.orig_y = 4;
    let mut vga = vg::VgaCon::new();
    vg::register_screen(&mut vga, si);
    let mut vt_core = VtCore::new();
    vt_core.conswitchp = Some(DrvTag::Vga);
    let mut dev = VgaDev::new_boot();
    vt::con_init(&mut vt_core, &mut vga, &mut dev, &mut time_timer::wheel::TimerWheel::new()).unwrap();

    let vc = &vt_core.vc;
    assert_eq!((vc.state.x, vc.state.y), (37, 4));
    assert_eq!(vc.vc_pos, vg::VGA_VRAM_BASE + 160 * 4 + 2 * 37);
    let pos_word = 80 * 4 + 37; // 357 = 0x0165
                                // csi_J cleared from the origin onward during the [E]-[F]
                                // window; the [F] switch leg then restored ALL words (final
                                // state == seed), so the observable is the LEDGER: the erase
                                // stream covers exactly (2000 - pos_word) words starting at the
                                // origin.
    let erases = dev
        .ops
        .iter()
        .filter(|o| matches!(o, Op::VW(off, 0x0720) if *off >= 2 * pos_word))
        .count();
    assert_eq!(erases, 2000 - pos_word);
    assert_eq!(
        (dev.cr[0x0E], dev.cr[0x0F]),
        ((pos_word >> 8) as u8, (pos_word & 0xFF) as u8)
    );
}

// =====================================================================
// Cell 6 — the cursor memo: the second same-size call writes CR
// 0x0E/0x0F again but touches 0x0A/0x0B only once per size.
// =====================================================================

#[test]
fn cursor_memo_dedups_size_programming() {
    let mut vga = vg::VgaCon::new();
    vg::register_screen(&mut vga, golden_si());
    vga.video_type = vg::VIDEO_TYPE_VGAC;
    vga.port_reg = 0x3D4;
    vga.port_val = 0x3D5;
    let mut dev = VgaDev::new_boot();
    let mut vc = vt::VcData::zeroed();
    vc.vc_mode = vt::KD_TEXT;
    vc.vc_pos = vg::VGA_VRAM_BASE + 2 * 5;
    vc.vc_cell_height = 16;
    vc.vc_cursor_type = vt::CUR_BLOCK; // default arm -> (1, h)

    vg::vgacon_cursor(&mut vga, &mut dev, &vc, true);
    let n1 = dev.ops.len();
    vg::vgacon_cursor(&mut vga, &mut dev, &vc, true);
    let n2 = dev.ops.len();
    // Second call: only the two W16 cursor-position writes (the
    // size programming memo-skipped).
    assert_eq!(n2 - n1, 2, "memo skipped the size RMW");
    assert_eq!((vga.cursor_lastfrom, vga.cursor_lastto), (1, 16));
    assert_eq!(dev.cr[0x0A], (0x68 & 0xC0) | 1);
    assert_eq!(dev.cr[0x0B], 0x60 | 16); // to=16: (cure & 0xE0) | 16
    assert_eq!((dev.cr[0x0E], dev.cr[0x0F]), (0, 5));
}

// =====================================================================
// Cell 7 — do_update_region attribute-run walk: mixed ATTRIBUTES
// (the &0xff00 half) split runs — the empty putcs dispatch still
// consumes one run each; the returned run count is the model
// observability of the C con_putcs dispatches (C itself returns
// void). The walk must run in VRAM space: shadow-addressed reads
// are plain memory (scr_readw on the shadow buffer) and produce NO
// device ops, exactly as in C.
// =====================================================================

#[test]
fn do_update_region_run_walk() {
    let mut vt_core = VtCore::new();
    vt_core.conswitchp = Some(DrvTag::Vga);
    let mut dev = VgaDev::new_boot();
    {
        let vc = &mut vt_core.vc;
        vc.vc_cols = 10;
        vc.vc_rows = 2;
        vc.vc_size_row = 20;
        vc.vc_screenbuf_size = 40;
        vc.vc_origin = vg::VGA_VRAM_BASE;
        vc.vc_visible_origin = vg::VGA_VRAM_BASE;
        vc.vc_scr_end = vg::VGA_VRAM_BASE + 40;
    }
    // The region = 20 words: 7 words attr 0x07, then attr 0x09 to
    // the end (character half irrelevant).
    for (i, w) in dev.vram.iter_mut().enumerate().take(20) {
        *w = if i < 7 { 0x0741 } else { 0x0942 };
    }
    let runs = vt::do_update_region(&mut dev, &vt_core.vc, vg::VGA_VRAM_BASE, 20);
    // con_putcs dispatches: line 0 splits at word 7 (runs 7+3),
    // line 1 is all-0x09 (run 10) -> THREE runs.
    assert_eq!(runs, 3, "three attribute runs");
    // Read stream: line 0 = 1 outer attrib + 10 compares + the
    // :647 fresh re-read at the transition word (12); line 1 =
    // 1 outer attrib + 10 compares (11).
    let reads = dev.ops.iter().filter(|o| matches!(o, Op::VR(_))).count();
    assert_eq!(reads, 12 + 11, "read stream");
    assert!(
        dev.ops.iter().all(|o| matches!(o, Op::VR(_))),
        "no device writes from putcs"
    );
}
