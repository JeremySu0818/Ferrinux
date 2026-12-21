//! VT selection host cells (drivers/tty/vt/selection.c):
//! screen_glyph, invert_screen, char/word/line modes,
//! store_chars trailing-blank handling.

use drivers_tty::consolemap::{set_inverse_transl, Translations, UniPagedict};
use drivers_tty::selection::*;
use drivers_tty::vgacon::VgaIo;
use drivers_tty::vt::VcData;

struct FakeVga {
    vram: Vec<u16>,
}

impl VgaIo for FakeVga {
    fn in8(&mut self, _addr: u16) -> u8 {
        0
    }
    fn out8(&mut self, _addr: u16, _val: u8) {}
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

/// A 10-wide x 2-row console whose shadow holds `text`
/// (each byte a glyph with attr 0x07).
/// A default dict with the USER_MAP inverse built.
fn test_dict() -> UniPagedict {
    let mut dict = UniPagedict::default();
    set_inverse_transl(&mut dict, drivers_tty::consolemap::USER_MAP, &Translations::default());
    dict
}

fn console(text: &[u8]) -> VcData {
    let mut vc = VcData::zeroed();
    vc.vc_cols = 10;
    vc.vc_rows = 2;
    vc.vc_size_row = 20; // 10 cells * 2 bytes
    vc.vc_screenbuf_size = 40;
    vc.vc_visible_origin = 0;
    vc.vc_hi_font_mask = 0; // 8x8 font: no hi-font bit
    vc.vc_complement_mask = 0x8000;
    vc.vc_can_do_color = true;
    for (i, &b) in text.iter().enumerate() {
        vc.vc_screenbuf[i] = 0x0700 | b as u16;
    }
    vc
}

#[test]
fn screen_glyph_reads_shadow() {
    let mut io = FakeVga { vram: vec![0; 0x1000] };
    let vc = console(b"hello worl");
    assert_eq!(screen_glyph(&mut io, &vc, 0), b'h' as u16);
    assert_eq!(screen_glyph(&mut io, &vc, 8), b'o' as u16);
}

#[test]
fn char_selection_stores_text() {
    let mut io = FakeVga { vram: vec![0; 0x1000] };
    let mut vc = console(b"hello worl");
    let mut sel = VcSelection::default();
    let dict = test_dict();
    // Select "hello" (offsets 0..=8).
    assert_eq!(
        vc_do_selection(&mut io, &mut vc, &mut sel, TIOCL_SELCHAR, 0, 8, false, Some(&dict)),
        0
    );
    assert_eq!((sel.start, sel.end), (0, 8));
    assert_eq!(&sel.buffer[..sel.buf_len], b"hello");
    // The selected cells were inverted (color leg:
    // (a & 0x88ff) | ((a & 0x7000) >> 4) | ((a & 0x0700) << 4)).
    assert_eq!(vc.vc_screenbuf[0], 0x7068);
    // Clear restores.
    clear_selection(&mut io, &mut vc, &mut sel);
    assert_eq!(sel.start, -1);
    assert_eq!(vc.vc_screenbuf[0], 0x0700 | b'h' as u16);
}

#[test]
fn word_selection_expands_to_word() {
    let mut io = FakeVga { vram: vec![0; 0x1000] };
    // "ab cd" + spaces: pressing inside "cd" selects it.
    let mut vc = console(b"ab cd    ");
    let mut sel = VcSelection::default();
    let dict = test_dict();
    // ps = offset of 'c' (index 3 -> offset 6), pe = 'd' (8).
    assert_eq!(
        vc_do_selection(&mut io, &mut vc, &mut sel, TIOCL_SELWORD, 6, 8, false, Some(&dict)),
        0
    );
    assert_eq!((sel.start, sel.end), (6, 8));
    assert_eq!(&sel.buffer[..sel.buf_len], b"cd");
}

#[test]
fn line_selection_rounds_to_row() {
    let mut io = FakeVga { vram: vec![0; 0x1000] };
    let mut vc = console(b"0123456789abcdefghij");
    let mut sel = VcSelection::default();
    let dict = test_dict();
    assert_eq!(
        vc_do_selection(&mut io, &mut vc, &mut sel, TIOCL_SELLINE, 4, 26, false, Some(&dict)),
        0
    );
    assert_eq!((sel.start, sel.end), (0, 38));
}

#[test]
fn selpointer_and_invalid_mode() {
    let mut io = FakeVga { vram: vec![0; 0x1000] };
    let mut vc = console(b"hello worl");
    let mut sel = VcSelection::default();
    let dict = test_dict();
    assert_eq!(
        vc_do_selection(&mut io, &mut vc, &mut sel, TIOCL_SELPOINTER, 0, 4, false, Some(&dict)),
        0
    );
    assert_eq!(vc.vc_screenbuf[2], (0x0700 | b'l' as u16) ^ 0x8000);
    // Pointer -1 restores the cell.
    assert_eq!(
        vc_do_selection(&mut io, &mut vc, &mut sel, TIOCL_SELPOINTER, 0, -1, false, Some(&dict)),
        0
    );
    assert_eq!(vc.vc_screenbuf[2], 0x0700 | b'l' as u16);
    assert_eq!(
        vc_do_selection(&mut io, &mut vc, &mut sel, 0x0040, 0, 4, false, Some(&dict)),
        -22
    );
}

#[test]
fn vc_selection_dispatch_and_paste() {
    let mut io = FakeVga { vram: vec![0; 0x1000] };
    let mut vc = console(b"hello worl");
    vc.vc_num = 3;
    let mut sel = VcSelection::default();
    let dict = test_dict();
    // 1-based (1,1) -> (5,1): "hello".
    let mut v = TioclSelection {
        xs: 1,
        ys: 1,
        xe: 5,
        ye: 1,
        sel_mode: TIOCL_SELCHAR,
    };
    assert_eq!(vc_selection(&mut io, &mut vc, &mut sel, &mut v, false, Some(&dict), false), 0);
    assert_eq!((sel.start, sel.end), (0, 8));
    assert_eq!(&sel.buffer[..sel.buf_len], b"hello");
    // Paste with bracketed paste wraps the selection.
    let mut out = [0u8; 32];
    let n = paste_selection(&sel, true, &mut out);
    assert_eq!(&out[..n], b"\x1b[200~hello\x1b[201~");
    // Without bracketing: raw buffer.
    let n = paste_selection(&sel, false, &mut out);
    assert_eq!(&out[..n], b"hello");
    // SELCLEAR clears.
    let mut v = TioclSelection {
        sel_mode: TIOCL_SELCLEAR,
        ..Default::default()
    };
    assert_eq!(vc_selection(&mut io, &mut vc, &mut sel, &mut v, false, Some(&dict), false), 0);
    assert_eq!(sel.start, -1);
}

#[test]
fn inword_table_defaults() {
    assert!(inword(b'a' as u32));
    assert!(inword(b'Z' as u32));
    assert!(inword(b'5' as u32));
    assert!(!inword(b' ' as u32));
    assert!(inword(b'.' as u32)); // digit/'-./' band
    assert!(inword(0x100));
    sel_loadlut(&[0; 4]);
    assert!(!inword(b'a' as u32));
    sel_loadlut(&[0x00000000, 0x03FF_E000, 0x87FF_FFFE, 0x07FF_FFFE]);
    assert!(inword(b'a' as u32));
}
