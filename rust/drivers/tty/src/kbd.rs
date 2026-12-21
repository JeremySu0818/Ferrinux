//! Keyboard state + the `vt_ioctl.c` keyboard legs
//! (drivers/tty/vt/keyboard.c, vt_ioctl.c:240-440):
//! `kbd_struct` per console, `key_maps`, `func_table`,
//! `vt_do_kdskbmode`/`vt_do_kdskbmeta`, `vt_kdgkbent`/
//! `vt_kdskbent`, `vt_do_kdgkb_ioctl`, `vt_do_kdskled`,
//! `vt_kdsetmode`.
//!
//! Recorded absences: KDGETKEYCODE/KDSETKEYCODE (input-core
//! keycode translation — returns `-ENODEV`, the C default when
//! no input handle answers), KIOCSOUND/KDMKTONE (PIT speaker),
//! KDADDIO/KDENABIO (ioperm, lands with the iopl-era glue),
//! KDKBDREP (kbd_rate), diacritical tables (vt_do_diacrit),
//! and the default `plain_map` load (`defkeymap` data — map 0
//! starts allocated with all `K_HOLE` entries).

use crate::vt::{VcData, KD_GRAPHICS, KD_TEXT};

/// `KD_TEXT0` (include/uapi/linux/kd.h:45).
pub const KD_TEXT0: u32 = 0x01;
/// `KD_TEXT1` (include/uapi/linux/kd.h:45).
pub const KD_TEXT1: u32 = 0x02;

pub const NR_KEYS: usize = 256;
pub const MAX_NR_KEYMAPS: usize = 256;
pub const MAX_NR_OF_USER_KEYMAPS: usize = 256;
pub const MAX_NR_FUNC: usize = 256;
pub const NR_SHIFT: usize = 9;

// key types (uapi/linux/keyboard.h:29-46)
pub const KT_LATIN: u16 = 0;
pub const KT_FN: u16 = 1;
pub const KT_SPEC: u16 = 2;
pub const KT_PAD: u16 = 3;
pub const KT_DEAD: u16 = 4;
pub const KT_CONS: u16 = 5;
pub const KT_CUR: u16 = 6;
pub const KT_SHIFT: u16 = 7;
pub const KT_META: u16 = 8;
pub const KT_ASCII: u16 = 9;
pub const KT_LOCK: u16 = 10;
pub const KT_LETTER: u16 = 11;
pub const KT_SLOCK: u16 = 12;
pub const KT_DEAD2: u16 = 13;
pub const KT_BRL: u16 = 14;
pub const KT_CSI: u16 = 15;
pub const NR_TYPES: usize = 16;

pub const fn k_(t: u16, v: u16) -> u16 {
    (t << 8) | v
}
pub const fn kt_of(x: u16) -> u16 {
    x >> 8
}
pub const fn kval_of(x: u16) -> u16 {
    x & 0xff
}
/// `U(x)` (kbd_kern.h:122): the stored-form XOR.
pub const fn u_xor(x: u16) -> u16 {
    x ^ 0xf000
}

pub const K_HOLE: u16 = k_(KT_SPEC, 0);
pub const K_SAK: u16 = k_(KT_SPEC, 15);
pub const K_ALLOCATED: u16 = k_(KT_SPEC, 126);
pub const K_NOSUCHMAP: u16 = k_(KT_SPEC, 127);

// kbd modes (uapi/linux/kd.h:81-86)
pub const K_RAW: u32 = 0x00;
pub const K_XLATE: u32 = 0x01;
pub const K_MEDIUMRAW: u32 = 0x02;
pub const K_UNICODE: u32 = 0x03;
pub const K_OFF: u32 = 0x04;
pub const K_METABIT: u32 = 0x03;
pub const K_ESCPREFIX: u32 = 0x04;

// `kbdmode` values (kbd_kern.h:47-51)
pub const VC_XLATE_M: u8 = 0;
pub const VC_MEDIUMRAW_M: u8 = 1;
pub const VC_RAW_M: u8 = 2;
pub const VC_UNICODE_M: u8 = 3;
pub const VC_OFF_M: u8 = 4;

// `modeflags` bit positions (kbd_kern.h:54-58)
pub const VC_APPLIC: u8 = 0;
pub const VC_CKMODE: u8 = 1;
pub const VC_REPEAT: u8 = 2;
pub const VC_CRLF: u8 = 3;
pub const VC_META: u8 = 4;

// LED flag positions (kd.h:109-111, kbd_kern.h:41-44)
pub const VC_SCROLLOCK: u8 = 0;
pub const VC_NUMLOCK: u8 = 1;
pub const VC_CAPSLOCK: u8 = 2;
pub const VC_KANALOCK: u8 = 3;
pub const LED_SHOW_FLAGS: u8 = 0;
pub const LED_SHOW_IOCTL: u8 = 1;

pub const KG_SHIFT: u16 = 0;
pub const KG_CAPSSHIFT: u16 = 8;
pub const NR_PAD: u16 = 20;
pub const NR_DEAD: u16 = 27;
pub const NR_ASCII: u16 = 26;
pub const NR_LOCK: u16 = 9;
pub const NR_BRL: u16 = 11;

/// `max_vals[]` (keyboard.c:114-131). KT_FN: `ARRAY_SIZE(
/// func_table) - 1` = 255; KT_SPEC: `ARRAY_SIZE(fn_handler) - 1`
/// = 21 (22 handlers).
pub const MAX_VALS: [u16; NR_TYPES] = [
    255, // KT_LATIN
    255, // KT_FN
    21,  // KT_SPEC
    NR_PAD - 1, // KT_PAD
    NR_DEAD - 1, // KT_DEAD
    255, // KT_CONS
    3,   // KT_CUR
    NR_SHIFT as u16 - 1, // KT_SHIFT
    255, // KT_META
    NR_ASCII - 1, // KT_ASCII
    NR_LOCK - 1, // KT_LOCK
    255, // KT_LETTER
    NR_LOCK - 1, // KT_SLOCK
    255, // KT_DEAD2
    NR_BRL - 1, // KT_BRL
    99,  // KT_CSI
];

/// `struct kbd_struct` (kbd_kern.h:20-53), bitfields widened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KbdStruct {
    pub lockstate: u8,
    pub slockstate: u8,
    pub ledmode: u8,
    pub ledflagstate: u8,
    pub default_ledflagstate: u8,
    pub kbdmode: u8,
    pub modeflags: u8,
}

impl KbdStruct {
    pub fn vc_kbd_mode(&self, flag: u8) -> bool {
        (self.modeflags >> flag) & 1 != 0
    }
    pub fn set_vc_kbd_mode(&mut self, flag: u8) {
        self.modeflags |= 1 << flag;
    }
    pub fn clr_vc_kbd_mode(&mut self, flag: u8) {
        self.modeflags &= !(1 << flag);
    }
    pub fn vc_kbd_led(&self, flag: u8) -> bool {
        (self.ledflagstate >> flag) & 1 != 0
    }
    pub fn chg_vc_kbd_led(&mut self, flag: u8) {
        self.ledflagstate ^= 1 << flag;
    }
    pub fn set_vc_kbd_led(&mut self, flag: u8) {
        self.ledflagstate |= 1 << flag;
    }
    pub fn clr_vc_kbd_led(&mut self, flag: u8) {
        self.ledflagstate &= !(1 << flag);
    }
}

/// `kbd_table` + `key_maps` + `func_table` + the LED globals.
pub struct KbdTable {
    pub kbds: [KbdStruct; 63],
    pub fg_console: usize,
    pub key_maps: [[u16; NR_KEYS]; MAX_NR_KEYMAPS],
    pub map_allocated: [bool; MAX_NR_KEYMAPS],
    pub keymap_count: u32,
    pub func_table: [[u8; 512]; MAX_NR_FUNC],
    pub func_len: [u16; MAX_NR_FUNC],
    pub func_is_kmalloc: [bool; MAX_NR_FUNC],
    pub key_down: [u64; 4], // KEY_CNT bits (min(NR_KEYS, KEY_CNT))
    pub shift_down: [u32; NR_SHIFT],
    pub shift_state: u32,
    pub ledstate: u32, // C: `static unsigned int ledstate = -1U`
    pub ledioctl: u8,
    pub vt_switch: bool,
    /// LED propagations performed by `kbd_bh` (the
    /// `kbd_propagate_led_state` hardware leg is recorded here).
    pub led_propagations: u32,
    /// `accent_table` (keyboard.c:155) — unicode accent
    /// entries; `accent_table_size` counts the live ones.
    pub accent_table: [KbDiacruc; MAX_DIACR],
    pub accent_table_size: usize,
    /// `translations[USER_MAP]` (consolemap.c:834-850) —
    /// defaults to the `0xf000 | c` identity marker (the
    /// "default values" leg); real font-map loading lands
    /// with the consolemap unit.
    pub translations: [u16; 256],
}

impl Default for KbdTable {
    fn default() -> Self {
        let mut t = KbdTable {
            kbds: [KbdStruct::default(); 63],
            fg_console: 0,
            key_maps: [[0; NR_KEYS]; MAX_NR_KEYMAPS],
            map_allocated: [false; MAX_NR_KEYMAPS],
            keymap_count: 0,
            func_table: [[0; 512]; MAX_NR_FUNC],
            func_len: [0; MAX_NR_FUNC],
            func_is_kmalloc: [false; MAX_NR_FUNC],
            key_down: [0; 4],
            shift_down: [0; NR_SHIFT],
            shift_state: 0,
            ledstate: u32::MAX,
            ledioctl: 0,
            vt_switch: false,
            led_propagations: 0,
            accent_table: [KbDiacruc::default(); MAX_DIACR],
            accent_table_size: 0,
            translations: core::array::from_fn(|c| 0xf000 | c as u16),
        };
        // `key_maps[0] = plain_map` (keyboard.c:1661): allocated,
        // marker entry 0, K_HOLE elsewhere (defkeymap load is a
        // recorded absence; see module docs).
        t.map_allocated[0] = true;
        t.key_maps[0][0] = u_xor(K_ALLOCATED);
        for e in t.key_maps[0].iter_mut().skip(1) {
            *e = u_xor(K_HOLE);
        }
        t.keymap_count = 1;
        t
    }
}

impl KbdTable {
    pub fn kb(&mut self, console: usize) -> &mut KbdStruct {
        &mut self.kbds[console]
    }

    /// `do_compute_shiftstate()` (keyboard.c:409-430): recompute
    /// `shift_down`/`shift_state` from the down keys' map-0
    /// entries.
    pub fn do_compute_shiftstate(&mut self) {
        self.shift_state = 0;
        self.shift_down = [0; NR_SHIFT];
        for k in 0..NR_KEYS {
            if self.key_down[k / 64] & (1u64 << (k % 64)) == 0 {
                continue;
            }
            let sym = u_xor(self.key_maps[0][k]);
            if kt_of(sym) != KT_SHIFT && kt_of(sym) != KT_SLOCK {
                continue;
            }
            let mut val = kval_of(sym);
            if val == KG_CAPSSHIFT {
                val = KG_SHIFT;
            }
            if (val as usize) < NR_SHIFT {
                self.shift_down[val as usize] += 1;
                self.shift_state |= 1 << val;
            }
        }
    }

    /// `getleds()` (keyboard.c:1206-1215) over the fg console.
    pub fn getleds(&self) -> u8 {
        let kb = &self.kbds[self.fg_console];
        if kb.ledmode == LED_SHOW_IOCTL {
            self.ledioctl
        } else {
            kb.ledflagstate
        }
    }

    /// `kbd_bh()` (keyboard.c:1294-1315) — the tasklet runs
    /// synchronously in this model, so `set_leds()` invokes it
    /// directly.
    pub fn kbd_bh(&mut self) {
        let leds = (self.getleds() as u32) | ((self.kbds[self.fg_console].lockstate as u32) << 8);
        if self.vt_switch {
            self.ledstate = !leds;
            self.vt_switch = false;
        }
        if leds != self.ledstate {
            self.led_propagations += 1; // kbd_propagate_led_state
            self.ledstate = leds;
        }
    }

    /// `set_leds()` (keyboard.c:397-400): tasklet schedule —
    /// synchronous here.
    pub fn set_leds(&mut self) {
        self.kbd_bh();
    }

    /// `setledstate()` (keyboard.c:1198-1209).
    pub fn setledstate(&mut self, console: usize, led: u32) {
        if led & !7 == 0 {
            self.ledioctl = led as u8;
            self.kbds[console].ledmode = LED_SHOW_IOCTL;
        } else {
            self.kbds[console].ledmode = LED_SHOW_FLAGS;
        }
        self.set_leds();
    }

    /// `getledstate()` (keyboard.c:1193-1196).
    pub fn getledstate(&self) -> u8 {
        self.ledstate as u8
    }
}

/// `vt_do_kdskbmode()` (keyboard.c:1884-1918). `K_XLATE` /
/// `K_UNICODE` recompute the shift state.
pub fn vt_do_kdskbmode(t: &mut KbdTable, console: usize, arg: u32) -> i32 {
    match arg {
        K_RAW => {
            t.kbds[console].kbdmode = VC_RAW_M;
            0
        }
        K_MEDIUMRAW => {
            t.kbds[console].kbdmode = VC_MEDIUMRAW_M;
            0
        }
        K_XLATE => {
            t.kbds[console].kbdmode = VC_XLATE_M;
            t.do_compute_shiftstate();
            0
        }
        K_UNICODE => {
            t.kbds[console].kbdmode = VC_UNICODE_M;
            t.do_compute_shiftstate();
            0
        }
        K_OFF => {
            t.kbds[console].kbdmode = VC_OFF_M;
            0
        }
        _ => -22, // -EINVAL
    }
}

/// `vt_do_kdgkbmode()` (keyboard.c:2170-2186).
pub fn vt_do_kdgkbmode(t: &KbdTable, console: usize) -> u32 {
    match t.kbds[console].kbdmode {
        VC_RAW_M => K_RAW,
        VC_MEDIUMRAW_M => K_MEDIUMRAW,
        VC_UNICODE_M => K_UNICODE,
        VC_OFF_M => K_OFF,
        _ => K_XLATE,
    }
}

/// `vt_do_kdskbmeta()` (keyboard.c:1920-1934).
pub fn vt_do_kdskbmeta(t: &mut KbdTable, console: usize, arg: u32) -> i32 {
    match arg {
        K_METABIT => {
            t.kbds[console].clr_vc_kbd_mode(VC_META);
            0
        }
        K_ESCPREFIX => {
            t.kbds[console].set_vc_kbd_mode(VC_META);
            0
        }
        _ => -22, // -EINVAL
    }
}

/// `vt_do_kdgkbmeta()` (keyboard.c:2194-2200).
pub fn vt_do_kdgkbmeta(t: &KbdTable, console: usize) -> u32 {
    if t.kbds[console].vc_kbd_mode(VC_META) {
        K_ESCPREFIX
    } else {
        K_METABIT
    }
}

/// `vt_kdgkbent()` (keyboard.c:1960-1977).
pub fn vt_kdgkbent(t: &KbdTable, kbdmode: u8, idx: u8, map: u8) -> u16 {
    if t.map_allocated[map as usize] {
        let val = u_xor(t.key_maps[map as usize][idx as usize]);
        if kbdmode != VC_UNICODE_M && (kt_of(val) as usize) >= NR_TYPES {
            return K_HOLE;
        }
        return val;
    }
    if idx != 0 {
        K_HOLE
    } else {
        K_NOSUCHMAP
    }
}

/// `vt_kdskbent()` (keyboard.c:1979-2043). `cap_sys_resource`
/// gates the user-keymap cap; `cap_sys_admin` gates `K_SAK`
/// writes. `perm` models the tty permission leg (already
/// checked by the caller in C's `vt_do_kdsk_ioctl`).
pub fn vt_kdskbent(
    t: &mut KbdTable,
    kbdmode: u8,
    idx: u8,
    map: u8,
    val: u16,
    cap_sys_resource: bool,
    cap_sys_admin: bool,
) -> i32 {
    if idx == 0 && val == K_NOSUCHMAP {
        // deallocate map
        if map != 0 && t.map_allocated[map as usize] {
            t.map_allocated[map as usize] = false;
            if u_xor(t.key_maps[map as usize][0]) == K_ALLOCATED {
                t.keymap_count -= 1;
            }
        }
        return 0;
    }
    if (kt_of(val) as usize) < NR_TYPES {
        if kval_of(val) > MAX_VALS[kt_of(val) as usize] {
            return -22; // -EINVAL
        }
    } else if kbdmode != VC_UNICODE_M {
        return -22; // -EINVAL
    }
    if idx == 0 {
        // assignment to entry 0 only tests validity of args
        return 0;
    }
    if !t.map_allocated[map as usize] {
        if t.keymap_count >= MAX_NR_OF_USER_KEYMAPS as u32 && !cap_sys_resource {
            return -1; // -EPERM
        }
        t.map_allocated[map as usize] = true;
        t.key_maps[map as usize][0] = u_xor(K_ALLOCATED);
        for e in t.key_maps[map as usize].iter_mut().skip(1) {
            *e = u_xor(K_HOLE);
        }
        t.keymap_count += 1;
    }
    let oldval = u_xor(t.key_maps[map as usize][idx as usize]);
    if val == oldval {
        return 0;
    }
    if (oldval == K_SAK || val == K_SAK) && !cap_sys_admin {
        return -1; // -EPERM
    }
    t.key_maps[map as usize][idx as usize] = u_xor(val);
    if map == 0 && (kt_of(oldval) == KT_SHIFT || kt_of(val) == KT_SHIFT) {
        t.do_compute_shiftstate();
    }
    0
}

/// `vt_do_kdskled()` (keyboard.c:2130-2168) over the value
/// legs. `set_leds()` runs synchronously.
pub fn vt_do_kdskled(t: &mut KbdTable, console: usize, cmd: u32, arg: u32, perm: bool) -> i32 {
    const KDGKBLED: u32 = 0x4b64;
    const KDSKBLED: u32 = 0x4b65;
    const KDGETLED: u32 = 0x4b6c;
    const KDSETLED: u32 = 0x4b6d;
    match cmd {
        KDGKBLED => {
            let kb = &t.kbds[console];
            (kb.ledflagstate | (kb.default_ledflagstate << 4)) as i32
        }
        KDSKBLED => {
            if !perm {
                return -1; // -EPERM
            }
            if arg & !0x77 != 0 {
                return -22; // -EINVAL
            }
            t.kbds[console].ledflagstate = (arg & 7) as u8;
            t.kbds[console].default_ledflagstate = ((arg >> 4) & 7) as u8;
            t.set_leds();
            0
        }
        KDGETLED => t.getledstate() as i32,
        KDSETLED => {
            if !perm {
                return -1; // -EPERM
            }
            t.setledstate(console, arg);
            0
        }
        _ => -25, // -ENOIOCTLCMD
    }
}

/// `struct kbsentry` (uapi/linux/kd.h:120-123).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KbsEntry {
    pub kb_func: u8,
    pub kb_string: [u8; 512],
}

impl Default for KbsEntry {
    fn default() -> Self {
        KbsEntry {
            kb_func: 0,
            kb_string: [0; 512],
        }
    }
}

/// `vt_kdskbsent()` (keyboard.c:2069-2081): install `kbs` as
/// the string for function key `cur`. When the current string
/// is at least as long, copy in place and return `None`
/// (the caller's copy is freed); otherwise replace and
/// return the previous string when it was kmalloc-owned
/// (caller frees it), else `None`.
pub fn vt_kdskbsent(t: &mut KbdTable, kbs: &[u8], cur: u8) -> Option<[u8; 512]> {
    let cur = cur as usize;
    if t.func_len[cur] as usize >= kbs.len() {
        t.func_table[cur][..kbs.len()].copy_from_slice(kbs);
        t.func_len[cur] = kbs.len() as u16;
        t.func_table[cur][kbs.len()] = 0;
        return None;
    }
    let prev = if t.func_is_kmalloc[cur] {
        Some(t.func_table[cur])
    } else {
        None
    };
    t.func_table[cur] = [0; 512];
    t.func_table[cur][..kbs.len()].copy_from_slice(kbs);
    t.func_len[cur] = kbs.len() as u16;
    t.func_is_kmalloc[cur] = true;
    prev
}

/// `vt_do_kdgkb_ioctl()` (keyboard.c:2083-2128) over a
/// `KbsEntry` standing in for the user buffer (copy_from/
/// to_user legs model as direct struct access).
/// `array_index_nospec(kb_func, MAX_NR_FUNC)` is a mask
/// on a `u8`, i.e. the identity.
pub fn vt_do_kdgkb_ioctl(t: &mut KbdTable, cmd: u32, entry: &mut KbsEntry, perm: bool) -> i32 {
    const KDGKBSENT: u32 = 0x4b48;
    const KDSKBSENT: u32 = 0x4b49;
    let kb_func = entry.kb_func;
    match cmd {
        KDGKBSENT => {
            let len = t.func_len[kb_func as usize] as usize;
            if len >= 512 {
                return -28; // -ENOSPC (strscpy -E2BIG)
            }
            entry.kb_string = [0; 512];
            entry.kb_string[..len].copy_from_slice(&t.func_table[kb_func as usize][..len]);
            0
        }
        KDSKBSENT => {
            if !perm {
                return -1; // -EPERM
            }
            // strndup_user(kb_string, 512): requires a NUL
            // within the 512-byte window.
            let Some(nul) = entry.kb_string.iter().position(|&b| b == 0) else {
                return -14; // -EFAULT
            };
            let kbs: [u8; 512] = {
                let mut b = [0u8; 512];
                b[..nul].copy_from_slice(&entry.kb_string[..nul]);
                b
            };
            vt_kdskbsent(t, &kbs[..nul], kb_func);
            0
        }
        _ => 0,
    }
}

pub const MAX_DIACR: usize = 256;

/// `struct kbdiacr` (uapi/linux/kd.h:121-123).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KbDiacr {
    pub diacr: u8,
    pub base: u8,
    pub result: u8,
}

/// `struct kbdiacruc` (uapi/linux/kd.h:131-133).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KbDiacruc {
    pub diacr: u32,
    pub base: u32,
    pub result: u32,
}

/// `struct kbdiacrs` (uapi/linux/kd.h:124-127).
#[derive(Clone, Copy, Debug)]
pub struct KbDiacrs {
    pub kb_cnt: u32,
    pub kbdiacr: [KbDiacr; MAX_DIACR],
}

/// `struct kbdiacrsuc` (uapi/linux/kd.h:134-137).
#[derive(Clone, Copy, Debug)]
pub struct KbDiacrsuc {
    pub kb_cnt: u32,
    pub kbdiacruc: [KbDiacruc; MAX_DIACR],
}

impl Default for KbDiacrs {
    fn default() -> Self {
        KbDiacrs {
            kb_cnt: 0,
            kbdiacr: [KbDiacr::default(); MAX_DIACR],
        }
    }
}

impl Default for KbDiacrsuc {
    fn default() -> Self {
        KbDiacrsuc {
            kb_cnt: 0,
            kbdiacruc: [KbDiacruc::default(); MAX_DIACR],
        }
    }
}

impl KbdTable {
    /// `conv_8bit_to_uni()` (consolemap.c:834-838).
    pub fn conv_8bit_to_uni(&self, c: u8) -> u32 {
        let uni = self.translations[c as usize] as u32;
        if uni == (0xf000 | c as u32) {
            c as u32
        } else {
            uni
        }
    }

    /// `conv_uni_to_8bit()` (consolemap.c:840-850).
    pub fn conv_uni_to_8bit(&self, uni: u32) -> i32 {
        for (c, &t) in self.translations.iter().enumerate() {
            if t as u32 == uni || (t == (c as u16 | 0xf000) && uni == c as u32) {
                return c as i32;
            }
        }
        -1
    }
}

/// `vt_do_kdgkbdiacr()` (keyboard.c:1735-1761): read back
/// the accent table converted to 8-bit.
pub fn vt_do_kdgkbdiacr(t: &KbdTable, entry: &mut KbDiacrs) -> i32 {
    let asize = t.accent_table_size;
    entry.kb_cnt = asize as u32;
    for i in 0..asize {
        let a = &t.accent_table[i];
        entry.kbdiacr[i] = KbDiacr {
            diacr: t.conv_uni_to_8bit(a.diacr) as u8,
            base: t.conv_uni_to_8bit(a.base) as u8,
            result: t.conv_uni_to_8bit(a.result) as u8,
        };
    }
    0
}

/// `vt_do_kdgkbdiacruc()` (keyboard.c:1763-1787).
pub fn vt_do_kdgkbdiacruc(t: &KbdTable, entry: &mut KbDiacrsuc) -> i32 {
    entry.kb_cnt = t.accent_table_size as u32;
    entry.kbdiacruc[..t.accent_table_size].copy_from_slice(&t.accent_table[..t.accent_table_size]);
    0
}

/// `vt_do_kdskbdiacr()` (keyboard.c:1789-1824): store the
/// 8-bit entries converted to unicode.
pub fn vt_do_kdskbdiacr(t: &mut KbdTable, entry: &KbDiacrs, perm: bool) -> i32 {
    if !perm {
        return -1; // -EPERM
    }
    if entry.kb_cnt as usize >= MAX_DIACR {
        return -22; // -EINVAL
    }
    t.accent_table_size = entry.kb_cnt as usize;
    for i in 0..entry.kb_cnt as usize {
        let d = &entry.kbdiacr[i];
        t.accent_table[i] = KbDiacruc {
            diacr: t.conv_8bit_to_uni(d.diacr),
            base: t.conv_8bit_to_uni(d.base),
            result: t.conv_8bit_to_uni(d.result),
        };
    }
    0
}

/// `vt_do_kdskbdiacruc()` (keyboard.c:1826-1859).
pub fn vt_do_kdskbdiacruc(t: &mut KbdTable, entry: &KbDiacrsuc, perm: bool) -> i32 {
    if !perm {
        return -1; // -EPERM
    }
    if entry.kb_cnt as usize >= MAX_DIACR {
        return -22; // -EINVAL
    }
    if entry.kb_cnt > 0 {
        t.accent_table[..entry.kb_cnt as usize]
            .copy_from_slice(&entry.kbdiacruc[..entry.kb_cnt as usize]);
    }
    t.accent_table_size = entry.kb_cnt as usize;
    0
}

/// `vt_do_diacrit()` (keyboard.c:1871-1882) dispatch over
/// the two user-buffer shapes.
pub enum DiacritUser<'a> {
    Diacr(&'a mut KbDiacrs),
    Diacruc(&'a mut KbDiacrsuc),
}

pub fn vt_do_diacrit(t: &mut KbdTable, cmd: u32, user: DiacritUser, perm: bool) -> i32 {
    match (cmd, user) {
        (0x4b4a, DiacritUser::Diacr(e)) => vt_do_kdgkbdiacr(t, e),
        (0x4bfa, DiacritUser::Diacruc(e)) => vt_do_kdgkbdiacruc(t, e),
        (0x4b4b, DiacritUser::Diacr(e)) => vt_do_kdskbdiacr(t, e, perm),
        (0x4bfb, DiacritUser::Diacruc(e)) => vt_do_kdskbdiacruc(t, e, perm),
        _ => 0,
    }
}

/// `E_TABSZ` (consolemap.c:41) — the translation table width.
pub const E_TABSZ: usize = 256;

/// `con_set_trans_new()` (consolemap.c:390-401): replace the
/// `USER_MAP` translations wholesale. `update_user_maps()`
/// (consolemap.c:327-345) rebuilds console inverse pagedicts
/// — the font era; recorded here as the update count (0
/// consoles carry pagedicts in this model).
pub fn con_set_trans_new(t: &mut KbdTable, inbuf: &[u16; E_TABSZ]) -> i32 {
    t.translations = *inbuf;
    0
}

/// `con_get_trans_new()` (consolemap.c:403-413).
pub fn con_get_trans_new(t: &KbdTable, outbuf: &mut [u16; E_TABSZ]) {
    *outbuf = t.translations;
}

/// `vt_reset_unicode()` (keyboard.c:2207-2211): restore
/// the console's kbdmode from `default_utf8`.
pub fn vt_reset_unicode(t: &mut KbdTable, console: usize, default_utf8: bool) {
    t.kbds[console].kbdmode = if default_utf8 {
        VC_UNICODE_M
    } else {
        VC_XLATE_M
    };
}

/// `vt_reset_keyboard()` (keyboard.c:2232-2251): reset
/// the mode bits, lock states, and LED state of one
/// console (no `set_leds` — the C comment's tasklet
/// loop guard).
pub fn vt_reset_keyboard(t: &mut KbdTable, console: usize) {
    let kb = &mut t.kbds[console];
    kb.set_vc_kbd_mode(VC_REPEAT);
    kb.clr_vc_kbd_mode(VC_CKMODE);
    kb.clr_vc_kbd_mode(VC_APPLIC);
    kb.clr_vc_kbd_mode(VC_CRLF);
    kb.lockstate = 0;
    kb.slockstate = 0;
    kb.ledmode = LED_SHOW_FLAGS;
    kb.ledflagstate = kb.default_ledflagstate;
}

/// `vt_get_kbd_mode_bit()` (keyboard.c:2263-2270).
pub fn vt_get_kbd_mode_bit(t: &KbdTable, console: usize, bit: u8) -> bool {
    t.kbds[console].vc_kbd_mode(bit)
}

/// `vt_set_kbd_mode_bit()` (keyboard.c:2279-2287).
pub fn vt_set_kbd_mode_bit(t: &mut KbdTable, console: usize, bit: u8) {
    t.kbds[console].set_vc_kbd_mode(bit);
}

/// `vt_get_shift_state()` (keyboard.c:2219-2223).
pub fn vt_get_shift_state(t: &KbdTable) -> u32 {
    t.shift_state
}

/// `vt_kdsetmode()` (vt_ioctl.c:255-289). Returns the blank /
/// unblank side effect the caller must perform when the fg
/// console actually changes mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KdSetModeAction {
    None,
    Unblank,
    Blank,
}

pub fn vt_kdsetmode(vc: &mut VcData, is_fg: bool, mode: u32) -> Result<KdSetModeAction, i32> {
    let mode = match mode {
        KD_GRAPHICS => KD_GRAPHICS,
        KD_TEXT0 | KD_TEXT1 => KD_TEXT,
        KD_TEXT => KD_TEXT,
        _ => return Err(-22), // -EINVAL
    };
    if vc.vc_mode == mode {
        return Ok(KdSetModeAction::None);
    }
    vc.vc_mode = mode;
    if !is_fg {
        return Ok(KdSetModeAction::None);
    }
    if mode == KD_TEXT {
        Ok(KdSetModeAction::Unblank)
    } else {
        Ok(KdSetModeAction::Blank)
    }
}
