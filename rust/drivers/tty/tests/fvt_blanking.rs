//! Console blanking host cells: `blank_screen_t`,
//! `console_callback_blank`, `do_blank_screen`,
//! `do_unblank_screen`, `poke_blanked_console`
//! (vt.c:4667-4821) + `vgacon_blank` (vgacon.c:802-830)
//! over the con_init-era fixture with a real timer wheel.

use drivers_tty::vgacon::{self as vg, ScreenInfo, VgaIo};
use drivers_tty::vt::{self as vt, BlankState, DrvTag, VtCore};
use time_timer::wheel::{self, TimerWheel};

struct FakeVga {
    cr: [u8; 32],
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
            vram: vec![0x0F00; 0x1000],
        }
    }
}

impl VgaIo for FakeVga {
    fn in8(&mut self, addr: u16) -> u8 {
        match addr {
            0x3D5 => self.cr[0x0A],
            0x3DA => 1,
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

fn fixture() -> (VtCore, vg::VgaCon, FakeVga, TimerWheel) {
    let mut vga = vg::VgaCon::new();
    vg::register_screen(&mut vga, golden_si());
    let mut vt_core = VtCore::new();
    vt_core.conswitchp = Some(DrvTag::Vga);
    let mut dev = FakeVga::new();
    let mut w = TimerWheel::new();
    vt::con_init(&mut vt_core, &mut vga, &mut dev, &mut w).expect("con_init");
    (vt_core, vga, dev, w)
}

#[test]
fn timer_expiry_blanks_vgac_palette() {
    let (mut vt_core, mut vga, mut dev, mut w) = fixture();
    vt::set_console_blank_time(&mut vt_core, 10);
    vt::arm_console_timer(&mut vt_core, &mut w, 1000);
    assert_eq!(w.next_expiry(), Some(1000 + 10 * 1000));
    assert_eq!(vt_core.blank_state, BlankState::NormalWait);
    // Not due yet.
    vt::blank_screen_t(&mut vt_core, &mut vga, &mut dev, &mut w, 10999);
    assert!(vt_core.console_blanked, "expiry handler blanks immediately");
    assert!(vga.palette_blanked);
    assert!(!vga.vesa_blanked);
    assert_eq!(vt_core.blank_state, BlankState::Off);
    assert!(!vt_core.blank_timer_expired);
    assert!(!wheel::timer_pending(&vt_core.console_timer));
}

#[test]
fn poke_unblanks_and_rearms() {
    let (mut vt_core, mut vga, mut dev, mut w) = fixture();
    vt::set_console_blank_time(&mut vt_core, 10);
    vt::arm_console_timer(&mut vt_core, &mut w, 0);
    vt::blank_screen_t(&mut vt_core, &mut vga, &mut dev, &mut w, 10_000);
    assert!(vt_core.console_blanked);
    vt::poke_blanked_console(&mut vt_core, &mut vga, &mut dev, &mut w, 20_000);
    assert!(!vt_core.console_blanked);
    assert!(!vga.palette_blanked);
    assert_eq!(vt_core.blank_state, BlankState::NormalWait);
    assert_eq!(w.next_expiry(), Some(20_000 + 10 * 1000));
}

#[test]
fn poke_when_unblanked_rearms_only() {
    let (mut vt_core, mut vga, mut dev, mut w) = fixture();
    vt::set_console_blank_time(&mut vt_core, 5);
    vt::arm_console_timer(&mut vt_core, &mut w, 0);
    vt::poke_blanked_console(&mut vt_core, &mut vga, &mut dev, &mut w, 1000);
    assert!(!vt_core.console_blanked);
    assert_eq!(w.next_expiry(), Some(1000 + 5 * 1000));
    // ignore_poke suppresses the re-arm.
    vt_core.ignore_poke = true;
    vt::poke_blanked_console(&mut vt_core, &mut vga, &mut dev, &mut w, 2000);
    assert_eq!(w.next_expiry(), None);
}

#[test]
fn entering_gfx_sets_graphics_flag() {
    let (mut vt_core, mut vga, mut dev, mut w) = fixture();
    vt::do_blank_screen(&mut vt_core, &mut vga, &mut dev, &mut w, 0, true);
    assert!(vt_core.console_blanked);
    assert!(vga.is_gfx);
    assert_eq!(vt_core.blank_state, BlankState::Off);
    // VRAM filled with the BLANK word by the VSYNC-suspend arm.
    assert_eq!(dev.vram[0], vg::BLANK_WORD);
    assert_eq!(dev.vram[1999], vg::BLANK_WORD);
}

#[test]
fn vesa_off_interval_rearms_in_wait_state() {
    let (mut vt_core, mut vga, mut dev, mut w) = fixture();
    vt_core.vesa_off_interval = 100;
    vt_core.vesa_blank_mode = 1;
    vt::do_blank_screen(&mut vt_core, &mut vga, &mut dev, &mut w, 500, false);
    assert!(vt_core.console_blanked);
    assert_eq!(vt_core.blank_state, BlankState::VesaWait);
    assert_eq!(w.next_expiry(), Some(500 + 100));
    // The wait expiry: already blanked -> VesaWait completes.
    vt::do_blank_screen(&mut vt_core, &mut vga, &mut dev, &mut w, 600, false);
    assert_eq!(vt_core.blank_state, BlankState::Off);
}

#[test]
fn graphics_mode_console_not_palette_blanked() {
    let (mut vt_core, mut vga, mut dev, mut w) = fixture();
    vt_core.vc.vc_mode = vt::KD_GRAPHICS;
    vt::do_blank_screen(&mut vt_core, &mut vga, &mut dev, &mut w, 0, false);
    assert!(vt_core.console_blanked);
    assert!(!vga.palette_blanked);
    // Unblank is refused while still in graphics mode.
    vt::do_unblank_screen(&mut vt_core, &mut vga, &mut dev, &mut w, 0, false);
    assert!(vt_core.console_blanked);
}

#[test]
fn unblank_when_not_blanked_is_noop() {
    let (mut vt_core, mut vga, mut dev, mut w) = fixture();
    vt::do_unblank_screen(&mut vt_core, &mut vga, &mut dev, &mut w, 0, false);
    assert!(!vt_core.console_blanked);
    assert_eq!(w.pending_count(), 0);
}

#[test]
fn blankinterval_zero_never_arms() {
    let (_vt_core, _vga, _dev, w) = fixture();
    // The con_init leg already ran with blankinterval == 0.
    assert_eq!(w.pending_count(), 0);
    assert_eq!(w.next_expiry(), None);
}
