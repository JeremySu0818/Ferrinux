use sound_core::*;

#[test]
fn empty_scan_reports_no_soundcards() {
    let mut cards = SoundCards::new();
    let mut out = [None; 32];
    assert_eq!(cards.alsa_sound_last_init(&mut out), 0);
    assert!(out.iter().all(|o| o.is_none()));
}

#[test]
fn scan_reports_cards_in_index_order() {
    let mut cards = SoundCards::new();
    assert_eq!(cards.snd_card_add(2, b"HDA Intel PCH"), Ok(()));
    assert_eq!(cards.snd_card_add(0, b"Dummy"), Ok(()));
    let mut out = [None; 32];
    assert_eq!(cards.alsa_sound_last_init(&mut out), 2);
    assert_eq!(out[0].unwrap().0, 0);
    assert_eq!(&out[0].unwrap().1[..out[0].unwrap().2], b"Dummy");
    assert_eq!(out[1].unwrap().0, 2);
    // ref/unref balanced: refcount back to the add-time 1.
    assert_eq!(cards.cards[0].unwrap().refcount, 1);
    assert_eq!(cards.cards[2].unwrap().refcount, 1);
}

#[test]
fn occupied_and_out_of_range_rejected() {
    let mut cards = SoundCards::new();
    assert_eq!(cards.snd_card_add(0, b"A"), Ok(()));
    assert_eq!(cards.snd_card_add(0, b"B"), Err(EBUSY));
    assert_eq!(cards.snd_card_add(32, b"C"), Err(EINVAL));
    assert_eq!(cards.snd_card_ref(32), None);
}
