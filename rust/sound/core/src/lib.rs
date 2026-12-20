//! ALSA card registry — `sound/core/init.c` `snd_cards[]`
//! (pinned v7.3.9) and `sound/last.c` `alsa_sound_last_init`.
//!
//! Cards occupy `snd_cards[card->number]` at device_add
//! time (there is no `snd_register_card` in this
//! revision). `snd_card_ref` (init.c:405) takes the slot
//! under `snd_card_mutex` and bumps the device refcount;
//! `snd_card_unref` drops it. `alsa_sound_last_init`
//! (last.c:15) scans `idx` 0..SNDRV_CARDS printing
//! `  #<idx>: <longname>` for each present card, or
//! `  No soundcards found.` when none.
//!
//! `SNDRV_CARDS` is `CONFIG_SND_MAX_CARDS`, default 32
//! (sound/core/Kconfig:147) — the reference config does
//! not override it, so the scan covers 32 slots.
//!
//! Honest absences: card device_add / driver binding,
//! `card_id_ok` uniqueness, and the full `struct
//! snd_card` (only `number`/`longname`/refcount are
//! modeled).

#![no_std]

pub const EINVAL: i32 = 22;
pub const EBUSY: i32 = 16;
pub const SNDRV_CARDS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SndCard {
    pub number: usize,
    pub longname: [u8; 64],
    pub longname_len: usize,
    pub refcount: u32,
}

#[derive(Clone, Debug)]
pub struct SoundCards {
    pub cards: [Option<SndCard>; SNDRV_CARDS],
}

impl Default for SoundCards {
    fn default() -> Self {
        Self::new()
    }
}

impl SoundCards {
    pub const fn new() -> Self {
        SoundCards {
            cards: [const { None }; SNDRV_CARDS],
        }
    }

    /// Device_add occupancy: place the card in
    /// `snd_cards[number]`. Occupied or out-of-range →
    /// error (the C path reassigns `number` via
    /// `snd_ecards_limit` bookkeeping, not modeled).
    pub fn snd_card_add(&mut self, number: usize, longname: &[u8]) -> Result<(), i32> {
        if number >= SNDRV_CARDS || longname.is_empty() || longname.len() >= 64 {
            return Err(EINVAL);
        }
        if self.cards[number].is_some() {
            return Err(EBUSY);
        }
        let mut card = SndCard {
            number,
            longname: [0; 64],
            longname_len: 0,
            refcount: 1,
        };
        card.longname[..longname.len()].copy_from_slice(longname);
        card.longname_len = longname.len();
        self.cards[number] = Some(card);
        Ok(())
    }

    /// `snd_card_ref` (init.c:405): slot lookup + ref bump.
    pub fn snd_card_ref(&mut self, idx: usize) -> Option<SndCard> {
        if idx >= SNDRV_CARDS {
            return None;
        }
        let card = self.cards[idx].as_mut()?;
        card.refcount += 1;
        Some(*card)
    }

    /// `snd_card_unref` (init.c:417): drop the ref.
    pub fn snd_card_unref(&mut self, idx: usize) {
        if let Some(slot) = self.cards.get_mut(idx).and_then(|s| s.as_mut()) {
            slot.refcount = slot.refcount.saturating_sub(1);
        }
    }

    /// `alsa_sound_last_init` (last.c:15): scan all slots
    /// in order, ref/unref each present card, and return
    /// the (idx, longname) pairs found. The caller prints
    /// `ALSA device list:`, then one line per pair, or
    /// `  No soundcards found.` when the list is empty.
    pub fn alsa_sound_last_init(&mut self, out: &mut [Option<(usize, [u8; 64], usize)>]) -> usize {
        let mut ok = 0usize;
        for idx in 0..SNDRV_CARDS {
            if let Some(card) = self.snd_card_ref(idx) {
                self.snd_card_unref(idx);
                if ok < out.len() {
                    out[ok] = Some((idx, card.longname, card.longname_len));
                }
                ok += 1;
            }
        }
        ok
    }
}
