//! Keyboard ioctl host cells (drivers/tty/vt/keyboard.c,
//! vt_ioctl.c): kbd mode/meta, keymap read/write + allocation,
//! LED flags/lights, KDSETMODE legs.

use drivers_tty::kbd::*;
use drivers_tty::vt::{VcData, KD_GRAPHICS, KD_TEXT};

#[test]
fn kbdmode_roundtrip_and_invalid() {
    let mut t = KbdTable::default();
    assert_eq!(vt_do_kdgkbmode(&t, 0), K_XLATE);
    assert_eq!(vt_do_kdskbmode(&mut t, 0, K_UNICODE), 0);
    assert_eq!(vt_do_kdgkbmode(&t, 0), K_UNICODE);
    assert_eq!(vt_do_kdskbmode(&mut t, 0, K_RAW), 0);
    assert_eq!(vt_do_kdgkbmode(&t, 0), K_RAW);
    assert_eq!(vt_do_kdskbmode(&mut t, 0, 0x09), -22);
    assert_eq!(vt_do_kdgkbmode(&t, 0), K_RAW); // unchanged
    // Per-console state.
    assert_eq!(vt_do_kdgkbmode(&t, 1), K_XLATE);
}

#[test]
fn kbmeta_roundtrip() {
    let mut t = KbdTable::default();
    assert_eq!(vt_do_kdgkbmeta(&t, 0), K_METABIT);
    assert_eq!(vt_do_kdskbmeta(&mut t, 0, K_ESCPREFIX), 0);
    assert_eq!(vt_do_kdgkbmeta(&t, 0), K_ESCPREFIX);
    assert_eq!(vt_do_kdskbmeta(&mut t, 0, K_METABIT), 0);
    assert_eq!(vt_do_kdgkbmeta(&t, 0), K_METABIT);
    assert_eq!(vt_do_kdskbmeta(&mut t, 0, 0x02), -22);
}

#[test]
fn kbent_unallocated_map() {
    let t = KbdTable::default();
    // Unallocated map: idx 0 -> K_NOSUCHMAP, else K_HOLE.
    assert_eq!(vt_kdgkbent(&t, VC_XLATE_M, 0, 3), K_NOSUCHMAP);
    assert_eq!(vt_kdgkbent(&t, VC_XLATE_M, 5, 3), K_HOLE);
    // Map 0 starts allocated with K_HOLE entries.
    assert_eq!(vt_kdgkbent(&t, VC_XLATE_M, 5, 0), K_HOLE);
}

#[test]
fn kdskbent_allocates_and_reads_back() {
    let mut t = KbdTable::default();
    let val = k_(KT_LATIN, b'a' as u16);
    assert_eq!(vt_kdskbent(&mut t, VC_XLATE_M, 30, 1, val, false, true), 0);
    assert_eq!(vt_kdgkbent(&t, VC_XLATE_M, 30, 1), val);
    assert_eq!(t.keymap_count, 2);
    // Out-of-range KVAL for the type -> -EINVAL.
    assert_eq!(vt_kdskbent(&mut t, VC_XLATE_M, 31, 1, k_(KT_CUR, 9), false, true), -22);
    // KVAL bound check precedes allocation: a bad write to a
    // fresh map leaves it unallocated.
    assert_eq!(vt_kdskbent(&mut t, VC_XLATE_M, 31, 2, k_(KT_CUR, 9), false, true), -22);
    assert!(!t.map_allocated[2]);
    // idx 0 assignment is a validity probe only.
    assert_eq!(vt_kdskbent(&mut t, VC_XLATE_M, 0, 1, val, false, true), 0);
    assert_eq!(vt_kdgkbent(&t, VC_XLATE_M, 0, 1), K_ALLOCATED);
    // Deallocate.
    assert_eq!(vt_kdskbent(&mut t, VC_XLATE_M, 0, 1, K_NOSUCHMAP, false, true), 0);
    assert!(!t.map_allocated[1]);
    assert_eq!(t.keymap_count, 1);
    assert_eq!(vt_kdgkbent(&t, VC_XLATE_M, 30, 1), K_HOLE);
}

#[test]
fn kdskbent_sak_needs_cap_sys_admin() {
    let mut t = KbdTable::default();
    assert_eq!(vt_kdskbent(&mut t, VC_XLATE_M, 30, 0, K_SAK, false, false), -1);
    assert_eq!(vt_kdskbent(&mut t, VC_XLATE_M, 30, 0, K_SAK, false, true), 0);
    assert_eq!(vt_kdgkbent(&t, VC_XLATE_M, 30, 0), K_SAK);
}

#[test]
fn kdskbent_unicode_allows_high_types() {
    let mut t = KbdTable::default();
    let hi = 0x1234u16; // KTYP 18 >= NR_TYPES
    assert_eq!(vt_kdskbent(&mut t, VC_XLATE_M, 30, 0, hi, false, true), -22);
    assert_eq!(vt_kdskbent(&mut t, VC_UNICODE_M, 30, 0, hi, false, true), 0);
    // Unicode read returns the raw value; XLATE clamps to K_HOLE.
    assert_eq!(vt_kdgkbent(&t, VC_UNICODE_M, 30, 0), hi);
    assert_eq!(vt_kdgkbent(&t, VC_XLATE_M, 30, 0), K_HOLE);
}

#[test]
fn shiftstate_recomputed_from_down_keys() {
    let mut t = KbdTable::default();
    // Key 42 -> KT_SHIFT/KG_SHIFTL (val 4); key 43 -> KT_SLOCK/KG_SHIFT.
    assert_eq!(vt_kdskbent(&mut t, VC_XLATE_M, 42, 0, k_(KT_SHIFT, 4), false, true), 0);
    assert_eq!(vt_kdskbent(&mut t, VC_XLATE_M, 43, 0, k_(KT_SLOCK, KG_SHIFT), false, true), 0);
    t.key_down[0] = (1u64 << 42) | (1u64 << 43);
    t.do_compute_shiftstate();
    assert_eq!(t.shift_down[4], 1);
    assert_eq!(t.shift_down[0], 1);
    assert_eq!(t.shift_state, (1 << 4) | (1 << 0));
    // K_XLATE switch recomputes.
    t.key_down[0] = 0;
    assert_eq!(vt_do_kdskbmode(&mut t, 0, K_XLATE), 0);
    assert_eq!(t.shift_state, 0);
}

#[test]
fn led_flags_and_lights() {
    let mut t = KbdTable::default();
    const KDGKBLED: u32 = 0x4b64;
    const KDSKBLED: u32 = 0x4b65;
    const KDGETLED: u32 = 0x4b6c;
    const KDSETLED: u32 = 0x4b6d;
    assert_eq!(vt_do_kdskled(&mut t, 0, KDSKBLED, 0x25, true), 0);
    assert_eq!(vt_do_kdskled(&mut t, 0, KDGKBLED, 0, true), 0x25);
    // Bits outside 0x77 refused.
    assert_eq!(vt_do_kdskled(&mut t, 0, KDSKBLED, 0x80, true), -22);
    // No perm -> -EPERM.
    assert_eq!(vt_do_kdskled(&mut t, 0, KDSKBLED, 0x01, false), -1);
    // KDSETLED with low bits -> ioctl mode; getledstate follows.
    assert_eq!(vt_do_kdskled(&mut t, 0, KDSETLED, 0x05, true), 0);
    assert_eq!(vt_do_kdskled(&mut t, 0, KDGETLED, 0, true), 0x05);
    // KDSETLED with high bit -> flags mode.
    assert_eq!(vt_do_kdskled(&mut t, 0, KDSETLED, 0x100, true), 0);
    assert_eq!(vt_do_kdskled(&mut t, 0, KDGETLED, 0, true), 0x05); // flags mode reads ledflagstate
    assert_eq!(vt_do_kdskled(&mut t, 0, 0x1234, 0, true), -25);
}

#[test]
fn kdgkb_ioctl_string_legs() {
    let mut t = KbdTable::default();
    const KDGKBSENT: u32 = 0x4b48;
    const KDSKBSENT: u32 = 0x4b49;
    let mut e = KbsEntry { kb_func: 5, ..Default::default() };
    // Unset function key reads back empty.
    assert_eq!(vt_do_kdgkb_ioctl(&mut t, KDGKBSENT, &mut e, true), 0);
    assert_eq!(e.kb_string[0], 0);
    // Set a string.
    e.kb_string = [0; 512];
    e.kb_string[..6].copy_from_slice(b"hello\n");
    assert_eq!(vt_do_kdgkb_ioctl(&mut t, KDSKBSENT, &mut e, true), 0);
    let mut r = KbsEntry { kb_func: 5, ..Default::default() };
    assert_eq!(vt_do_kdgkb_ioctl(&mut t, KDGKBSENT, &mut r, true), 0);
    assert_eq!(&r.kb_string[..6], b"hello\n");
    assert_eq!(r.kb_string[6], 0);
    // Shorter replacement fits in place (previous kept
    // kmalloc ownership, no return).
    e.kb_string = [0; 512];
    e.kb_string[..2].copy_from_slice(b"hi");
    assert_eq!(vt_do_kdgkb_ioctl(&mut t, KDSKBSENT, &mut e, true), 0);
    assert_eq!(t.func_len[5], 2);
    assert_eq!(&t.func_table[5][..2], b"hi");
    // No perm.
    assert_eq!(vt_do_kdgkb_ioctl(&mut t, KDSKBSENT, &mut e, false), -1);
    // No NUL in 512 bytes -> -EFAULT.
    e.kb_string = [b'x'; 512];
    assert_eq!(vt_do_kdgkb_ioctl(&mut t, KDSKBSENT, &mut e, true), -14);
    // kb_func is a u8: no aliasing beyond the byte.
    let mut a = KbsEntry { kb_func: 5, ..Default::default() };
    assert_eq!(vt_do_kdgkb_ioctl(&mut t, KDGKBSENT, &mut a, true), 0);
    assert_eq!(&a.kb_string[..2], b"hi");
}

#[test]
fn diacrit_8bit_roundtrip() {
    let mut t = KbdTable::default();
    let mut e = KbDiacrs { kb_cnt: 2, ..Default::default() };
    e.kbdiacr[0] = KbDiacr { diacr: b'^', base: b'a', result: 0xc5 };
    e.kbdiacr[1] = KbDiacr { diacr: b'~', base: b'n', result: 0xf1 };
    assert_eq!(vt_do_kdskbdiacr(&mut t, &e, true), 0);
    // Identity translations: stored as-is.
    assert_eq!(t.accent_table[0], KbDiacruc { diacr: b'^' as u32, base: b'a' as u32, result: 0xc5 });
    assert_eq!(t.accent_table_size, 2);
    // Read back converts identically.
    let mut r = KbDiacrs::default();
    assert_eq!(vt_do_kdgkbdiacr(&t, &mut r), 0);
    assert_eq!(r.kb_cnt, 2);
    assert_eq!(r.kbdiacr[0], e.kbdiacr[0]);
    // No perm / count cap.
    assert_eq!(vt_do_kdskbdiacr(&mut t, &e, false), -1);
    let big = KbDiacrs { kb_cnt: 256, ..Default::default() };
    assert_eq!(vt_do_kdskbdiacr(&mut t, &big, true), -22);
}

#[test]
fn diacrit_uc_roundtrip_and_dispatch() {
    let mut t = KbdTable::default();
    let mut e = KbDiacrsuc { kb_cnt: 1, ..Default::default() };
    e.kbdiacruc[0] = KbDiacruc { diacr: 0x303, base: 0x61, result: 0xe1 };
    assert_eq!(vt_do_kdskbdiacruc(&mut t, &e, true), 0);
    let mut r = KbDiacrsuc::default();
    assert_eq!(vt_do_kdgkbdiacruc(&t, &mut r), 0);
    assert_eq!(r.kb_cnt, 1);
    assert_eq!(r.kbdiacruc[0], e.kbdiacruc[0]);
    // Dispatch: KDSKBDIACRUC 0x4bfb, KDGKBDIACRUC 0x4bfa.
    let mut d = KbDiacrsuc::default();
    assert_eq!(vt_do_diacrit(&mut t, 0x4bfb, DiacritUser::Diacruc(&mut d), true), 0);
    assert_eq!(t.accent_table_size, 0);
    assert_eq!(vt_do_diacrit(&mut t, 0x4bfa, DiacritUser::Diacruc(&mut r), true), 0);
    assert_eq!(r.kb_cnt, 0);
    // Unmapped command: 0.
    assert_eq!(vt_do_diacrit(&mut t, 0x9999, DiacritUser::Diacruc(&mut r), true), 0);
}

#[test]
fn diacrit_translation_map() {
    let mut t = KbdTable::default();
    // Remap 0x61 -> U+00E1 in USER_MAP.
    t.translations[b'a' as usize] = 0x00e1;
    assert_eq!(t.conv_8bit_to_uni(b'a'), 0xe1);
    assert_eq!(t.conv_uni_to_8bit(0xe1), b'a' as i32);
    assert_eq!(t.conv_8bit_to_uni(b'b'), b'b' as u32);
    assert_eq!(t.conv_uni_to_8bit(0x1234), -1);
    let mut e = KbDiacrs { kb_cnt: 1, ..Default::default() };
    e.kbdiacr[0] = KbDiacr { diacr: b'^', base: b'a', result: 0xc5 };
    assert_eq!(vt_do_kdskbdiacr(&mut t, &e, true), 0);
    assert_eq!(t.accent_table[0].base, 0xe1);
}

#[test]
fn trans_new_roundtrip() {
    let mut t = KbdTable::default();
    // Default USER_MAP is the 0xf000|c direct marker.
    assert_eq!(t.translations[0x61], 0xf061);
    let mut buf = [0u16; E_TABSZ];
    con_get_trans_new(&t, &mut buf);
    assert_eq!(buf, t.translations);
    // Install a remapped table.
    let mut new_tab = [0u16; E_TABSZ];
    new_tab[b'a' as usize] = 0x00e1;
    new_tab[b'b' as usize] = 0x00e2;
    assert_eq!(con_set_trans_new(&mut t, &new_tab), 0);
    assert_eq!(t.conv_8bit_to_uni(b'a'), 0xe1);
    assert_eq!(t.conv_8bit_to_uni(b'b'), 0xe2);
    // conv_uni_to_8bit finds the first matching entry.
    assert_eq!(t.conv_uni_to_8bit(0xe1), b'a' as i32);
    con_get_trans_new(&t, &mut buf);
    assert_eq!(buf, new_tab);
}

#[test]
fn reset_keyboard_restores_defaults() {
    let mut t = KbdTable::default();
    let kb = &mut t.kbds[0];
    kb.set_vc_kbd_mode(VC_CKMODE);
    kb.set_vc_kbd_mode(VC_APPLIC);
    kb.set_vc_kbd_mode(VC_CRLF);
    kb.lockstate = 0xff;
    kb.slockstate = 0xaa;
    kb.ledflagstate = 0x07;
    kb.default_ledflagstate = 0x02;
    kb.ledmode = LED_SHOW_IOCTL;
    vt_reset_keyboard(&mut t, 0);
    let kb = &t.kbds[0];
    assert!(kb.vc_kbd_mode(VC_REPEAT));
    assert!(!kb.vc_kbd_mode(VC_CKMODE));
    assert!(!kb.vc_kbd_mode(VC_APPLIC));
    assert!(!kb.vc_kbd_mode(VC_CRLF));
    assert_eq!(kb.lockstate, 0);
    assert_eq!(kb.slockstate, 0);
    assert_eq!(kb.ledmode, LED_SHOW_FLAGS);
    assert_eq!(kb.ledflagstate, 0x02);
    // Mode-bit accessors.
    vt_set_kbd_mode_bit(&mut t, 0, VC_CKMODE);
    assert!(vt_get_kbd_mode_bit(&t, 0, VC_CKMODE));
    assert_eq!(vt_get_shift_state(&t), 0);
    // Unicode reset follows default_utf8.
    vt_reset_unicode(&mut t, 0, true);
    assert_eq!(vt_do_kdgkbmode(&t, 0), K_UNICODE);
    vt_reset_unicode(&mut t, 0, false);
    assert_eq!(vt_do_kdgkbmode(&t, 0), K_XLATE);
}

#[test]
fn kdsetmode_text_graphics_legs() {
    let mut vc = VcData::zeroed();
    vc.vc_mode = KD_TEXT;
    // Same mode: no-op.
    assert!(matches!(vt_kdsetmode(&mut vc, true, KD_TEXT), Ok(KdSetModeAction::None)));
    // TEXT0/TEXT1 normalize to KD_TEXT.
    assert!(matches!(vt_kdsetmode(&mut vc, true, 0x01), Ok(KdSetModeAction::None)));
    // FG graphics switch asks for blanking.
    assert!(matches!(vt_kdsetmode(&mut vc, true, KD_GRAPHICS), Ok(KdSetModeAction::Blank)));
    assert_eq!(vc.vc_mode, KD_GRAPHICS);
    // Non-fg switch: no blank/unblank leg.
    assert!(matches!(vt_kdsetmode(&mut vc, false, KD_TEXT), Ok(KdSetModeAction::None)));
    assert_eq!(vc.vc_mode, KD_TEXT);
    // Invalid mode refused, state unchanged.
    assert_eq!(vt_kdsetmode(&mut vc, true, 0x77), Err(-22));
    assert_eq!(vc.vc_mode, KD_TEXT);
    // FG back to text unblanks.
    vc.vc_mode = KD_GRAPHICS;
    assert!(matches!(vt_kdsetmode(&mut vc, true, KD_TEXT), Ok(KdSetModeAction::Unblank)));
}
