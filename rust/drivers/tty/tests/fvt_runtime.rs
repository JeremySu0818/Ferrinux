//! F.VT runtime-layer host cells: `vc_allocate` / `con_install` /
//! `con_shutdown` / `con_cleanup` (vt.c:1086-1145, :3742-3770,
//! :3792-3804) over the con_init-era fixture. The device is a
//! permissive std-VGA stand-in (register file + VRAM array); the
//! assertions are on the vc lifecycle state, not the port ledger.

use drivers_tty::vgacon::{self as vg, ScreenInfo, VgaIo};
use drivers_tty::vt::{self as vt, DrvTag, VcAllocErr, VtCore};

struct FakeVga {
    cr: [u8; 32],
    attr: [u8; 32],
    vram: Vec<u16>,
}

impl FakeVga {
    fn new() -> Self {
        let mut cr = [0u8; 32];
        cr[0x0C] = 0xAA;
        cr[0x0D] = 0xBB;
        cr[0x0E] = 0x11;
        cr[0x0F] = 0x22;
        cr[0x0A] = 0x68;
        cr[0x0B] = 0x6F;
        FakeVga {
            cr,
            attr: [0; 32],
            vram: vec![0x0F00; 0x1000],
        }
    }
}

impl VgaIo for FakeVga {
    fn in8(&mut self, addr: u16) -> u8 {
        match addr {
            0x3D5 => self.cr[0x0A], // CRTC readback for cursor regs (approx)
            0x3DA => 1,             // input status: display enable
            _ => 0,
        }
    }
    fn out8(&mut self, addr: u16, val: u8) {
        if addr == 0x3D5 {
            self.cr[0x0A] = val;
        }
    }
    fn out16(&mut self, _addr: u16, _val: u16) {}
    fn vram_rd16(&mut self, off: usize) -> u16 {
        self.vram.get(off / 2).copied().unwrap_or(0)
    }
    fn vram_wr16(&mut self, off: usize, val: u16) {
        if let Some(w) = self.vram.get_mut(off / 2) {
            *w = val;
        }
    }
    fn claim_ioport(&mut self, _name: &[u8], _start: u16, _end: u16) {}
}

fn golden_si() -> ScreenInfo {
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

fn con_init_fixture() -> (VtCore, vg::VgaCon, FakeVga) {
    let mut vga = vg::VgaCon::new();
    vg::register_screen(&mut vga, golden_si());
    let mut vt_core = VtCore::new();
    vt_core.conswitchp = Some(DrvTag::Vga);
    let mut dev = FakeVga::new();
    vt::con_init(&mut vt_core, &mut vga, &mut dev).expect("con_init");
    (vt_core, vga, dev)
}

#[test]
fn vc_allocate_console1_geometry_and_state() {
    let (mut vt_core, mut vga, mut dev) = con_init_fixture();
    vt::vc_allocate(&mut vt_core, &mut vga, &mut dev, 1).expect("vc_allocate(1)");
    let vc = vt_core.cons[1].as_ref().expect("console 1 allocated");
    assert_eq!(vc.vc_num, 1);
    assert_eq!((vc.vc_cols, vc.vc_rows), (80, 25));
    assert_eq!(vc.vc_size_row, 160);
    assert_eq!(vc.vc_screenbuf_size, 4000);
    assert!(vc.vc_can_do_color);
    assert_ne!(vc.vc_complement_mask, 0);
    assert_eq!(vc.vc_s_complement_mask, vc.vc_complement_mask);
    // vc_init(vc, 1) legs: shadow origin (not visible), reset state,
    // palette, def colors, tab stops.
    assert_eq!(vc.vc_origin, 0);
    assert_eq!(vc.vc_pos, 0);
    assert_eq!(vc.vc_mode, vt::KD_TEXT);
    assert_eq!(vc.vc_top, 0);
    assert_eq!(vc.vc_bottom, 25);
    assert_eq!(vc.vc_def_color, 7);
    assert_eq!(vc.vc_ulcolor, 3);
    assert_eq!(vc.vc_itcolor, 2);
    assert_eq!(vc.vc_halfcolor, 0x08);
    assert_eq!(vc.vc_state, vt::ESNORMAL);
    assert_eq!(vc.vc_deccm, 1); // global_cursor_default defaulted -1 -> 1
    assert!(vc.vc_utf);
    assert!(vc.vc_tab_stop[0] & 1 == 1); // tab stop at column 0
    assert!(vc.vc_tab_stop[0] & (1 << 8) == (1 << 8)); // column 8
    // The screenbuf was kzalloc-zeroed, then `vc_init(vc, 1)`'s
    // do_clear arm (reset_terminal -> csi_J(VISIBLE)) filled it
    // with the video erase char over vc_cols * vc_rows words.
    assert_ne!(vc.vc_video_erase_char, 0);
    assert!(
        vc.vc_screenbuf[..2000]
            .iter()
            .all(|&w| w == vc.vc_video_erase_char),
        "do_clear fills the 80x25 screen with the erase char"
    );
    // Console 0 is untouched and index 0 stays None in the table.
    assert!(vt_core.cons[0].is_none());
    assert_eq!(vt_core.vc.vc_num, 0);
}

#[test]
fn vc_allocate_idempotent_and_range() {
    let (mut vt_core, mut vga, mut dev) = con_init_fixture();
    assert_eq!(
        vt::vc_allocate(&mut vt_core, &mut vga, &mut dev, 63),
        Err(VcAllocErr::Enxio)
    );
    vt::vc_allocate(&mut vt_core, &mut vga, &mut dev, 2).expect("first alloc");
    // Second call on the same console is the `vc_cons[].d` hit: 0.
    vt::vc_allocate(&mut vt_core, &mut vga, &mut dev, 2).expect("second alloc idempotent");
    // Console 0 is the con_init allocation: also 0, no table entry.
    vt::vc_allocate(&mut vt_core, &mut vga, &mut dev, 0).expect("console 0 idempotent");
    assert!(vt_core.cons[0].is_none());
}

#[test]
fn con_install_shutdown_cleanup_lifecycle() {
    let (mut vt_core, mut vga, mut dev) = con_init_fixture();
    vt::con_install(&mut vt_core, &mut vga, &mut dev, 3).expect("con_install");
    assert!(vt_core.cons[3].is_some());
    assert!(vt_core.port_tty[3]);
    // Second install while the port still has a tty: -ERESTARTSYS.
    assert_eq!(
        vt::con_install(&mut vt_core, &mut vga, &mut dev, 3),
        Err(VcAllocErr::RestartSys)
    );
    // con_close is a no-op (defer to shutdown).
    vt::con_close(&mut vt_core, 3);
    assert!(vt_core.cons[3].is_some());
    assert!(vt_core.port_tty[3]);
    // con_shutdown clears the port tty; cleanup frees the vc.
    vt::con_shutdown(&mut vt_core, 3);
    assert!(!vt_core.port_tty[3]);
    assert!(vt_core.cons[3].is_some());
    vt::con_cleanup(&mut vt_core, 3);
    assert!(vt_core.cons[3].is_none());
    assert!(!vt_core.port_tty[3]);
    // Re-install after cleanup allocates fresh.
    vt::con_install(&mut vt_core, &mut vga, &mut dev, 3).expect("re-install");
    assert!(vt_core.cons[3].is_some());
    assert_eq!(vt_core.cons[3].as_ref().unwrap().vc_num, 3);
}

#[test]
fn vc_allocate_multiple_consoles_independent() {
    let (mut vt_core, mut vga, mut dev) = con_init_fixture();
    for n in 1..=5usize {
        vt::vc_allocate(&mut vt_core, &mut vga, &mut dev, n).unwrap();
        assert_eq!(vt_core.cons[n].as_ref().unwrap().vc_num, n);
    }
    // Freeing one leaves the others intact.
    vt::con_cleanup(&mut vt_core, 3);
    assert!(vt_core.cons[3].is_none());
    assert!(vt_core.cons[2].is_some());
    assert!(vt_core.cons[4].is_some());
    assert_eq!(vt_core.cons[4].as_ref().unwrap().vc_cols, 80);
}
