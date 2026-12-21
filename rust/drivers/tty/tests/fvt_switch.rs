//! Console switch + scrollback host cells: `set_console` /
//! `console_callback` want_console leg / `change_console` /
//! `redraw_screen` is_switch arm / `scrolldelta` +
//! `vgacon_scrolldelta` (vt.c:957-1016, vt_ioctl.c:1202-1265,
//! vt.c:3388-3408, vgacon.c:139-177).

use drivers_tty::vgacon::{self as vg, ScreenInfo, VgaIo};
use drivers_tty::vt::{self as vt, DrvTag, VtCore};
use time_timer::wheel::TimerWheel;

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
fn set_console_requires_allocated() {
    let (mut vt_core, mut _vga, mut _dev, _w) = fixture();
    assert_eq!(vt::set_console(&mut vt_core, 1), Err(vt::SetConsoleErr::Invalid));
    vt::vc_allocate(&mut vt_core, &mut _vga, &mut _dev, 1).unwrap();
    assert_eq!(vt::set_console(&mut vt_core, 1), Ok(()));
    assert_eq!(vt_core.want_console, 1);
    vt_core.vt_dont_switch = true;
    assert_eq!(vt::set_console(&mut vt_core, 0), Err(vt::SetConsoleErr::Invalid));
}

#[test]
fn callback_switches_fg_and_master_display() {
    let (mut vt_core, mut vga, mut dev, mut w) = fixture();
    vt::vc_allocate(&mut vt_core, &mut vga, &mut dev, 1).unwrap();
    assert_eq!(vt_core.fg_console, 0);
    assert_eq!(vt_core.master_display_fg, Some(0));
    vt::set_console(&mut vt_core, 1).unwrap();
    vt::console_callback(&mut vt_core, &mut vga, &mut dev, &mut w, 100);
    assert_eq!(vt_core.fg_console, 1);
    assert_eq!(vt_core.master_display_fg, Some(1));
    assert_eq!(vt_core.last_console, 0);
    assert_eq!(vt_core.want_console, -1);
    // Switching back works symmetrically.
    vt::set_console(&mut vt_core, 0).unwrap();
    vt::console_callback(&mut vt_core, &mut vga, &mut dev, &mut w, 200);
    assert_eq!(vt_core.fg_console, 0);
    assert_eq!(vt_core.master_display_fg, Some(0));
    assert_eq!(vt_core.last_console, 1);
}

#[test]
fn change_console_guards() {
    let (mut vt_core, mut vga, mut dev, mut w) = fixture();
    // Unallocated target: no-op.
    vt::change_console(&mut vt_core, &mut vga, &mut dev, &mut w, 0, 1);
    assert_eq!(vt_core.fg_console, 0);
    vt::vc_allocate(&mut vt_core, &mut vga, &mut dev, 1).unwrap();
    // Same console: no-op.
    vt::change_console(&mut vt_core, &mut vga, &mut dev, &mut w, 0, 0);
    assert_eq!(vt_core.fg_console, 0);
    // Graphics mode on the fg console blocks the switch.
    vt_core.vc.vc_mode = vt::KD_GRAPHICS;
    vt::change_console(&mut vt_core, &mut vga, &mut dev, &mut w, 0, 1);
    assert_eq!(vt_core.fg_console, 0);
}

#[test]
fn scrolldelta_moves_visible_origin() {
    let (mut vt_core, mut vga, mut dev, mut w) = fixture();
    // Seed a scrolled screen: origin 2 rows past the VRAM base
    // (the scrollback region exists only once the screen has
    // scrolled; at the base `avail` is 0 and scrolldelta clamps
    // to 0 — upstream behavior).
    vt_core.vc.vc_origin = vg::VGA_VRAM_BASE + 320;
    vt_core.vc.vc_visible_origin = vg::VGA_VRAM_BASE + 320;
    vt::scrolldelta(&mut vt_core, -2);
    vt::console_callback(&mut vt_core, &mut vga, &mut dev, &mut w, 0);
    assert_eq!(vt_core.scrollback_delta, 0);
    assert_eq!(vt_core.vc.vc_visible_origin, vg::VGA_VRAM_BASE);
    // Scrolling forward again returns to the scrolled origin.
    vt::scrolldelta(&mut vt_core, 2);
    vt::console_callback(&mut vt_core, &mut vga, &mut dev, &mut w, 0);
    assert_eq!(vt_core.vc.vc_visible_origin, vg::VGA_VRAM_BASE + 320);
}

#[test]
fn redraw_screen_is_switch_false_keeps_fg() {
    let (mut vt_core, mut vga, mut dev, _w) = fixture();
    vt::redraw_screen(&mut vt_core, &mut vga, &mut dev, 0, false);
    assert_eq!(vt_core.fg_console, 0);
    assert_eq!(vt_core.master_display_fg, Some(0));
}
