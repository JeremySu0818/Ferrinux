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
fn insert_unipair_and_clear() {
    let mut dict = UniPagedict::default();
    assert_eq!(con_insert_unipair(&mut dict, 0xe9, 0x42), 0);
    assert_eq!(conv_uni_to_pc(Some(&dict), 0xe9), 0x42);
    // Row initializes to 0xff for untouched glyphs.
    assert_eq!(dict.uni_pgdir[uni_index(0xe8)], 0xffff);
    assert_eq!(dict.sum, ((0x42u64) << 20) + 0xe9);
    // Shared dict: clear refuses (NeedNew).
    dict.refcount = 2;
    assert_eq!(con_do_clear_unimap(&mut dict), ClearOutcome::NeedNew);
    assert_eq!(conv_uni_to_pc(Some(&dict), 0xe9), 0x42);
    // Sole owner: cleared in place.
    dict.refcount = 1;
    assert_eq!(con_do_clear_unimap(&mut dict), ClearOutcome::Cleared);
    assert_eq!(dict.sum, 0);
    assert_eq!(conv_uni_to_pc(Some(&dict), 0xe9), -4);
}

fn uni_index(uni: u16) -> usize {
    (((uni >> 11) & 0x1f) as usize * 32 + ((uni >> 6) & 0x1f) as usize) * 64
        + (uni & 0x3f) as usize
}

#[test]
fn default_unimap_loads_all_pairs() {
    let mut dict = UniPagedict::default();
    let t = Translations::default();
    assert_eq!(con_set_default_unimap(&mut dict, &t), 0);
    // All 303 pairs inserted; spot checks from the table.
    assert_eq!(conv_uni_to_pc(Some(&dict), 0x263a), 1);
    assert_eq!(conv_uni_to_pc(Some(&dict), 0x0041), 0x41);
    assert!(dict.sum > 0);
    // Unify finds an identical twin.
    let mut twin = UniPagedict::default();
    assert_eq!(con_set_default_unimap(&mut twin, &t), 0);
    assert_eq!(con_unify_unimap(&dict, &[&twin]), Some(0));
    // A cleared dict does not unify.
    let empty = UniPagedict::default();
    assert_eq!(con_unify_unimap(&dict, &[&empty]), None);
}

#[test]
fn unshare_preserves_entries() {
    let mut old = UniPagedict {
        refcount: 2,
        ..Default::default()
    };
    con_insert_unipair(&mut old, 0x0041, 0x41);
    con_insert_unipair(&mut old, 0xe9, 0x42);
    con_insert_unipair(&mut old, 0x263a, 0x01);
    let new = con_unshare_unimap(&old);
    assert_eq!(new.refcount, 1);
    assert_eq!(conv_uni_to_pc(Some(&new), 0x0041), 0x41);
    assert_eq!(conv_uni_to_pc(Some(&new), 0xe9), 0x42);
    assert_eq!(conv_uni_to_pc(Some(&new), 0x263a), 0x01);
    assert_eq!(new.sum, old.sum);
}

#[test]
fn set_unimap_inserts_and_rebuilds() {
    let mut dict = UniPagedict::default();
    let t = Translations::default();
    assert_eq!(con_set_unimap(&mut dict, &[], &t), 0);
    assert_eq!(con_set_unimap(&mut dict, &[(0xe9, 0x42), (0xea, 0x43)], &t), 0);
    assert_eq!(conv_uni_to_pc(Some(&dict), 0xe9), 0x42);
    assert_eq!(conv_uni_to_pc(Some(&dict), 0xea), 0x43);
}

#[test]
fn copy_unimap_shares_refcount() {
    let mut src = UniPagedict {
        refcount: 1, // con_allocate_new
        ..Default::default()
    };
    con_insert_unipair(&mut src, 0xe9, 0x42);
    let mut dst: Option<UniPagedict> = None;
    assert_eq!(con_copy_unimap(&mut dst, &Some(src.clone())), 0);
    assert_eq!(dst.as_ref().unwrap().refcount, 2);
    assert_eq!(conv_uni_to_pc(dst.as_ref(), 0xe9), 0x42);
    // No source -> -EINVAL.
    assert_eq!(con_copy_unimap(&mut dst, &None), -22);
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
