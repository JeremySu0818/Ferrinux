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

#[path = "defmap.rs"]
pub mod defmap;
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

/// `con_insert_unipair()` (consolemap.c:506-535): insert
/// `unicode` at `fontpos`, allocating the dir/row (rows
/// initialize to `0xff`) and accumulating `p->sum`.
pub fn con_insert_unipair(dict: &mut UniPagedict, unicode: u16, fontpos: u16) -> i32 {
    let (d, r, g) = (uni_dir(unicode as u32), uni_row(unicode as u32), uni_glyph(unicode as u32));
    if !dict.dir_present[d] {
        dict.dir_present[d] = true;
    }
    if !dict.row_present[d][r] {
        dict.row_present[d][r] = true;
        for gg in 0..UNI_ROW_GLYPHS {
            dict.uni_pgdir[(d * UNI_DIR_ROWS + r) * UNI_ROW_GLYPHS + gg] = 0xffff;
        }
    }
    dict.uni_pgdir[(d * UNI_DIR_ROWS + r) * UNI_ROW_GLYPHS + g] = fontpos;
    dict.sum = dict.sum.wrapping_add(((fontpos as u64) << 20) + unicode as u64);
    0
}

/// `con_release_unimap()` (consolemap.c:423-448): free
/// the pagedict contents and inverse tables.
pub fn con_release_unimap(dict: &mut UniPagedict) {
    dict.uni_pgdir = [0; UNI_DIRS * UNI_DIR_ROWS * UNI_ROW_GLYPHS];
    dict.dir_present = [false; UNI_DIRS];
    dict.row_present = [[false; UNI_DIR_ROWS]; UNI_DIRS];
    dict.inverse_translations = [[0; MAX_GLYPH]; LAST_MAP + 1];
    dict.inverse_trans_unicode = [0; MAX_GLYPH];
    dict.inverse_trans_unicode_present = false;
}

/// Outcome of `con_do_clear_unimap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearOutcome {
    /// Sole owner: dict cleared in place.
    Cleared,
    /// Shared (refcount > 1): caller must `con_allocate_new`.
    NeedNew,
}

/// `con_do_clear_unimap()` (consolemap.c:556-570) over a
/// single dict (the `!old` case is the caller's).
pub fn con_do_clear_unimap(dict: &mut UniPagedict) -> ClearOutcome {
    if dict.refcount > 1 {
        return ClearOutcome::NeedNew;
    }
    dict.sum = 0;
    con_release_unimap(dict);
    ClearOutcome::Cleared
}

/// `con_unify_unimap()` (consolemap.c:464-503): find a
/// candidate dict with the same `sum` and a deep-equal
/// `uni_pgdir`. Returns the candidate index when found
/// (caller switches the vc to it and frees `dict1`).
pub fn con_unify_unimap(dict1: &UniPagedict, candidates: &[&UniPagedict]) -> Option<usize> {
    candidates.iter().position(|dict2| {
        if dict2.sum != dict1.sum {
            return false;
        }
        for d in 0..UNI_DIRS {
            if dict1.dir_present[d] != dict2.dir_present[d] {
                return false;
            }
            if !dict1.dir_present[d] {
                continue;
            }
            for r in 0..UNI_DIR_ROWS {
                if dict1.row_present[d][r] != dict2.row_present[d][r] {
                    return false;
                }
                if !dict1.row_present[d][r] {
                    continue;
                }
                if dict1.uni_pgdir[(d * UNI_DIR_ROWS + r) * UNI_ROW_GLYPHS
                    ..(d * UNI_DIR_ROWS + r + 1) * UNI_ROW_GLYPHS]
                    != dict2.uni_pgdir[(d * UNI_DIR_ROWS + r) * UNI_ROW_GLYPHS
                        ..(d * UNI_DIR_ROWS + r + 1) * UNI_ROW_GLYPHS]
                {
                    return false;
                }
            }
        }
        true
    })
}

/// `con_unshare_unimap()` (consolemap.c:573-635): copy
/// every non-`0xffff` entry of `old` into a fresh dict,
/// walking (dir, row, glyph) with the running `uni`
/// counter that advances over empty dirs/rows too.
pub fn con_unshare_unimap(old: &UniPagedict) -> UniPagedict {
    let mut new = UniPagedict {
        refcount: 1,
        ..Default::default()
    };
    let mut uni: u32 = 0;
    for d in 0..UNI_DIRS {
        if !old.dir_present[d] {
            uni += (UNI_DIR_ROWS * UNI_ROW_GLYPHS) as u32;
            continue;
        }
        for r in 0..UNI_DIR_ROWS {
            if !old.row_present[d][r] {
                uni += UNI_ROW_GLYPHS as u32;
                continue;
            }
            for g in 0..UNI_ROW_GLYPHS {
                let v = old.uni_pgdir[(d * UNI_DIR_ROWS + r) * UNI_ROW_GLYPHS + g];
                if v != 0xffff {
                    con_insert_unipair(&mut new, uni as u16, v);
                }
                uni += 1;
            }
        }
    }
    new
}

/// `con_set_unimap()` (consolemap.c:637-678) over a dict
/// the caller has already unshared (or sole-owned):
/// insert the user pairs, then rebuild every inverse.
/// The `con_unify_unimap` merge is the caller's (it
/// needs the candidate set); `ct == 0` is a no-op.
pub fn con_set_unimap(dict: &mut UniPagedict, pairs: &[(u16, u16)], trans: &Translations) -> i32 {
    if pairs.is_empty() {
        return 0;
    }
    for &(unicode, fontpos) in pairs {
        con_insert_unipair(dict, unicode, fontpos);
    }
    for m in LAT1_MAP..=LAST_MAP {
        set_inverse_transl(dict, m, trans);
    }
    set_inverse_trans_unicode(dict);
    0
}

/// `con_copy_unimap()` (consolemap.c:747-775) over value
/// dicts: the destination's old dict is released
/// (refcount--, dropped at 0) and the source is
/// refcount-shared. `None` on either side models the
/// C `!*src->uni_pagedict_loc` / empty-dst legs.
pub fn con_copy_unimap(dst: &mut Option<UniPagedict>, src: &Option<UniPagedict>) -> i32 {
    let Some(src) = src else {
        return -22; // -EINVAL
    };
    if dst.as_ref().is_some_and(|d| d.sum == src.sum && d.uni_pgdir == src.uni_pgdir) {
        return 0; // `*dst->loc == *src->loc` (value equality)
    }
    // Release the destination's old dict (refcount--,
    // dropped when it reaches 0 — value semantics).
    let _ = dst.take();
    let mut shared = src.clone();
    shared.refcount += 1;
    *dst = Some(shared);
    0
}

/// `con_set_default_unimap()` (consolemap.c:680-743) over
/// a fresh dict: clear, load all `dfont_unitable` pairs
/// (303 entries), then build every map's inverse table
/// and the unicode inverse. The `dflt` sharing fast path
/// is caller state (refcounted `dflt`).
pub fn con_set_default_unimap(dict: &mut UniPagedict, trans: &Translations) -> i32 {
    dict.refcount = 1;
    let _ = con_do_clear_unimap(dict);
    let mut dfont = 0usize;
    for fontpos in 0..256usize {
        for _ in 0..defmap::DFONT_UNICOUNT[fontpos] {
            con_insert_unipair(dict, defmap::DFONT_UNITABLE[dfont], fontpos as u16);
            dfont += 1;
        }
    }
    for m in LAT1_MAP..=LAST_MAP {
        set_inverse_transl(dict, m, trans);
    }
    set_inverse_trans_unicode(dict);
    0
}
