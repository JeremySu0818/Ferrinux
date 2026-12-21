//! VT text selection (drivers/tty/vt/selection.c, pinned
//! v7.3.9): `vc_selection`, `vc_do_selection`,
//! `vc_selection_store_chars`, `screen_glyph`,
//! `invert_screen`, `complement_pos`.
//!
//! Recorded absences: `vc_uni_lines` (the unicode fast
//! path falls back to `inverse_translate` as in C),
//! `do_update_region` / `notify_update` (console redraw
//! notification), and the `set_selection_kernel` ioctl
//! entry (capability gate + tty lookup — the
//! `vc_selection` core is here).

use crate::consolemap::{self, inverse_translate, UniPagedict};
use crate::vgacon::VgaIo;
use crate::vt::{scr_rd16, scr_wr16, VcData};

/// `TIOCL_SELCHAR` / `TIOCL_SELWORD` / `TIOCL_SELLINE` /
/// `TIOCL_SELPOINTER` / `TIOCL_SELCLEAR`
/// (uapi/linux/tiocl.h).
pub const TIOCL_SELCHAR: u16 = 0x0001;
pub const TIOCL_SELWORD: u16 = 0x0002;
pub const TIOCL_SELLINE: u16 = 0x0004;
pub const TIOCL_SELPOINTER: u16 = 0x0008;
pub const TIOCL_SELCLEAR: u16 = 0x0010;

const SEL_BUF_CAP: usize = 4096;

/// `struct vc_selection` (selection.c:39-52).
#[derive(Clone, Debug)]
pub struct VcSelection {
    pub cons: Option<usize>, // vc number; None ≙ NULL
    pub buffer: [u8; SEL_BUF_CAP],
    pub buf_len: usize,
    pub start: i32,
    pub end: i32,
    // `complement_pos` statics (vt.c:782-813).
    pointer_old_offset: i32,
    pointer_old: u16,
}

impl Default for VcSelection {
    fn default() -> Self {
        VcSelection {
            cons: None,
            buffer: [0; SEL_BUF_CAP],
            buf_len: 0,
            start: -1,
            end: 0,
            pointer_old_offset: -1,
            pointer_old: 0,
        }
    }
}

/// `inwordLut[]` (selection.c:102-107).
pub static mut INWORD_LUT: [u32; 4] = [
    0x00000000,
    0x03FF_E000,
    0x87FF_FFFE,
    0x07FF_FFFE,
];

fn inword_lut() -> [u32; 4] {
    // SAFETY: single-threaded model; `sel_loadlut` is the
    // only writer and this read mirrors the C global.
    unsafe { core::ptr::read_volatile(core::ptr::addr_of!(INWORD_LUT)) }
}

/// `inword()` (selection.c:109-112).
pub fn inword(c: u32) -> bool {
    c > 0x7f || ((inword_lut()[c as usize >> 5] >> (c & 0x1f)) & 1) != 0
}

/// `sel_loadlut()` (selection.c:123-136).
pub fn sel_loadlut(lut: &[u32; 4]) -> i32 {
    // SAFETY: single-threaded model, mirrors the C global write.
    unsafe { core::ptr::write_volatile(core::ptr::addr_of_mut!(INWORD_LUT), *lut) };
    0
}

/// `screenpos(vc, offset, viewed=true)` (vt.c:317-323).
fn screenpos(vc: &VcData, offset: usize) -> usize {
    vc.vc_visible_origin + offset
}

/// `screen_glyph()` (vt.c:5056-5065).
pub fn screen_glyph(io: &mut dyn VgaIo, vc: &VcData, offset: usize) -> u16 {
    let w = scr_rd16(io, vc, screenpos(vc, offset));
    let mut c = w & 0xff;
    if w & (vc.vc_hi_font_mask as u16) != 0 {
        c |= 0x100;
    }
    c
}

/// `screen_glyph_unicode()` (vt.c:5067-5078): no
/// `vc_uni_lines` in this model, so the
/// `inverse_translate(..., true)` fallback is the leg.
pub fn screen_glyph_unicode(
    io: &mut dyn VgaIo,
    vc: &VcData,
    n: usize,
    dict: Option<&UniPagedict>,
) -> u32 {
    inverse_translate(dict, screen_glyph(io, vc, n * 2), true, consolemap::USER_MAP) as u32
}

/// `sel_pos()` (selection.c:66-73).
fn sel_pos(
    io: &mut dyn VgaIo,
    vc: &VcData,
    n: i32,
    unicode: bool,
    dict: Option<&UniPagedict>,
) -> u32 {
    if unicode {
        screen_glyph_unicode(io, vc, (n / 2) as usize, dict)
    } else {
        inverse_translate(dict, screen_glyph(io, vc, n as usize), false, consolemap::USER_MAP)
            as u32
    }
}

/// `invert_screen()` (vt.c:733-780) — the
/// `con_invert_region == NULL` fallback body (no
/// console provides the hook in this tree).
pub fn invert_screen(io: &mut dyn VgaIo, vc: &mut VcData, offset: i32, count: i32) {
    let mut p = screenpos(vc, offset as usize);
    let mut cnt = count / 2;
    while cnt > 0 {
        let a = scr_rd16(io, vc, p);
        let a = if !vc.vc_can_do_color {
            a ^ 0x0800
        } else if vc.vc_hi_font_mask == 0x100 {
            (a & 0x11ff) | ((a & 0xe000) >> 4) | ((a & 0x0e00) << 4)
        } else {
            (a & 0x88ff) | ((a & 0x7000) >> 4) | ((a & 0x0700) << 4)
        };
        scr_wr16(io, vc, p, a);
        p += 2;
        cnt -= 1;
    }
}

/// `complement_pos()` (vt.c:782-813) over `sel`'s
/// pointer statics.
pub fn complement_pos(io: &mut dyn VgaIo, vc: &mut VcData, sel: &mut VcSelection, offset: i32) {
    if sel.pointer_old_offset != -1
        && sel.pointer_old_offset >= 0
        && (sel.pointer_old_offset as usize) < vc.vc_screenbuf_size as usize
    {
        scr_wr16(io, vc, screenpos(vc, sel.pointer_old_offset as usize), sel.pointer_old);
    }
    sel.pointer_old_offset = offset;
    if offset != -1 && offset >= 0 && (offset as usize) < vc.vc_screenbuf_size as usize {
        let p = screenpos(vc, offset as usize);
        let old = scr_rd16(io, vc, p);
        sel.pointer_old = old;
        scr_wr16(io, vc, p, old ^ (vc.vc_complement_mask as u16));
    }
}

/// `clear_selection()` (selection.c:83-95).
pub fn clear_selection(io: &mut dyn VgaIo, vc: &mut VcData, sel: &mut VcSelection) {
    complement_pos(io, vc, sel, -1);
    if sel.start != -1 {
        let (s, e) = (sel.start, sel.end);
        invert_screen(io, vc, s, e - s + 2);
        sel.start = -1;
    }
}

/// `vc_selection_store_chars()` (selection.c:210-249):
/// walk `start..=end` by 2, emitting glyphs (UTF-8 when
/// unicode) with trailing-blank stripping and '\r' at
/// line ends.
pub fn vc_selection_store_chars(
    io: &mut dyn VgaIo,
    vc: &VcData,
    sel: &mut VcSelection,
    unicode: bool,
    dict: Option<&UniPagedict>,
) -> i32 {
    let mut out: [u8; SEL_BUF_CAP] = [0; SEL_BUF_CAP];
    let mut bp = 0usize;
    let mut obp = 0usize;
    let mut i = sel.start;
    while i <= sel.end {
        let c = sel_pos(io, vc, i, unicode, dict);
        if unicode {
            bp += store_utf8(c, &mut out[bp..]);
        } else {
            out[bp] = c as u8;
            bp += 1;
        }
        if c != b' ' as u32 {
            obp = bp;
        }
        if (i + 2) % vc.vc_size_row as i32 == 0 {
            if obp != bp {
                bp = obp;
                out[bp] = b'\r';
                bp += 1;
            }
            obp = bp;
        }
        i += 2;
    }
    sel.buffer = out;
    sel.buf_len = bp;
    0
}

/// `store_utf8()` (selection.c:143-184).
fn store_utf8(c: u32, out: &mut [u8]) -> usize {
    if c < 0x80 {
        out[0] = c as u8;
        1
    } else if c < 0x800 {
        out[0] = 0xc0 | (c >> 6) as u8;
        out[1] = 0x80 | (c & 0x3f) as u8;
        2
    } else if c < 0x10000 {
        out[0] = 0xe0 | (c >> 12) as u8;
        out[1] = 0x80 | ((c >> 6) & 0x3f) as u8;
        out[2] = 0x80 | (c & 0x3f) as u8;
        3
    } else {
        out[0] = 0xf0 | (c >> 18) as u8;
        out[1] = 0x80 | ((c >> 12) & 0x3f) as u8;
        out[2] = 0x80 | ((c >> 6) & 0x3f) as u8;
        out[3] = 0x80 | (c & 0x3f) as u8;
        4
    }
}

/// `struct tiocl_selection` (uapi/linux/tiocl.h): 1-based
/// user coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TioclSelection {
    pub xs: u32,
    pub ys: u32,
    pub xe: u32,
    pub ye: u32,
    pub sel_mode: u16,
}

/// `vc_selection()` (selection.c:338-368): clamp the
/// 1-based coordinates, SELCLEAR short-circuit, compute
/// byte offsets, switch consoles, dispatch. `mouse_reporting`
/// models the mouse_reporting() gate (the mouse_report
/// delivery is the mouse era; the early return is kept).
pub fn vc_selection(
    io: &mut dyn VgaIo,
    vc: &mut VcData,
    sel: &mut VcSelection,
    v: &mut TioclSelection,
    unicode: bool,
    dict: Option<&UniPagedict>,
    mouse_reporting: bool,
) -> i32 {
    if v.sel_mode == TIOCL_SELCLEAR {
        clear_selection(io, vc, sel);
        return 0;
    }
    v.xs = (v.xs.saturating_sub(1)).min(vc.vc_cols - 1);
    v.ys = (v.ys.saturating_sub(1)).min(vc.vc_rows - 1);
    v.xe = (v.xe.saturating_sub(1)).min(vc.vc_cols - 1);
    v.ye = (v.ye.saturating_sub(1)).min(vc.vc_rows - 1);
    if mouse_reporting && v.sel_mode & TIOCL_SELMOUSEREPORT != 0 {
        return 0; // mouse_report() delivery (mouse era)
    }
    let mut ps = v.ys as i32 * vc.vc_size_row as i32 + (v.xs << 1) as i32;
    let mut pe = v.ye as i32 * vc.vc_size_row as i32 + (v.xe << 1) as i32;
    if ps > pe {
        core::mem::swap(&mut ps, &mut pe);
    }
    if sel.cons != Some(vc.vc_num) {
        clear_selection(io, vc, sel);
        sel.cons = Some(vc.vc_num);
    }
    vc_do_selection(io, vc, sel, v.sel_mode, ps, pe, unicode, dict)
}

/// `TIOCL_SELMOUSEREPORT` / `TIOCL_SELBUTTONMASK`
/// (uapi/linux/tiocl.h).
pub const TIOCL_SELMOUSEREPORT: u16 = 0x0020;
pub const TIOCL_SELBUTTONMASK: u16 = 0x0030;

/// `paste_selection()` (selection.c:388-458) reduced to
/// its buffer-assembly core: the bracketed-paste
/// wrappers around `vc_sel.buffer`, written into `out`
/// (the tty_ldisc_receive_buf delivery + wait/throttle
/// loop is the tty era; the caller pushes the returned
/// bytes into the input queue). Returns the byte count.
pub fn paste_selection(sel: &VcSelection, bracketed: bool, out: &mut [u8]) -> usize {
    let mut n = 0usize;
    if bracketed {
        let start = b"\x1b[200~";
        let take = start.len().min(out.len() - n);
        out[n..n + take].copy_from_slice(&start[..take]);
        n += take;
    }
    let take = sel.buf_len.min(out.len() - n);
    out[n..n + take].copy_from_slice(&sel.buffer[..take]);
    n += take;
    if bracketed && n < out.len() {
        let end = b"\x1b[201~";
        let take = end.len().min(out.len() - n);
        out[n..n + take].copy_from_slice(&end[..take]);
        n += take;
    }
    n
}

/// `vc_do_selection()` (selection.c:251-336). `unicode`
/// models `vt_do_kdgkbmode(fg_console) == K_UNICODE`.
#[allow(clippy::too_many_arguments)] // the pinned vc_do_selection context
pub fn vc_do_selection(
    io: &mut dyn VgaIo,
    vc: &mut VcData,
    sel: &mut VcSelection,
    mode: u16,
    ps: i32,
    pe: i32,
    unicode: bool,
    dict: Option<&UniPagedict>,
) -> i32 {
    let size_row = vc.vc_size_row as i32;
    let (new_sel_start, mut new_sel_end) = match mode {
        TIOCL_SELCHAR => (ps, pe),
        TIOCL_SELWORD => {
            let spc = sel_pos(io, vc, ps, unicode, dict) == b' ' as u32;
            let mut s = ps;
            let mut p = ps;
            loop {
                if (spc && sel_pos(io, vc, p, unicode, dict) != b' ' as u32)
                    || (!spc && !inword(sel_pos(io, vc, p, unicode, dict)))
                {
                    break;
                }
                s = p;
                if p % size_row == 0 {
                    break;
                }
                p -= 2;
            }
            let spc = sel_pos(io, vc, pe, unicode, dict) == b' ' as u32;
            let mut e = pe;
            let mut p = pe;
            loop {
                if (spc && sel_pos(io, vc, p, unicode, dict) != b' ' as u32)
                    || (!spc && !inword(sel_pos(io, vc, p, unicode, dict)))
                {
                    break;
                }
                e = p;
                if (p + 2) % size_row == 0 {
                    break;
                }
                p += 2;
            }
            (s, e)
        }
        TIOCL_SELLINE => (
            ps.div_euclid(size_row) * size_row,
            pe.div_euclid(size_row) * size_row + size_row - 2,
        ),
        TIOCL_SELPOINTER => {
            complement_pos(io, vc, sel, pe);
            return 0;
        }
        _ => return -22, // -EINVAL
    };
    // remove the pointer
    complement_pos(io, vc, sel, -1);
    // select to end of line if on trailing space
    if new_sel_end > new_sel_start
        && (new_sel_end % size_row != 0 && (new_sel_end + 2) % size_row != 0)
        && sel_pos(io, vc, new_sel_end, unicode, dict) == b' ' as u32
    {
        let mut p = new_sel_end + 2;
        loop {
            if sel_pos(io, vc, p, unicode, dict) != b' ' as u32
                || p % size_row == 0
                || (p + 2) % size_row == 0
            {
                break;
            }
            p += 2;
        }
        if sel_pos(io, vc, p, unicode, dict) == b' ' as u32 {
            new_sel_end = p;
        }
    }
    if sel.start == -1 {
        invert_screen(io, vc, new_sel_start, new_sel_end - new_sel_start + 2);
    } else if new_sel_start == sel.start {
        if new_sel_end == sel.end {
            return 0;
        } else if new_sel_end > sel.end {
            invert_screen(io, vc, sel.end + 2, new_sel_end - sel.end);
        } else {
            invert_screen(io, vc, new_sel_end + 2, sel.end - new_sel_end);
        }
    } else if new_sel_end == sel.end {
        if new_sel_start < sel.start {
            invert_screen(io, vc, new_sel_start, sel.start - new_sel_start);
        } else {
            invert_screen(io, vc, sel.start, new_sel_start - sel.start);
        }
    } else {
        clear_selection(io, vc, sel);
        invert_screen(io, vc, new_sel_start, new_sel_end - new_sel_start + 2);
    }
    sel.start = new_sel_start;
    sel.end = new_sel_end;
    vc_selection_store_chars(io, vc, sel, unicode, dict)
}
