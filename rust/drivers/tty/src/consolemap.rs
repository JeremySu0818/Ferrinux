//! Console translation maps + the `uni_pagedict`
//! (drivers/tty/vt/consolemap.c, pinned v7.3.9):
//! `translations[]` (four default maps), `conv_uni_to_pc`,
//! `set_inverse_transl`, `set_inverse_trans_unicode`,
//! `inverse_translate`, `set_translate`.
//!
//! Recorded absences: font loading (`load_font`,
//! `set_font`, `dfont_unicount` population of
//! `uni_pgdir` — the pagedict starts empty, so only the
//! direct-to-font fast path resolves), `set_glyph`,
//! `con_get_trans_old`, and `console_map_init`'s
//! `dflt` allocation.

#[path = "translations.rs"]
pub mod translations;

pub const LAT1_MAP: usize = 0;
pub const GRAF_MAP: usize = 1;
pub const IBMPC_MAP: usize = 2;
pub const USER_MAP: usize = 3;
pub const LAST_MAP: usize = USER_MAP;
pub const E_TABSZ: usize = 256;
pub const MAX_GLYPH: usize = 512;
pub const UNI_DIRS: usize = 32;
pub const UNI_DIR_ROWS: usize = 32;
pub const UNI_ROW_GLYPHS: usize = 64;
pub const UNI_DIRECT_BASE: u32 = 0xf000;
pub const UNI_DIRECT_MASK: u32 = 0x01ff;

/// `translations[][E_TABSZ]` (consolemap.c:41-180): the
/// four default maps, transcribed from the pinned source
/// into `translations.rs`.
#[derive(Clone, Debug)]
pub struct Translations {
    pub maps: [[u16; E_TABSZ]; 4],
}

impl Default for Translations {
    fn default() -> Self {
        Translations {
            maps: [
                translations::LAT1_DEFAULT,
                translations::GRAF_DEFAULT,
                translations::IBMPC_DEFAULT,
                translations::USER_DEFAULT,
            ],
        }
    }
}

fn uni_dir(uni: u32) -> usize {
    ((uni >> 11) & 0x1f) as usize
}
fn uni_row(uni: u32) -> usize {
    ((uni >> 6) & 0x1f) as usize
}
fn uni_glyph(uni: u32) -> usize {
    (uni & 0x3f) as usize
}
fn uni_encode(dir: usize, row: usize, glyph: usize) -> u16 {
    (dir as u16) << 11 | (row as u16) << 6 | glyph as u16
}

/// `struct uni_pagedict` (consolemap.c:216-222): the
/// 32×32×64 glyph table as a flat array; `dir_present` /
/// `row_present` model the C NULL pointers.
#[derive(Clone, Debug)]
pub struct UniPagedict {
    pub uni_pgdir: [u16; UNI_DIRS * UNI_DIR_ROWS * UNI_ROW_GLYPHS],
    pub dir_present: [bool; UNI_DIRS],
    pub row_present: [[bool; UNI_DIR_ROWS]; UNI_DIRS],
    pub refcount: u64,
    pub sum: u64,
    pub inverse_translations: [[u8; MAX_GLYPH]; LAST_MAP + 1],
    pub inverse_trans_unicode: [u16; MAX_GLYPH],
    pub inverse_trans_unicode_present: bool,
}

impl Default for UniPagedict {
    fn default() -> Self {
        UniPagedict {
            uni_pgdir: [0; UNI_DIRS * UNI_DIR_ROWS * UNI_ROW_GLYPHS],
            dir_present: [false; UNI_DIRS],
            row_present: [[false; UNI_DIR_ROWS]; UNI_DIRS],
            refcount: 0,
            sum: 0,
            inverse_translations: [[0; MAX_GLYPH]; LAST_MAP + 1],
            inverse_trans_unicode: [0; MAX_GLYPH],
            inverse_trans_unicode_present: false,
        }
    }
}

impl UniPagedict {
    /// Set one pagedict entry (the font-load write path;
    /// `set_glyph`'s allocation legs are a recorded absence).
    pub fn set_entry(&mut self, uni: u32, glyph: u16) {
        let (d, r, g) = (uni_dir(uni), uni_row(uni), uni_glyph(uni));
        self.dir_present[d] = true;
        self.row_present[d][r] = true;
        self.uni_pgdir[(d * UNI_DIR_ROWS + r) * UNI_ROW_GLYPHS + g] = glyph;
    }
}

/// `conv_uni_to_pc()` (consolemap.c:850-882): direct-zone
/// fast path, else the pagedict walk. `dict` stands in
/// for `*conp->uni_pagedict_loc`.
pub fn conv_uni_to_pc(dict: Option<&UniPagedict>, ucs: i64) -> i32 {
    if ucs > 0xffff {
        return -4;
    }
    if ucs < 0x20 {
        return -1;
    }
    if (ucs as u32 & !UNI_DIRECT_MASK) == UNI_DIRECT_BASE {
        return (ucs as u32 & UNI_DIRECT_MASK) as i32;
    }
    let Some(dict) = dict else {
        return -3;
    };
    let (d, r, g) = (uni_dir(ucs as u32), uni_row(ucs as u32), uni_glyph(ucs as u32));
    if !dict.dir_present[d] {
        return -4;
    }
    if !dict.row_present[d][r] {
        return -4;
    }
    let glyph = dict.uni_pgdir[(d * UNI_DIR_ROWS + r) * UNI_ROW_GLYPHS + g];
    if (glyph as usize) >= MAX_GLYPH {
        return -4;
    }
    glyph as i32
}

/// `set_inverse_transl()` (consolemap.c:226-251): build
/// the map's glyph→character inverse table. The
/// `inv[glyph] < 32` preference is preserved exactly.
pub fn set_inverse_transl(dict: &mut UniPagedict, m: usize, trans: &Translations) {
    dict.inverse_translations[m] = [0; MAX_GLYPH];
    for ch in 0..E_TABSZ {
        let glyph = conv_uni_to_pc(Some(dict), trans.maps[m][ch] as i64);
        if glyph >= 0 && (glyph as usize) < MAX_GLYPH && dict.inverse_translations[m][glyph as usize] < 32 {
            dict.inverse_translations[m][glyph as usize] = ch as u8;
        }
    }
}

/// `set_inverse_trans_unicode()` (consolemap.c:253-283).
pub fn set_inverse_trans_unicode(dict: &mut UniPagedict) {
    dict.inverse_trans_unicode = [0; MAX_GLYPH];
    dict.inverse_trans_unicode_present = true;
    for d in 0..UNI_DIRS {
        if !dict.dir_present[d] {
            continue;
        }
        for r in 0..UNI_DIR_ROWS {
            if !dict.row_present[d][r] {
                continue;
            }
            for g in 0..UNI_ROW_GLYPHS {
                let glyph = dict.uni_pgdir[(d * UNI_DIR_ROWS + r) * UNI_ROW_GLYPHS + g];
                if (glyph as usize) < MAX_GLYPH
                    && dict.inverse_trans_unicode[glyph as usize] < 32
                {
                    dict.inverse_trans_unicode[glyph as usize] = uni_encode(d, r, g);
                }
            }
        }
    }
}

/// `inverse_translate()` (consolemap.c:301-324).
pub fn inverse_translate(
    dict: Option<&UniPagedict>,
    glyph: u16,
    use_unicode: bool,
    inv_translate_map: usize,
) -> u16 {
    if (glyph as usize) >= MAX_GLYPH {
        return 0;
    }
    let Some(dict) = dict else {
        return glyph;
    };
    if use_unicode {
        if !dict.inverse_trans_unicode_present {
            return glyph;
        }
        return dict.inverse_trans_unicode[glyph as usize];
    }
    dict.inverse_translations[inv_translate_map][glyph as usize] as u16
}

/// `set_translate()` (consolemap.c:287-290).
pub fn set_translate(trans: &Translations, m: usize) -> &[u16; E_TABSZ] {
    &trans.maps[m]
}
