//! F.VT — `drivers/tty/vt/vt.c` CON_INITCALL slice (pinned v7.3.9,
//! all cites line-verified). `con_init` (vt.c:3849-3915,
//! `console_initcall` :3915) and the helper legs it executes on the
//! golden family: `visual_init` (:1027-1054), `vc_init`
//! (:3823-3842), `reset_vc` (vt_ioctl.c:967-979) + `reset_palette`
//! (the palette copy + `set_palette`), `reset_terminal`
//! (:2263-2323, do_clear=FALSE), `default_attr` (:1621-1628),
//! `update_attr` (:721-731), `build_attr` dispatch (:678-684),
//! `set_origin` (:901-913), `save_screen` (:915-921), `gotoxy`
//! (:1430-1457), `csi_J` (:1537-1573, CURSOR_TO_END/VISIBLE),
//! `do_update_region` (:630-657), `set_cursor`/`hide_cursor`
//! (:887-899/:878-884, softcursor inert), `redraw_screen`
//! (:957-1020, is_switch=FALSE), `con_is_visible` (:4371-4377),
//! `con_is_fg` (:307-310), `con_should_update` (:311-314) and
//! `save_cur` (:2262).
//!
//! The device legs dispatch to [`crate::vgacon`] (design §5.3: enum
//! dispatch keyed on the DrvTag model — no dyn). The console lock
//! is the payload token (F.11b precedent): `con_init` is entered
//! with `console_lock()` held and the payload performs
//! `console_unlock()` (:3909) + `register_console(&vt_console_
//! driver)` (:3910-3912, the F.11b registry leg, SILENT on the
//! golden family) after rendering the returned pr_info line
//! (:3904-3907) — the render sits after this function returns,
//! before the unlock/register pair (the log ordering is identical;
//! the unlock position relative to a printk is unobservable —
//! recorded).
//!
//! Recorded era scope (design §4.4 — inventory 08 keeps these
//! OPEN): the vt runtime layer (tty write/ioctl, vc_allocate for
//! consoles 1..62, SAK work, console_timer/blanking — DEAD here
//! because `blankinterval` is 0 (vt.c:181), fg-console switching
//! (`redraw_screen(is_switch=TRUE)` is out of this API by
//! construction), VT-reassignment, notifiers, unicode scrollback
//! (`vc_uni_lines` = None: the `vc_uniscr_clear_*` NULL-guard legs
//! at :419-430 no-op exactly like C), unimap, KD_GRAPHICS, resize,
//! selection, softcursor, the vt↔kbd binding (`vt_reset_keyboard`,
//! :2297 — recorded absence)) is NOT implemented; every path
//! reaching it is out-of-model (Err/debug gate → payload
//! fail-loud), never a silent skip.
//!
//! Static storage (design §5.1-§5.2): the pinned config allocates
//! EXACTLY ONE vc_data (`MIN_NR_CONSOLES 1`,
//! include/uapi/linux/vt.h:12) — the single `VcData` (kzalloc-
//! equivalent zero state) and its screen buffer live in the
//! caller-owned storage (the slub consumer obligation is OPEN; same
//! precedent as the F.11c/mb42f statics). `vc_cons[1..62].d` stay
//! NULL.

use crate::vgacon::{
    self, StartupRefused, VgaCon, VgaIo, DEFAULT_BLU, DEFAULT_GRN, DEFAULT_RED, VGA_VRAM_BASE,
};

// --- table/const constants ------------------------------------------
/// `MAX_NR_CON_DRIVER` (vt.c:110).
pub const MAX_NR_CON_DRIVER: usize = 16;
/// `MAX_NR_CONSOLES` (include/uapi/linux/vt.h:13).
pub const MAX_NR_CONSOLES: usize = 63;
/// `MIN_NR_CONSOLES` (include/uapi/linux/vt.h:12) — con_init's loop
/// bound (:3887): EXACTLY one vc_data on the pinned config.
pub const MIN_NR_CONSOLES: usize = 1;

/// `CON_DRIVER_FLAG_*` (vt.c:112-115).
#[allow(dead_code)] // the module-driver flag (built-in era)
pub const CON_DRIVER_FLAG_MODULE: u32 = 1;
/// `CON_DRIVER_FLAG_INIT` (vt.c:113) — set by con_init's direct
/// table fill (:3872); its consumers are the VT_BIND-era legs
/// (design R-5: do_bind_con_driver :4021-4023, do_unbind :4156/
/// :4165, do_register :4470) — runtime obligations (STATE gate).
pub const CON_DRIVER_FLAG_INIT: u32 = 2;
#[allow(dead_code)] // the sysfs-attr leg (runtime era)
pub const CON_DRIVER_FLAG_ATTR: u32 = 4;
#[allow(dead_code)] // the zombie-driver leg (runtime era)
pub const CON_DRIVER_FLAG_ZOMBIE: u32 = 8;

/// `KD_TEXT` (include/uapi/linux/kd.h:45).
pub const KD_TEXT: u32 = 0;
/// `KD_GRAPHICS` (kd.h:46) — the set_cursor/redraw gates.
#[allow(dead_code)] // the gate constant (mode stays KD_TEXT)
pub const KD_GRAPHICS: u32 = 0x03;

/// `CUR_*` sizes (include/linux/console_struct.h:210-216);
/// `CUR_SIZE(c) = (c) & 0xf` (:209).
#[allow(dead_code)] // the CUR_DEF arm never dispatches here
pub const CUR_DEF: u32 = 0;
pub const CUR_NONE: u32 = 1;
pub const CUR_UNDERLINE: u32 = 2;
pub const CUR_LOWER_THIRD: u32 = 3;
pub const CUR_LOWER_HALF: u32 = 4;
pub const CUR_TWO_THIRDS: u32 = 5;
#[allow(dead_code)] // the default-arm constant
pub const CUR_BLOCK: u32 = 6;
/// `CUR_SW` (console_struct.h:217) — the softcursor
/// (`add_softcursor`/`hide_softcursor`, vt.c:843-883) is VRAM-inert
/// without it; the golden `cur_default` never sets it.
pub const CUR_SW: u32 = 0x000010;

/// `enum vc_intensity` (console_struct.h:25-29).
pub const VCI_HALF_BRIGHT: u32 = 0;
pub const VCI_NORMAL: u32 = 1;
pub const VCI_BOLD: u32 = 2;

/// `LAT1_MAP` = 0 / `GRAF_MAP` = 1 (include/linux/consolemap.h:11-
/// 12, enum translation_map); `ESnormal` (the `enum vc_ctl_state`
/// head, vt.c:2240-2241); `EPecma` = 0 (vt.c:1388).
pub const LAT1_MAP: u32 = 0;
pub const GRAF_MAP: u32 = 1;
pub const ESNORMAL: u32 = 0;
pub const EPECMA: u32 = 0;

/// `cur_default = CUR_UNDERLINE` (vt.c:166), `default_utf8 = true`
/// (vt.c:157).
pub const CUR_DEFAULT: u32 = CUR_UNDERLINE;
pub const DEFAULT_UTF8: bool = true;
/// `default_color` 7 / `default_underline_color` 3 /
/// `default_italic_color` 2 (vt.c:3816-3818).
pub const DEFAULT_COLOR: u8 = 7;
pub const DEFAULT_UNDERLINE_COLOR: u8 = 3;
pub const DEFAULT_ITALIC_COLOR: u8 = 2;
/// `vc->vc_halfcolor = 0x08; /* grey */` (vt.c:3838).
pub const VC_HALF_COLOR: u8 = 0x08;

/// `DEFAULT_BELL_PITCH` (vt.c:133), `DEFAULT_BELL_DURATION = HZ/8`
/// (vt.c:134) with CONFIG_HZ=1000 (the golden build's
/// .config:484) → 125, `DEFAULT_CURSOR_BLINK_MS` (vt.c:135).
pub const DEFAULT_BELL_PITCH: u32 = 750;
pub const DEFAULT_BELL_DURATION: u32 = 125;
pub const DEFAULT_CURSOR_BLINK_MS: u32 = 200;
/// `VC_TABSTOPS_COUNT` (console_struct.h:23).
pub const VC_TABSTOPS_COUNT: usize = 256;

/// The screen-buffer capacity of the static storage: 80x25 u16
/// cells (the pinned SeaBIOS text mode). A larger live geometry
/// exceeds the static (design §5.1 deviation) → the payload's
/// fail-loud capacity gate (`ConInitErr::ShadowCapacity`).
pub const SHADOW_WORDS: usize = 2000;

/// The consw dispatch identity (design §5.3). `dummy_con` is
/// DELIBERATELY ABSENT: reaching it (no_vga, missing install leg)
/// is out-of-model detection (design S-1), never a silent fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrvTag {
    Vga,
}

/// `struct vc_state` subset (console_struct.h:37-54 + the `state`
/// embedded-struct fields the reset legs write: x/y/charset/color/
/// intensity/blink/underline/reverse/italic). `Gx_charset` is
/// `state.Gx_charset` (vt.c:2272-2273).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VcState {
    pub x: usize,
    pub y: usize,
    pub gx_charset: [u8; 2],
    pub charset: u8,
    pub color: u8,
    pub intensity: u32,
    pub blink: bool,
    pub italic: bool,
    pub underline: bool,
    pub reverse: bool,
}

/// `struct vt_mode` (uapi/linux/vt.h; state-only — the signal legs
/// are era-absent, `put_pid`/`vt_pid` omitted per design §5.2).
#[derive(Clone, Copy, Debug, Default)]
pub struct VtMode {
    pub mode: i32, // VT_AUTO = 0
    pub waitv: bool,
    pub relsig: u8,
    pub acqsig: u8,
    pub frsig: u8,
}

/// `struct vc_data` (console_struct.h) — the CON_INITCALL-slice
/// field subset. OMITTED with recorded obligations (design §5.2):
/// the tty_port (tty_port_init counters — inert), SAK_work,
/// paste_wait, unicode scrollback (`vc_uni_lines` — the
/// `vc_uniscr_clear_*` NULL-guard legs no-op as in C), unimap
/// (`uni_pagedict_loc` — the vgacon_uni_pagedir leg inert),
/// `vc_saved_screen`/`vc_saved_uni_lines` (NULL), `vc_scrollback_*`
/// (NULL), `vc_font.data/width` (the font era), `lcmap`,
/// `vc_sel_start/vc_sel_end` (`is_sel` bool — no selection in this
/// era), the display skins, `vc_display_fg` (the single master
/// display: modeled by `VtCore::master_display_fg`), `vc_par` (the
/// ANSI private params — CSI era), `vc_state` sub-states beyond the
/// reset writes, `vt_pid` (put_pid).
#[derive(Clone, Copy, Debug)]
pub struct VcData {
    pub vc_num: usize,
    pub vc_mode: u32,
    pub vc_cols: u32,
    pub vc_rows: u32,
    pub vc_size_row: u32,
    pub vc_screenbuf_size: u32,
    pub vc_scan_lines: u32,
    pub vc_font_height: u32,
    pub vc_cell_height: u32,
    pub vc_can_do_color: bool,
    pub vc_complement_mask: u32,
    pub vc_s_complement_mask: u32,
    pub vc_hi_font_mask: u32,
    /// Addresses live in the C address space: `VGA_VRAM_BASE`-based
    /// when origin is the VRAM (post `set_origin` with the VISIBLE
    /// con), or 0-based into `vc_screenbuf` when origin is the
    /// shadow (the not-yet-visible leg of vc_init — design §10 R-3
    /// note). The scr accessors dispatch on the range.
    pub vc_origin: usize,
    pub vc_visible_origin: usize,
    pub vc_scr_end: usize,
    pub vc_pos: usize,
    /// `vc_screenbuf` — the static shadow (design §5.1: the
    /// kzalloc(vc_screenbuf_size) equivalent).
    pub vc_screenbuf: [u16; SHADOW_WORDS],
    pub vc_attr: u16,
    pub vc_video_erase_char: u16,
    pub state: VcState,
    pub saved_state: VcState,
    pub vc_state: u32,
    pub vc_priv: u32,
    pub vc_translate: u32,
    pub vc_top: usize,
    pub vc_bottom: usize,
    pub vc_need_wrap: bool,
    pub vc_report_mouse: u32,
    pub vc_bracketed_paste: bool,
    pub vc_utf: bool,
    pub vc_utf_count: i32,
    pub vc_disp_ctrl: u32,
    pub vc_toggle_meta: u32,
    pub vc_decscnm: bool,
    pub vc_decom: bool,
    pub vc_decawm: bool,
    pub vc_deccm: i32,
    pub vc_decim: bool,
    pub vc_cursor_type: u32,
    pub vc_def_color: u8,
    pub vc_ulcolor: u8,
    pub vc_itcolor: u8,
    pub vc_halfcolor: u8,
    /// `vc_palette[48]` (console_struct.h: the u16 r/g/b triples).
    pub vc_palette: [u16; 48],
    pub vt_mode: VtMode,
    pub vt_newvt: i32,
    pub vc_tab_stop: [u64; VC_TABSTOPS_COUNT / 64],
    pub vc_bell_pitch: u32,
    pub vc_bell_duration: u32,
    pub vc_cur_blink_ms: u32,
    /// `vc_is_sel(vc)` (the `vc_sel_start != vc_sel_end` test — no
    /// selection exists in this era; `clear_selection` never runs).
    pub is_sel: bool,
    /// `softcursor_original` (vt.c:837 static, initial -1): the
    /// softcursor is never armed (CUR_SW absent).
    pub softcursor_original: i32,
}

impl VcData {
    /// The kzalloc-equivalent zero state (the payload's static
    /// starts here; host cells reset from here too).
    pub const fn zeroed() -> Self {
        VcData {
            vc_num: 0,
            vc_mode: 0,
            vc_cols: 0,
            vc_rows: 0,
            vc_size_row: 0,
            vc_screenbuf_size: 0,
            vc_scan_lines: 0,
            vc_font_height: 0,
            vc_cell_height: 0,
            vc_can_do_color: false,
            vc_complement_mask: 0,
            vc_s_complement_mask: 0,
            vc_hi_font_mask: 0,
            vc_origin: 0,
            vc_visible_origin: 0,
            vc_scr_end: 0,
            vc_pos: 0,
            vc_screenbuf: [0; SHADOW_WORDS],
            vc_attr: 0,
            vc_video_erase_char: 0,
            state: VcState {
                x: 0,
                y: 0,
                gx_charset: [0; 2],
                charset: 0,
                color: 0,
                intensity: 0,
                blink: false,
                italic: false,
                underline: false,
                reverse: false,
            },
            saved_state: VcState {
                x: 0,
                y: 0,
                gx_charset: [0; 2],
                charset: 0,
                color: 0,
                intensity: 0,
                blink: false,
                italic: false,
                underline: false,
                reverse: false,
            },
            vc_state: 0,
            vc_priv: 0,
            vc_translate: 0,
            vc_top: 0,
            vc_bottom: 0,
            vc_need_wrap: false,
            vc_report_mouse: 0,
            vc_bracketed_paste: false,
            vc_utf: false,
            vc_utf_count: 0,
            vc_disp_ctrl: 0,
            vc_toggle_meta: 0,
            vc_decscnm: false,
            vc_decom: false,
            vc_decawm: false,
            vc_deccm: 0,
            vc_decim: false,
            vc_cursor_type: 0,
            vc_def_color: 0,
            vc_ulcolor: 0,
            vc_itcolor: 0,
            vc_halfcolor: 0,
            vc_palette: [0; 48],
            vt_mode: VtMode {
                mode: 0,
                waitv: false,
                relsig: 0,
                acqsig: 0,
                frsig: 0,
            },
            vt_newvt: -1,
            vc_tab_stop: [0; VC_TABSTOPS_COUNT / 64],
            vc_bell_pitch: 0,
            vc_bell_duration: 0,
            vc_cur_blink_ms: 0,
            is_sel: false,
            softcursor_original: -1,
        }
    }
}

/// `struct con_driver` (vt.c:117-126; `driver`/`attr_group`/
/// `class_dev` legs are the sysfs era — recorded absent, design
/// §4.4). `con == None` is C's `con_driver->con == NULL` slot test.
#[derive(Clone, Copy, Debug)]
pub struct ConDriver {
    pub con: Option<DrvTag>,
    pub desc: &'static [u8],
    pub flag: u32,
    pub first: usize,
    pub last: usize,
}

/// The vt.c file-scope state of the era (the tables con_init
/// fills). `console_lock` depth is the payload token (design §5.4).
#[derive(Clone, Copy, Debug)]
pub struct VtCore {
    /// `conswitchp` (vt.c:128).
    pub conswitchp: Option<DrvTag>,
    /// `registered_con_driver[MAX_NR_CON_DRIVER]` (vt.c:127).
    pub registered: [ConDriver; MAX_NR_CON_DRIVER],
    /// `con_driver_map[MAX_NR_CONSOLES]` (vt.c:140).
    pub con_driver_map: [Option<DrvTag>; MAX_NR_CONSOLES],
    /// `fg_console` (vt.c:192).
    pub fg_console: usize,
    /// `master_display_fg` (vt.c:206 — the single master display's
    /// visible vc; C's `vc->vc_display_fg = &master_display_fg`
    /// (:1038) makes `con_is_visible` exactly this test).
    pub master_display_fg: Option<usize>,
    /// `console_blanked` (vt.c:172) — 0 in this era.
    pub console_blanked: bool,
    /// `blankinterval` (vt.c:181) — 0 → the console_timer leg
    /// (:3882-3885) is DEAD.
    pub blankinterval: u32,
    /// `want_console = -1`, `last_console` (vt.c:193-194) — state
    /// only.
    pub want_console: i32,
    pub last_console: usize,
    /// `vc_cons[0].d` (the `struct vc vc_cons[]` table,
    /// console_struct.h:203) — the ONE console of MIN_NR_CONSOLES;
    /// cons[1..62].d stay NULL (recorded; `vc_allocate` is the
    /// runtime layer).
    pub vc: VcData,
}

impl Default for VtCore {
    fn default() -> Self {
        Self::new()
    }
}

impl VtCore {
    /// const so the payload can declare its `vt_core` static inline
    /// (the F.11 statics precedent; `VcData::zeroed` is already const).
    pub const fn new() -> Self {
        VtCore {
            conswitchp: None,
            registered: [ConDriver {
                con: None,
                desc: b"",
                flag: 0,
                first: 0,
                last: 0,
            }; MAX_NR_CON_DRIVER],
            con_driver_map: [None; MAX_NR_CONSOLES],
            fg_console: 0,
            master_display_fg: None,
            console_blanked: false,
            blankinterval: 0,
            want_console: -1,
            last_console: 0,
            vc: VcData::zeroed(),
        }
    }

    /// `con_is_visible()` (vt.c:4371-4377): `*vc->vc_display_fg ==
    /// vc` with the single master display.
    pub fn con_is_visible(&self) -> bool {
        self.master_display_fg == Some(self.vc.vc_num)
    }

    /// `con_is_fg()` (vt.c:307-310).
    pub fn con_is_fg(&self) -> bool {
        self.vc.vc_num == self.fg_console
    }

    /// `con_should_update()` (vt.c:311-314).
    pub fn con_should_update(&self) -> bool {
        self.con_is_visible() && !self.console_blanked
    }
}

/// Why `con_init` cannot run on the golden contract (the payload's
/// fail-loud sentinel decodes these; design §6 S-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConInitErr {
    /// `conswitchp == NULL` at :3856 — the setup-era vgacon
    /// install leg never ran; C would silently take `&dummy_con`
    /// (vt.c:3857-3858). Out-of-model (S-1).
    ConsWithpMissing,
    /// `conswitchp` is not the vga_con (a driver beyond this
    /// slice — constructed only when the driver model grows).
    #[allow(dead_code)]
    NotVgaCon,
    /// `vgacon_startup` refused (design S-1/S-2).
    Startup(StartupRefused),
    /// The live geometry exceeds the static screen shadow
    /// (design §5.1 recorded deviation, capacity gate only).
    ShadowCapacity { size: u32 },
}

/// The pr_info payload of vt.c:3904-3907 `Console: %s %s %dx%d`
/// (the golden L116 line). The payload renders it at the REAL
/// pr_info site between `con_init`'s return and the
/// `register_console` leg.
#[derive(Clone, Copy, Debug)]
pub struct ConInitLine {
    pub can_do_color: bool,
    pub desc: &'static [u8],
    pub cols: u32,
    pub rows: u32,
}

// --- scr_* dispatch (the shadow/VRAM address space, design §10) ----

fn scr_rd16(io: &mut dyn VgaIo, vc: &VcData, addr: usize) -> u16 {
    if addr >= VGA_VRAM_BASE {
        io.vram_rd16(addr - VGA_VRAM_BASE)
    } else {
        vc.vc_screenbuf[addr / 2]
    }
}

fn scr_wr16(io: &mut dyn VgaIo, vc: &mut VcData, addr: usize, val: u16) {
    if addr >= VGA_VRAM_BASE {
        io.vram_wr16(addr - VGA_VRAM_BASE, val);
    } else {
        vc.vc_screenbuf[addr / 2] = val;
    }
}

/// `scr_memsetw(start, val, 2 * words)` — the word fill.
fn scr_memsetw(io: &mut dyn VgaIo, vc: &mut VcData, start: usize, val: u16, words: usize) {
    for w in 0..words {
        scr_wr16(io, vc, start + w * 2, val);
    }
}

// --- attribute legs --------------------------------------------------

/// `build_attr()` (vt.c:678-697): the `con_build_attr` dispatch —
/// vga_con HAS con_build_attr (vgacon.c:1214), so the target is
/// `vgacon::vgacon_build_attr` (the vt fallback body :686-720 is
/// unreachable while the con provides one). The arity mirrors the
/// C callback's six value parameters plus the two context operands.
#[allow(clippy::too_many_arguments)]
pub fn build_attr(
    vga: &VgaCon,
    vc: &VcData,
    color: u8,
    intensity: u32,
    blink: bool,
    underline: bool,
    reverse: bool,
    italic: bool,
) -> u8 {
    vgacon::vgacon_build_attr(vga, vc, color, intensity, blink, underline, reverse, italic)
}

/// `default_attr()` (vt.c:1621-1628).
pub fn default_attr(vc: &mut VcData) {
    vc.state.intensity = VCI_NORMAL;
    vc.state.italic = false;
    vc.state.underline = false;
    vc.state.reverse = false;
    vc.state.blink = false;
    vc.state.color = vc.vc_def_color;
}

/// `update_attr()` (vt.c:721-731).
pub fn update_attr(vga: &VgaCon, vc: &mut VcData) {
    vc.vc_attr = build_attr(
        vga,
        vc,
        vc.state.color,
        vc.state.intensity,
        vc.state.blink,
        vc.state.underline,
        vc.state.reverse ^ vc.vc_decscnm,
        vc.state.italic,
    ) as u16;
    vc.vc_video_erase_char = b' ' as u16
        | ((build_attr(
            vga,
            vc,
            vc.state.color,
            VCI_NORMAL,
            vc.state.blink,
            false,
            vc.vc_decscnm,
            false,
        ) as u16)
            << 8);
}

/// `set_palette()` (vt.c:4827-4833): the `con_set_palette` dispatch
/// with `vc_mode != KD_GRAPHICS`; `vgacon_set_palette` adds the
/// VGAC/blanked/VISIBLE gates (during the con_init LOOP the vc is
/// NOT yet visible → the leg is SILENT there — design §10).
fn set_palette(vt: &VtCore, vga: &VgaCon, io: &mut dyn VgaIo) {
    // `if (vc->vc_mode != KD_GRAPHICS && vc->vc_sw->con_set_palette)`
    if vt.vc.vc_mode != KD_GRAPHICS {
        vgacon::vgacon_set_palette(vga, io, &vt.vc, vt.con_is_visible());
    }
}

/// `reset_palette()` (the palette copy + `set_palette(vc)`):
/// called from `reset_vc`.
fn reset_palette(vt: &mut VtCore, vga: &VgaCon, io: &mut dyn VgaIo) {
    let mut k = 0usize;
    for j in 0..16usize {
        vt.vc.vc_palette[k] = DEFAULT_RED[j] as u16;
        k += 1;
        vt.vc.vc_palette[k] = DEFAULT_GRN[j] as u16;
        k += 1;
        vt.vc.vc_palette[k] = DEFAULT_BLU[j] as u16;
        k += 1;
    }
    set_palette(vt, vga, io);
}

/// `reset_vc()` (vt_ioctl.c:967-979). `vt_reset_unicode` and the
/// `put_pid` legs are the recorded era absences (design §5.2).
fn reset_vc(vt: &mut VtCore, vga: &VgaCon, io: &mut dyn VgaIo) {
    vt.vc.vc_mode = KD_TEXT;
    vt.vc.vt_mode = VtMode {
        mode: 0,
        waitv: false,
        relsig: 0,
        acqsig: 0,
        frsig: 0,
    };
    vt.vc.vt_newvt = -1;
    reset_palette(vt, vga, io);
}

/// `save_cur()` (vt.c:2262): `memcpy(&vc->saved_state, &vc->state,
/// sizeof(state))`.
fn save_cur(vc: &mut VcData) {
    vc.saved_state = vc.state;
}

/// `gotoxy()` (vt.c:1430-1457): the clamps + the `vc_pos`
/// recompute + `vc_need_wrap = 0` — STATE ONLY (design R-2).
fn gotoxy(vc: &mut VcData, new_x: usize, new_y: usize) {
    if (new_x as isize) < 0 {
        vc.state.x = 0;
    } else if new_x >= vc.vc_cols as usize {
        vc.state.x = vc.vc_cols as usize - 1;
    } else {
        vc.state.x = new_x;
    }
    let (min_y, max_y) = if vc.vc_decom {
        (vc.vc_top, vc.vc_bottom)
    } else {
        (0usize, vc.vc_rows as usize)
    };
    if (new_y as isize) < (min_y as isize) {
        vc.state.y = min_y;
    } else if new_y >= max_y {
        vc.state.y = max_y - 1;
    } else {
        vc.state.y = new_y;
    }
    vc.vc_pos = vc.vc_origin + vc.state.y * vc.vc_size_row as usize + (vc.state.x << 1);
    vc.vc_need_wrap = false;
}

/// The `csi_J` vpar (vt.c:1539 switch): the con_init leg is
/// `CSI_J_CURSOR_TO_END`; `CSI_J_START_TO_CURSOR` is unreachable
/// from this API; `CSI_J_FULL` is the flush_scrollback fallthrough
/// (runtime — unreachable by construction); `CSI_J_VISIBLE` is the
/// reset_terminal(do_clear=1) arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsiJ {
    CursorToEnd,
    Visible,
}

/// `csi_J()` (vt.c:1537-1573). The `vc_uniscr_clear_*` legs no-op
/// under the `vc_uni_lines` NULL guard (:419-430) — EXACTLY as in C
/// with the unicode scrollback unallocated.
fn csi_j(vt: &mut VtCore, io: &mut dyn VgaIo, vpar: CsiJ) {
    let (count, start) = match vpar {
        CsiJ::CursorToEnd => {
            // :1541-1549 (uni legs: NULL-guard no-ops)
            let vc = &vt.vc;
            let count = (vc.vc_scr_end - vc.vc_pos) >> 1;
            (count, vc.vc_pos)
        }
        CsiJ::Visible => {
            // :1560-1563 (CSI_J_VISIBLE; the do_clear arm)
            let vc = &vt.vc;
            let count = (vc.vc_cols * vc.vc_rows) as usize;
            (count, vc.vc_origin)
        }
    };
    let erase = vt.vc.vc_video_erase_char;
    // :1568
    scr_memsetw(io, &mut vt.vc, start, erase, count);
    // :1569-1570
    if vt.con_should_update() {
        do_update_region(io, &vt.vc, start, count);
    }
    // :1571
    vt.vc.vc_need_wrap = false;
}

/// `do_update_region()` (vt.c:630-657): the attribute-run walk over
/// the scr address space; every run dispatches to `con_putcs` —
/// `vgacon_putcs` is the EMPTY function in v7.3.9
/// (vgacon.c:1192-1193), so the device legs are GENUINELY ABSENT
/// (design R-4) while the READ stream stays real. Returns the run
/// count for the host-cell ledger gates.
pub fn do_update_region(io: &mut dyn VgaIo, vc: &VcData, start: usize, mut count: usize) -> usize {
    let cols = vc.vc_cols as usize;
    let mut p = start;
    let mut xx = ((start - vc.vc_origin) / 2) % cols;
    let mut yy = ((start - vc.vc_origin) / 2) / cols;
    let mut runs = 0usize;
    loop {
        let mut attrib = scr_rd16(io, vc, p) & 0xff00; // :638
        let mut startx = xx;
        let mut q = p;
        while xx < cols && count != 0 {
            // :641 — the compare read (one scr_readw per column).
            if attrib != (scr_rd16(io, vc, p) & 0xff00) {
                if p > q {
                    // :642-643 con_putcs(vc, q, p-q, yy, startx)
                    // — C passes the POINTER (no device/memory read
                    // here); vgacon_putcs is empty, so the model
                    // passes 0 rather than an extra scr_rd16.
                    vgacon::vgacon_putcs(vc, 0, (p - q) / 2, yy, startx);
                    runs += 1;
                }
                // :644-647 — the run-boundary updates run OUTSIDE
                // the p>q guard, and attrib is a FRESH scr_readw
                // (a third read of the transition column).
                startx = xx;
                q = p;
                attrib = scr_rd16(io, vc, p) & 0xff00;
            }
            p += 2;
            xx += 1;
            count -= 1;
        }
        if p > q {
            vgacon::vgacon_putcs(vc, 0, (p - q) / 2, yy, startx);
            runs += 1;
        }
        if count == 0 {
            break; // :652
        }
        // :654-655 — the next line iteration RE-ARMS the outer
        // loop: a fresh attrib read at the new line start (then
        // the compare loop reads that word AGAIN).
        xx = 0;
        yy += 1;
    }
    runs
}

/// `hide_cursor()` (vt.c:878-884): `vc_is_sel` false (the era has
/// no selection — the `clear_selection` leg reads no model state);
/// `con_cursor(vc, false)`; `hide_softcursor` (:869-883 —
/// `softcursor_original == -1` holds while CUR_SW is absent,
/// asserted).
fn hide_cursor(vga: &mut VgaCon, io: &mut dyn VgaIo, vt: &VtCore) {
    debug_assert_eq!(vt.vc.softcursor_original, -1);
    vgacon::vgacon_cursor(vga, io, &vt.vc, false);
}

/// `set_cursor()` (vt.c:887-899).
fn set_cursor(vt: &VtCore, vga: &mut VgaCon, io: &mut dyn VgaIo) {
    if !vt.con_is_fg() || vt.console_blanked || vt.vc.vc_mode == KD_GRAPHICS {
        return;
    }
    if vt.vc.vc_deccm != 0 {
        // :892 `vc_is_sel` clear_selection — the era has no
        // selection (VcData::is_sel stays false).
        debug_assert!(!vt.vc.is_sel);
        // :893 `add_softcursor` (vt.c:843-868): VRAM-inert without
        // CUR_SW.
        debug_assert_eq!(vt.vc.vc_cursor_type & CUR_SW, 0);
        if (vt.vc.vc_cursor_type & 0xf) != CUR_NONE {
            vgacon::vgacon_cursor(vga, io, &vt.vc, true);
        }
    } else {
        hide_cursor(vga, io, vt);
    }
}

/// `set_origin()` (vt.c:901-913): the visible gate + the
/// `con_set_origin` dispatch (vga_con HAS it — vgacon.c:1211); on
/// refusal/unvisibility the origin falls back to the SCREENBUF
/// (modeled as the 0-based shadow address space). Then the
/// `vc_visible_origin`/`vc_scr_end`/`vc_pos` recomputes.
fn set_origin(vt: &mut VtCore, vga: &mut VgaCon, io: &mut dyn VgaIo) {
    let visible = vt.con_is_visible();
    let blanked = vt.console_blanked;
    let mut ok = false;
    if visible {
        ok = vgacon::vgacon_set_origin(vga, io, &mut vt.vc, blanked);
    }
    if !ok {
        // `vc->vc_origin = (unsigned long)vc->vc_screenbuf` — the
        // shadow space (design §10: NOT visible yet during vc_init).
        vt.vc.vc_origin = 0;
    }
    let (row, x, y) = (vt.vc.vc_size_row as usize, vt.vc.state.x, vt.vc.state.y);
    let origin = vt.vc.vc_origin;
    vt.vc.vc_visible_origin = origin;
    vt.vc.vc_scr_end = origin + vt.vc.vc_screenbuf_size as usize;
    vt.vc.vc_pos = origin + row * y + 2 * x;
}

/// `redraw_screen(vc, is_switch)` (vt.c:957-1020) — the
/// is_switch=FALSE arm ONLY (`update_screen(vc)` at :1023 / the
/// con_init call :3904). The is_switch=TRUE arm is the runtime
/// fg-switch layer (design §4.4) — absent from this API by
/// construction.
fn update_screen(vt: &mut VtCore, vga: &mut VgaCon, io: &mut dyn VgaIo) {
    // :979-982 (the is_switch=FALSE else-arm): hide_cursor; redraw=1
    hide_cursor(vga, io, vt);
    // :997-1016 (the redraw block)
    let old_was_color = vt.vc.vc_can_do_color;
    set_origin(vt, vga, io);
    let update = vgacon::vgacon_switch(vga, io, &vt.vc);
    set_palette(vt, vga, io);
    if old_was_color != vt.vc.vc_can_do_color {
        // :1009-1013 update_attr + clear_buffer_attributes — cannot
        // fire while the con's can_do_color is stable (the
        // mono<->color switch is a runtime leg).
        update_attr(vga, &mut vt.vc);
        clear_buffer_attributes(io, &mut vt.vc);
    }
    // :1014-1015 `if (update && vc_mode != KD_GRAPHICS)` —
    // vgacon_switch returns FALSE on the golden path (design R-3):
    // NO do_update_region leg here.
    if update && vt.vc.vc_mode != KD_GRAPHICS {
        let origin = vt.vc.vc_origin;
        let count = vt.vc.vc_screenbuf_size as usize / 2;
        do_update_region(io, &vt.vc, origin, count);
    }
    // :1019
    set_cursor(vt, vga, io);
}

/// `clear_buffer_attributes()` (vt.c:940-949 — defensive; the
/// update_screen gate keeps it unreachable on the golden path).
fn clear_buffer_attributes(io: &mut dyn VgaIo, vc: &mut VcData) {
    let mask = (vc.vc_hi_font_mask | 0xff) as u16;
    let p = vc.vc_origin;
    let erase = vc.vc_video_erase_char;
    for w in 0..(vc.vc_screenbuf_size as usize / 2) {
        let v = scr_rd16(io, vc, p + w * 2);
        scr_wr16(io, vc, p + w * 2, (v & mask) | (erase & !mask));
    }
}

/// `visual_init()` (vt.c:1027-1054): the con binding (vc_sw =
/// conswitchp, overridden by con_driver_map[num] — :1033-1036), the
/// defaults, the `con_init(vc, init)` dispatch (vgacon_init), the
/// complement fallback, `vc_size_row`/`vc_screenbuf_size`. The
/// module refcount legs (`__module_get`/`module_put`) are recorded
/// absences (built-ins, no module).
fn visual_init(vt: &mut VtCore, vga: &mut VgaCon, num: usize, init: bool) {
    let mut sw = vt.conswitchp.expect("conswitchp checked at con_init");
    if let Some(m) = vt.con_driver_map[num] {
        sw = m; // :1034-1036
    }
    debug_assert_eq!(sw, DrvTag::Vga);
    let vc = &mut vt.vc;
    vc.vc_num = num; // :1037
                     // :1038 vc->vc_display_fg = &master_display_fg (modeled at
                     // VtCore::master_display_fg); :1039-1042 the unimap legs:
                     // recorded absent
    vc.vc_hi_font_mask = 0; // :1043
    vc.vc_complement_mask = 0; // :1044
    vc.vc_can_do_color = false; // :1045
    vc.vc_cur_blink_ms = DEFAULT_CURSOR_BLINK_MS; // :1046
    vc.vc_screenbuf = [0; SHADOW_WORDS]; // kzalloc state (host cells
                                         // reset to VcData::zeroed(); the con_init loop's vc_screenbuf
                                         // allocation re-zeros below)
                                         // :1047 vc->vc_sw->con_init(vc, init)
    vgacon::vgacon_init(vga, vc, init);
    if vc.vc_complement_mask == 0 {
        // :1048-1050
        vc.vc_complement_mask = if vc.vc_can_do_color { 0x7700 } else { 0x0800 };
    }
    vc.vc_s_complement_mask = vc.vc_complement_mask; // :1051
    vc.vc_size_row = vc.vc_cols << 1; // :1052
    vc.vc_screenbuf_size = vc.vc_rows * vc.vc_size_row; // :1053
}

/// `vc_init()` (vt.c:3823-3842). The `init_waitqueue_head` leg is
/// the recorded tty-substrate absence (design §5.2).
fn vc_init(vt: &mut VtCore, vga: &mut VgaCon, io: &mut dyn VgaIo, do_clear: bool) {
    set_origin(vt, vga, io); // :3827 (NOT visible yet → shadow origin)
    vt.vc.vc_pos = vt.vc.vc_origin; // :3828
    reset_vc(vt, vga, io); // :3829
                           // :3830-3834 the palette triples (identical copy to
                           // reset_palette's — C runs both).
    let mut k = 0usize;
    for j in 0..16usize {
        vt.vc.vc_palette[k] = DEFAULT_RED[j] as u16;
        k += 1;
        vt.vc.vc_palette[k] = DEFAULT_GRN[j] as u16;
        k += 1;
        vt.vc.vc_palette[k] = DEFAULT_BLU[j] as u16;
        k += 1;
    }
    vt.vc.vc_def_color = DEFAULT_COLOR; // :3835
    vt.vc.vc_ulcolor = DEFAULT_UNDERLINE_COLOR; // :3836
    vt.vc.vc_itcolor = DEFAULT_ITALIC_COLOR; // :3837
    vt.vc.vc_halfcolor = VC_HALF_COLOR; // :3838
                                        // :3840 init_waitqueue_head(&vc->paste_wait) — recorded absent
    reset_terminal(vt, vga, io, do_clear); // :3841
}

/// `reset_terminal()` (vt.c:2263-2323), the `do_clear = FALSE`
/// golden leg (`vc_init(vc, currcons || !vc->vc_sw->con_save_screen)`
/// at :3895 → FALSE because vga_con HAS con_save_screen). The
/// `vt_reset_keyboard` leg (:2297) is the recorded vt↔kbd binding
/// absence (inventory 08).
fn reset_terminal(vt: &mut VtCore, vga: &mut VgaCon, io: &mut dyn VgaIo, do_clear: bool) {
    // :2287 `vc->vc_deccm = global_cursor_default` — the
    // vgacon_init fill from the LIVE si->flags (visual_init's
    // con_init leg ran first; -1 cannot reach here).
    let deccm = vga.global_cursor_default;
    debug_assert_ne!(deccm, -1);
    {
        let vc = &mut vt.vc;
        vc.vc_top = 0; // :2267
        vc.vc_bottom = vc.vc_rows as usize; // :2268
        vc.vc_state = ESNORMAL; // :2269
        vc.vc_priv = EPECMA; // :2270
        vc.vc_translate = LAT1_MAP; // :2271 (`set_translate
                                    // (LAT1_MAP, vc)` — the unimap-free identity; the
                                    // consolemap.c alloc leg is the recorded unimap absence)
        vc.state.gx_charset[0] = LAT1_MAP as u8; // :2272
        vc.state.gx_charset[1] = GRAF_MAP as u8; // :2273
        vc.state.charset = 0; // :2274
        vc.vc_need_wrap = false; // :2275
        vc.vc_report_mouse = 0; // :2276
        vc.vc_bracketed_paste = false; // :2277
        vc.vc_utf = DEFAULT_UTF8; // :2278
        vc.vc_utf_count = 0; // :2279
        vc.vc_disp_ctrl = 0; // :2281
        vc.vc_toggle_meta = 0; // :2282
        vc.vc_decscnm = false; // :2284
        vc.vc_decom = false; // :2285
        vc.vc_decawm = true; // :2286
        vc.vc_deccm = deccm; // :2287
        vc.vc_decim = false; // :2288
                             // :2290-2295 the saved-screen legs (vc_saved_screen NULL — era)
                             // :2297 vt_reset_keyboard — recorded kbd-binding absence
        vc.vc_cursor_type = CUR_DEFAULT; // :2301
        vc.vc_complement_mask = vc.vc_s_complement_mask; // :2302
        default_attr(vc); // :2304
        update_attr(vga, vc); // :2305
                              // :2307-2310 tab stops: bitmap_zero, set every 8th
        for w in vc.vc_tab_stop.iter_mut() {
            *w = 0;
        }
        let mut i = 0usize;
        while i < VC_TABSTOPS_COUNT {
            vc.vc_tab_stop[i / 64] |= 1 << (i % 64);
            i += 8;
        }
        vc.vc_bell_pitch = DEFAULT_BELL_PITCH; // :2311
        vc.vc_bell_duration = DEFAULT_BELL_DURATION; // :2312
        vc.vc_cur_blink_ms = DEFAULT_CURSOR_BLINK_MS; // :2313
        gotoxy(vc, 0, 0); // :2315
        save_cur(vc); // :2316
    }
    if do_clear {
        // :2317-2318 `if (do_clear) csi_J(vc, CSI_J_VISIBLE);` —
        // FALSE on the golden path (vga_con HAS con_save_screen).
        csi_j(vt, io, CsiJ::Visible);
    }
}

/// `con_init()` (vt.c:3849-3915) — the CON_INITCALL cell body.
/// PRECONDITION (mirrors C): the payload holds the console lock;
/// the caller renders the returned line (the :3904-3907 pr_info),
/// then performs `console_unlock()` (:3909) and
/// `register_console(&vt_console_driver)` (:3910-3912, the F.11b
/// registry leg, SILENT on the golden family).
pub fn con_init(
    vt: &mut VtCore,
    vga: &mut VgaCon,
    io: &mut dyn VgaIo,
) -> Result<ConInitLine, ConInitErr> {
    // :3854 console_lock() — the payload token (design §5.4).
    // :3856-3858: C's silent `conswitchp = &dummy_con` fallback is
    // OUT-OF-MODEL here (design S-1): the golden family always
    // installed vgacon in the setup_arch era (design R-1).
    match vt.conswitchp {
        None => return Err(ConInitErr::ConsWithpMissing),
        Some(DrvTag::Vga) => {}
    }
    // :3859 display_desc = conswitchp->con_startup()
    let display_desc = vgacon::startup(vga, io).map_err(ConInitErr::Startup)?;
    // (:3860-3865 the NULL-desc early return — unreachable in this
    // model: startup's refusals surface as Err above).

    // :3867-3877 the first-free-slot fill.
    for slot in vt.registered.iter_mut() {
        if slot.con.is_none() {
            slot.con = Some(DrvTag::Vga);
            slot.desc = display_desc;
            slot.flag = CON_DRIVER_FLAG_INIT;
            slot.first = 0;
            slot.last = MAX_NR_CONSOLES - 1;
            break;
        }
    }
    // :3879-3880 the con_driver_map fill.
    for m in vt.con_driver_map.iter_mut() {
        *m = Some(DrvTag::Vga);
    }
    // :3882-3885 the blankinterval/console_timer leg: DEAD
    // (blankinterval 0, vt.c:181 — pinned config; the timer object
    // itself is the recorded runtime obligation).
    debug_assert_eq!(
        vt.blankinterval, 0,
        "the console-blanking timer is the runtime-era obligation"
    );

    // :3887-3896 the single-vc loop (MIN_NR_CONSOLES = 1).
    for currcons in 0..MIN_NR_CONSOLES {
        // vc_cons[currcons].d = vc = kzalloc_obj(struct vc_data) —
        // the caller-owned zeroed static (design §5.1);
        // INIT_WORK(&vc_cons[].SAK_work) + tty_port_init are the
        // recorded inert absences (design §5.2).
        visual_init(vt, vga, currcons, true); // :3892
                                              // :3894 vc_screenbuf = kzalloc(vc_screenbuf_size) — the
                                              // static shadow; capacity gate (design §5.1):
        if vt.vc.vc_screenbuf_size as usize > SHADOW_WORDS * 2 {
            return Err(ConInitErr::ShadowCapacity {
                size: vt.vc.vc_screenbuf_size,
            });
        }
        vt.vc.vc_screenbuf = [0; SHADOW_WORDS]; // the kzalloc zero
                                                // :3895 vc_init(vc, currcons || !vc->vc_sw->con_save_screen)
                                                // — con_save_screen EXISTS (vgacon.c:1212) → do_clear =
                                                // (currcons != 0) = FALSE.
        let do_clear = currcons != 0;
        vc_init(vt, vga, io, do_clear);
    }

    // :3897-3898 currcons = fg_console = 0; master_display_fg = vc.
    vt.fg_console = 0;
    vt.master_display_fg = Some(0);

    // :3900-3904 the visible-console init legs.
    set_origin(vt, vga, io); // set_origin(vc)
    vgacon::vgacon_save_screen(vga, io, &mut vt.vc); // save_screen(vc)
    let (sx, sy) = (vt.vc.state.x, vt.vc.state.y); // the si->orig_*
    gotoxy(&mut vt.vc, sx, sy); // gotoxy(vc, vc->state.x, state.y)
    csi_j(vt, io, CsiJ::CursorToEnd); // csi_J(vc, CSI_J_CURSOR_TO_END)
    update_screen(vt, vga, io); // update_screen(vc)

    // :3905-3908 pr_info("Console: %s %s %dx%d\n", ...) — rendered
    // by the payload at the real print site (this crate stays
    // message-free; the line data returns here).
    Ok(ConInitLine {
        can_do_color: vt.vc.vc_can_do_color,
        desc: display_desc,
        cols: vt.vc.vc_cols,
        rows: vt.vc.vc_rows,
    })
}
