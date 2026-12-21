//! consolemap host cells (drivers/tty/vt/consolemap.c):
//! default tables, conv_uni_to_pc, inverse tables.

use drivers_tty::consolemap::*;

#[test]
fn default_tables_pinned() {
    let t = Translations::default();
    // LAT1 is the identity mapping.
    assert_eq!(t.maps[LAT1_MAP][0x61], 0x61);
    assert_eq!(t.maps[LAT1_MAP][0xff], 0xff);
    // USER is the 0xf000|c direct marker.
    assert_eq!(t.maps[USER_MAP][0], 0xf000);
    assert_eq!(t.maps[USER_MAP][0x61], 0xf061);
    assert_eq!(t.maps[USER_MAP][0xff], 0xf0ff);
    // GRAF/IBMPC spot values from the pinned tables.
    assert_eq!(t.maps[IBMPC_MAP][0x7f], 0x2302);
    assert_eq!(t.maps[IBMPC_MAP][0x61], 0x61);
}

#[test]
fn conv_uni_to_pc_legs() {
    assert_eq!(conv_uni_to_pc(None, 0x10000), -4);
    assert_eq!(conv_uni_to_pc(None, 0x10), -1);
    // Direct zone resolves without a dict.
    assert_eq!(conv_uni_to_pc(None, 0xf041), 0x41);
    assert_eq!(conv_uni_to_pc(None, 0xf1ff), 0x1ff);
    // Non-direct without a dict -> -3.
    assert_eq!(conv_uni_to_pc(None, 0xe9), -3);
    let mut dict = UniPagedict::default();
    assert_eq!(conv_uni_to_pc(Some(&dict), 0xe9), -4); // no dir
    dict.set_entry(0xe9, 0x42);
    assert_eq!(conv_uni_to_pc(Some(&dict), 0xe9), 0x42);
    // Glyph >= MAX_GLYPH -> -4.
    dict.set_entry(0xea, 512);
    assert_eq!(conv_uni_to_pc(Some(&dict), 0xea), -4);
}

#[test]
fn inverse_transl_user_map() {
    let mut dict = UniPagedict::default();
    let t = Translations::default();
    set_inverse_transl(&mut dict, USER_MAP, &t);
    // Every USER entry is direct: glyph c -> ch c.
    for c in 0..256usize {
        assert_eq!(dict.inverse_translations[USER_MAP][c], c as u8);
    }
    assert_eq!(inverse_translate(Some(&dict), 0x61, false, USER_MAP), 0x61);
    assert_eq!(inverse_translate(None, 0x61, false, USER_MAP), 0x61);
    assert_eq!(inverse_translate(Some(&dict), 512, false, USER_MAP), 0);
}

#[test]
fn inverse_trans_unicode_from_pagedict() {
    let mut dict = UniPagedict::default();
    dict.set_entry(0xe9, 0x42);
    dict.set_entry(0xe8, 0x42); // collides: ascending (d, r, g)
    // iteration visits 0xe8 first; its value >= 32 blocks
    // the later 0xe9 overwrite.
    set_inverse_trans_unicode(&mut dict);
    assert_eq!(inverse_translate(Some(&dict), 0x42, true, USER_MAP), 0xe8);
    assert!(dict.inverse_trans_unicode_present);
}
