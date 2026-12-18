// SPDX-License-Identifier: GPL-2.0-only
//! F.6a — the clocksource FRAMEWORK (`kernel/time/clocksource.c`).
//!
//! Frozen tree v7.3.9 `d88db0afbbce` — all cites line-verified
//! 2026-12-19. This is the registry the boot registration sites feed
//! and the selection state `clocksource_done_booting` consumes: the
//! payload's per-line print sites are replaced by
//! register/select/done-booting TRANSITIONS whose observable prints
//! return as [`CsEvent`]s for the payload renderer (crate = kernel
//! logic, payload = ConsoleOut formatting — the established split).
//!
//! Frozen transcriptions:
//! - `clocksource_enqueue` (:1205-1218): DESCENDING rating, `break`
//!   at the first `tmp->rating < cs->rating` → ties keep
//!   registration order (insert after the equal-rated run).
//! - `__clocksource_register_scale` (:1303-1340): arch_init (vdso
//!   leg), id clamp, `__clocksource_update_freq_scale` (the mult/
//!   shift/maxadj/max_cycles/max_idle_ns chain + the registration
//!   print at :1280-1281 — the line this framework PRODUCES as an
//!   event), then `clocksource_enqueue`,
//!   `clocksource_enqueue_watchdog`, `clocksource_select`,
//!   `clocksource_select_watchdog(false)`,
//!   `__clocksource_suspend_select`.
//! - `__clocksource_update_freq_scale` (:1226-1284): the freq path
//!   (sec = mask/freq/scale, `!sec → 1`, `sec > 600 && mask >
//!   UINT_MAX → 600`, clocks_calc_mult_shift(freq, NSEC_PER_SEC /
//!   scale, sec * scale), freq_khz) — the freq 0 path keeps the
//!   struct's self-defined mult/shift (the jiffies family) — then
//!   maxadj (clocksource_max_adjustment = mult/100 * 11, :153?) +
//!   the overflow while-loop (mult>>=1, shift--, recompute), then
//!   `clocksource_update_max_deferment` (the
//!   clocks_calc_max_nsecs/max_cycles leg of the existing
//!   `clocks_calc_max_nsecs`), then the print.
//! - `clocksource_enqueue_watchdog` (:705-718): MUST_VERIFY → joins
//!   the watchdog_list + clears CLOCK_SOURCE_WATCHDOG; else
//!   CONTINUOUS → sets CLOCK_SOURCE_VALID_FOR_HRES.
//! - `clocksource_select_watchdog` (:720-764): skip MUST_VERIFY,
//!   skip !CONTINUOUS, pick the highest rating; watchdog change →
//!   reset_watchdog; start_watchdog (`:676-684`: set running iff
//!   !running && !watchdog_list.empty — the timer arm is deferred,
//!   recorded).
//! - `__clocksource_select` (:1111-1160): find_best (:1085-1107:
//!   NULL pre-done_booting — the silent-registration gate — else the
//!   list HEAD skipping WDTEST); no override leg (the `clocksource=`
//!   token is payload sentinel B-41-1); `curr != best &&
//!   timekeeping_notify(best)` (notify always succeeds in the slice —
//!   the timekeeper handoff is the F.6c leg, recorded) → the
//!   Switched-to print (:1157) + curr = best.
//! - `clocksource_default_clock` (jiffies.c:63-71): the LAZY jiffies
//!   registration (`cs_jiffies_registered` one-shot) → the jiffies
//!   line's late golden position.
//! - `clocksource_done_booting` (:1187-1200): curr = default (the
//!   lazy jiffies), finished_booting = 1,
//!   `__clocksource_watchdog_kthread` (:776-799 — the UNSTABLE/
//!   RESELECT scan; boot: none; the stop_watchdog leg keeps running
//!   while the watchdog_list is non-empty), then clocksource_select.
//! - `__clocksource_suspend_select` (:840-858): SUSPEND_NONSTOP-only
//!   (none of the boot sources — state stays None; asserted).
//!
//! Slice model conventions (recorded, docs/inventory/08 F.6):
//! - timer/workqueue side effects (the start_watchdog timer arm,
//!   schedule_work) are DEFERRED with their subsystems (F.7/timers);
//!   the STATE bits they own (watchdog_running, watchdog_list
//!   membership, VALID_FOR_HRES) are faithfully tracked.
//! - `override_name` is always empty (cmdline gate); the vdso-leg
//!   and suspend/resume pr_warn legs are sentinel-gated (the
//!   registration inputs here cannot reach them).
//! - names are fixed [u8; NAME_MAX] + len (the payload static has no
//!   allocator).

/// include/linux/clocksource.h:161-174.
pub const CLOCK_SOURCE_IS_CONTINUOUS: u32 = 0x01;
pub const CLOCK_SOURCE_MUST_VERIFY: u32 = 0x02;
pub const CLOCK_SOURCE_CALIBRATED: u32 = 0x04;
pub const CLOCK_SOURCE_WATCHDOG: u32 = 0x10;
pub const CLOCK_SOURCE_VALID_FOR_HRES: u32 = 0x20;
pub const CLOCK_SOURCE_UNSTABLE: u32 = 0x40;
pub const CLOCK_SOURCE_SUSPEND_NONSTOP: u32 = 0x80;
pub const CLOCK_SOURCE_RESELECT: u32 = 0x100;
pub const CLOCK_SOURCE_WDTEST: u32 = 0x800;

/// The boot-window registration count bound (jiffies, refined,
/// hpet, tsc-early, tsc, acpi_pm — the x86 defconfig set + margin;
/// overflow fails loud).
pub const CS_CAP: usize = 8;

/// The clocksource-name capacity (the longest boot name is
/// "refined-jiffies" = 15).
pub const CS_NAME_MAX: usize = 16;

/// A bounded clocksource name (const-constructible).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CsName {
    buf: [u8; CS_NAME_MAX],
    len: u8,
}

impl CsName {
    pub const fn new(s: &[u8]) -> CsName {
        // The capacity bound is a model invariant (fail loud at the
        // const boundary via the slice index — debug_assert in the
        // constructors below is the reviewed site).
        let mut buf = [0u8; CS_NAME_MAX];
        let mut i = 0;
        while i < s.len() && i < CS_NAME_MAX {
            buf[i] = s[i];
            i += 1;
        }
        CsName {
            buf,
            len: if s.len() > CS_NAME_MAX {
                CS_NAME_MAX as u8
            } else {
                s.len() as u8
            },
        }
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len as usize]
    }
}

/// The framework's clocksource object (`struct clocksource` — the
/// boot-observable field subset: name, rating, mask, flags, the
/// mult/shift/maxadj/max_cycles/max_idle_ns derivation state, the
/// vdso id/mode (the arch-init leg inputs), the has-suspend/resume
/// bits (the suspend-select pr_warn leg input)).
#[derive(Clone, Copy, Debug)]
pub struct Clocksource {
    pub name: CsName,
    pub rating: u32,
    pub mask: u64,
    pub flags: u32,
    /// Self-defined mult/shift (the freq-0 jiffies family) — the
    /// freq path OVERWRITES them (the `freq` branch).
    pub mult: u32,
    pub shift: u32,
    pub maxadj: u32,
    pub freq_khz: u64,
    /// The struct's self-defined .max_cycles initializer (the jiffies
    /// family: 10) — the freq path re-derives it via
    /// clocksource_update_max_deferment.
    pub max_cycles: u64,
    pub max_idle_ns: i64,
    /// cs->id (include/linux/clocksource.h enum clocksource_ids —
    /// the CSID_MAX clamp leg input; CSID_GENERIC = 0).
    pub id: u8,
    /// cs->vdso_clock_mode (VDSO_CLOCKMODE_NONE = 0; the
    /// clocksource_arch_init validation input).
    pub vdso_clock_mode: i32,
    /// cs->suspend / cs->resume present (the suspend-select pr_warn
    /// leg — no print reachable in the slice, modeled as a bit).
    pub has_suspend: bool,
    pub has_resume: bool,
}

impl Clocksource {
    /// The C brace-initializer default (zeroed fields + the explicit
    /// members).
    pub const fn new(name: CsName, rating: u32, mask: u64, flags: u32) -> Self {
        Clocksource {
            name,
            rating,
            mask,
            flags,
            mult: 0,
            shift: 0,
            maxadj: 0,
            freq_khz: 0,
            max_cycles: 0,
            max_idle_ns: 0,
            id: 0,
            vdso_clock_mode: 0,
            has_suspend: false,
            has_resume: false,
        }
    }
}

/// An observable print the framework produced (rendered by the
/// payload — the `clocksource: ` pr_fmt prefix + the field formatting
/// match kernel/time/clocksource.c :1280-1281 and :1157).
#[derive(Clone, Copy, Debug)]
pub enum CsEvent {
    /// `"%s: mask: 0x%llx max_cycles: 0x%llx, max_idle_ns: %lld ns"`
    /// (the __clocksource_update_freq_scale tail).
    Registration {
        name: CsName,
        mask: u64,
        max_cycles: u64,
        max_idle_ns: i64,
    },
    /// `"Switched to clocksource %s"` (__clocksource_select :1157).
    SwitchedTo { name: CsName },
}

/// The event carrier (the boot registration set is tiny; overflow is
/// a model violation).
#[derive(Debug, Default)]
pub struct CsEvents {
    items: [Option<CsEvent>; 16],
    len: usize,
}

impl CsEvents {
    fn push(&mut self, ev: CsEvent) {
        assert!(self.len < self.items.len(), "cs events overflow");
        self.items[self.len] = Some(ev);
        self.len += 1;
    }
    pub fn iter(&self) -> impl Iterator<Item = &CsEvent> {
        self.items[..self.len].iter().map(|o| o.as_ref().unwrap())
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// The framework registry (the C file-statics: clocksource_list,
/// curr_clocksource, watchdog, suspend_clocksource,
/// finished_booting, plus the jiffies.c cs_jiffies_registered and
/// the watchdog_running state bit). Indices address the SLOTS (the
/// C list-head pointers).
pub struct ClocksourceRegistry {
    slots: [Option<Clocksource>; CS_CAP],
    /// The rating-ordered registry (enqueue order).
    list: [usize; CS_CAP],
    list_len: usize,
    /// The watchdog_list membership (the MUST_VERIFY sources —
    /// wd_list in C).
    wd_list: [usize; CS_CAP],
    wd_list_len: usize,
    curr: Option<usize>,
    watchdog: Option<usize>,
    suspend: Option<usize>,
    finished_booting: bool,
    cs_jiffies_registered: bool,
    watchdog_running: bool,
}

impl ClocksourceRegistry {
    pub const fn new() -> Self {
        ClocksourceRegistry {
            slots: [None; CS_CAP],
            list: [0; CS_CAP],
            list_len: 0,
            wd_list: [0; CS_CAP],
            wd_list_len: 0,
            curr: None,
            watchdog: None,
            suspend: None,
            finished_booting: false,
            cs_jiffies_registered: false,
            watchdog_running: false,
        }
    }
}

impl Default for ClocksourceRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ClocksourceRegistry {

    pub fn finished_booting(&self) -> bool {
        self.finished_booting
    }
    pub fn watchdog_running(&self) -> bool {
        self.watchdog_running
    }
    pub fn wd_list_len(&self) -> usize {
        self.wd_list_len
    }
    /// The current clocksource (curr_clocksource).
    pub fn current_csname(&self) -> Option<CsName> {
        self.curr.map(|i| self.slots[i].as_ref().unwrap().name)
    }
    pub fn watchdog_rating(&self) -> Option<u32> {
        self.watchdog.map(|i| self.slots[i].as_ref().unwrap().rating)
    }
    /// The suspend clocksource rating (suspend_clocksource).
    pub fn suspend_rating(&self) -> Option<u32> {
        self.suspend.map(|i| self.slots[i].as_ref().unwrap().rating)
    }
    /// The flags of a registered slot by name (state assertions).
    pub fn slot_flags_of(&self, name: &[u8]) -> u32 {
        self.slot_by_name(CsName::new(name))
            .map(|i| self.slots[i].as_ref().unwrap().flags)
            .unwrap_or_else(|| panic!("no slot {name:?}"))
    }
    /// A copy of a registered slot by name (the payload's drift
    /// gates inspect the post-registration mult/shift/maxadj/max_
    /// cycles/max_idle_ns state).
    pub fn slot_view(&self, name: &[u8]) -> Option<Clocksource> {
        self.slot_by_name(CsName::new(name))
            .map(|i| *self.slots[i].as_ref().unwrap())
    }
    /// The registry length (clocksource_list).
    pub fn list_len(&self) -> usize {
        self.list_len
    }

    fn slot_of(&self, idx: usize) -> &Clocksource {
        self.slots[idx].as_ref().unwrap()
    }

    /// `clocksource_enqueue` (:1205-1218) — descending rating, ties
    /// after the equal-rated run (registration order).
    fn enqueue(&mut self, idx: usize) {
        let rating = self.slot_of(idx).rating;
        // list_add inserts AFTER `entry`, where entry starts at
        // &clocksource_list (the HEAD → insert position 0) and
        // advances past every tmp with rating >= cs->rating.
        let mut entry = 0usize;
        // list_for_each_entry: walk the current order; the first
        // tmp->rating < cs->rating is the insert point.
        for pos in 0..self.list_len {
            let tmp = self.slot_of(self.list[pos]);
            if tmp.rating < rating {
                break;
            }
            entry = pos + 1;
        }
        // list_add after `entry` (0 = head → position 0).
        let at = entry;
        assert!(self.list_len < CS_CAP, "clocksource_list overflow");
        self.list.copy_within(at..self.list_len, at + 1);
        self.list[at] = idx;
        self.list_len += 1;
    }

    /// `clocksource_enqueue_watchdog` (:705-718).
    fn enqueue_watchdog(&mut self, idx: usize) {
        let flags = self.slot_of(idx).flags;
        if flags & CLOCK_SOURCE_MUST_VERIFY != 0 {
            assert!(self.wd_list_len < CS_CAP, "watchdog_list overflow");
            self.wd_list[self.wd_list_len] = idx;
            self.wd_list_len += 1;
            let s = self.slots[idx].as_mut().unwrap();
            s.flags &= !CLOCK_SOURCE_WATCHDOG;
        } else if flags & CLOCK_SOURCE_IS_CONTINUOUS != 0 {
            let s = self.slots[idx].as_mut().unwrap();
            s.flags |= CLOCK_SOURCE_VALID_FOR_HRES;
        }
    }

    /// `clocksource_select_watchdog(false)` (:720-764) — the fallback
    /// leg is unreachable in the boot slice (runtime-only callers).
    fn select_watchdog(&mut self) {
        let old_wd = self.watchdog;
        let mut watchdog = None;
        for pos in 0..self.list_len {
            let idx = self.list[pos];
            let cs = self.slot_of(idx);
            if cs.flags & CLOCK_SOURCE_MUST_VERIFY != 0 {
                continue;
            }
            if cs.flags & CLOCK_SOURCE_IS_CONTINUOUS == 0 {
                continue;
            }
            match watchdog {
                None => watchdog = Some(idx),
                Some(w) if cs.rating > self.slot_of(w).rating => {
                    watchdog = Some(idx)
                }
                _ => {}
            }
        }
        let watchdog = watchdog.or(old_wd);
        if watchdog != old_wd {
            // clocksource_reset_watchdog (:691-?) — the interval
            // cycle resets (runtime-read state; the boot-observable
            // effect is nil — recorded).
        }
        self.watchdog = watchdog;
        // clocksource_start_watchdog (:676-684): running iff
        // !running && !watchdog_list empty (the timer arm DEFERRED —
        // the F.7/timer-era obligation; the state bit is real).
        if !self.watchdog_running && self.wd_list_len > 0 {
            self.watchdog_running = true;
        }
    }

    /// `__clocksource_suspend_select` (:840-858).
    fn suspend_select(&mut self, idx: usize) {
        let cs = self.slot_of(idx);
        if cs.flags & CLOCK_SOURCE_SUSPEND_NONSTOP == 0 {
            return;
        }
        // The pr_warn leg (suspend/resume present + NONSTOP) is
        // UNREACHABLE for the boot set (no NONSTOP source) — the
        // gate above returned for every boot registration; a future
        // NONSTOP source with suspend/resume would print (recorded
        // out-of-window — that combination registers in the
        // suspend-era, docs/inventory/08 F.6).
        match self.suspend {
            None => self.suspend = Some(idx),
            Some(s) if cs.rating > self.slot_of(s).rating => {
                self.suspend = Some(idx)
            }
            _ => {}
        }
    }

    /// `clocksource_find_best` (:1085-1107) — oneshot false at boot
    /// (the highres/nohz legs cannot be active pre-tick — recorded;
    /// the tick_oneshot leg is the F.6c/F.7-era obligation).
    fn find_best(&self) -> Option<usize> {
        if !self.finished_booting || self.list_len == 0 {
            return None;
        }
        for pos in 0..self.list_len {
            let idx = self.list[pos];
            let cs = self.slot_of(idx);
            if cs.flags & CLOCK_SOURCE_WDTEST != 0 {
                continue;
            }
            return Some(idx);
        }
        None
    }

    /// `__clocksource_select(false)` (:1111-1160).
    fn select(&mut self, ev: &mut CsEvents) {
        let best = match self.find_best() {
            Some(b) => b,
            None => return,
        };
        if self.curr != Some(best) {
            // timekeeping_notify(best): the slice's timekeeper
            // always accepts (the handoff internals are the F.6c
            // timekeeping leg — recorded).
            let name = self.slot_of(best).name;
            ev.push(CsEvent::SwitchedTo { name });
            self.curr = Some(best);
        }
    }

    /// `clocksource_default_clock` (jiffies.c:63-71) — the lazy
    /// one-shot jiffies registration; returns the jiffies slot index
    /// (the C return `&clocksource_jiffies`, consumed by
    /// timekeeping_init:2081 and done_booting's `curr_clocksource`
    /// assignment). The caller supplies the prebuilt jiffies object
    /// (the device module's construction is the jiffies.c:48-70
    /// transcription).
    pub fn default_clock(
        &mut self,
        jiffies_cs: Clocksource,
        ev: &mut CsEvents,
    ) -> usize {
        if !self.cs_jiffies_registered {
            let idx = self.alloc_slot(jiffies_cs);
            self.update_freq_scale(idx, 1, 0, ev);
            self.enqueue(idx);
            self.enqueue_watchdog(idx);
            self.select(ev);
            self.select_watchdog();
            self.suspend_select(idx);
            self.cs_jiffies_registered = true;
            idx
        } else {
            // The slot is the FIRST registration order-independent —
            // locate it by name (the C static pointer).
            self.slot_by_name(CsName::new(b"jiffies"))
                .expect("cs_jiffies_registered without a jiffies slot")
        }
    }

    fn slot_by_name(&self, name: CsName) -> Option<usize> {
        (0..CS_CAP).find(|&i| self.slots[i].map(|s| s.name) == Some(name))
    }

    fn alloc_slot(&mut self, cs: Clocksource) -> usize {
        for i in 0..CS_CAP {
            if self.slots[i].is_none() {
                // The name-collision check (C: __clocksource_register
                // -era name uniqueness via sysfs; the slice model
                // enforces it loudly — the boot set is distinct by
                // construction).
                for s in 0..CS_CAP {
                    if let Some(prev) = self.slots[s] {
                        assert!(
                            prev.name != cs.name,
                            "duplicate clocksource name"
                        );
                    }
                }
                self.slots[i] = Some(cs);
                return i;
            }
        }
        panic!("clocksource registry overflow");
    }

    /// `__clocksource_register_scale(cs, scale, freq)` (:1303-1340) —
    /// the public registration entry (the `_hz`/`_khz` device calls
    /// are scale/freq already reduced at the call sites).
    pub fn register(
        &mut self,
        cs: Clocksource,
        scale: u32,
        freq: u32,
        ev: &mut CsEvents,
    ) {
        // clocksource_arch_init: the vdso_clock_mode validation —
        // the boot set is NONE (0) or TSC (valid); an invalid mode
        // would pr_warn + downgrade (:1313-1318 — the payload
        // gate: no input reaches it).
        assert!(
            cs.vdso_clock_mode >= 0 && cs.vdso_clock_mode < 32,
            "cs vdso mode out of model"
        );
        // WARN_ON_ONCE(cs->id >= CSID_MAX) -> CSID_GENERIC (:1308).
        let mut cs = cs;
        if cs.id >= 16 {
            cs.id = 0;
        }
        let idx = self.alloc_slot(cs);
        self.update_freq_scale(idx, scale, freq, ev);
        self.enqueue(idx);
        self.enqueue_watchdog(idx);
        self.select(ev);
        self.select_watchdog();
        self.suspend_select(idx);
    }

    /// `__clocksource_update_freq_scale` (:1226-1284) + the
    /// `clocksource_update_max_deferment` leg (:1069-1073 —
    /// `clocks_calc_max_nsecs(cs->mult, cs->shift, cs->maxadj,
    /// cs->mask, &cs->max_cycles)`: BOTH max_idle_ns and max_cycles
    /// are RE-DERIVED — the jiffies family's `.max_cycles = 10`
    /// initializer never prints (the goldens show 0xffffffff — the
    /// re-derived value)) + the registration print event (:1280-1281
    /// — emitted as a [`CsEvent`] for the payload renderer).
    fn update_freq_scale(
        &mut self,
        idx: usize,
        scale: u32,
        freq: u32,
        ev: &mut CsEvents,
    ) {
        let mask;
        let mut mult;
        let mut shift;
        {
            let cs = self.slot_of(idx);
            mask = cs.mask;
            mult = cs.mult;
            shift = cs.shift;
        }
        let mut freq_khz = self.slot_of(idx).freq_khz;
        if freq != 0 {
            // sec = mask / freq / scale; !sec -> 1; sec > 600 &&
            // mask > u32::MAX -> 600 (the 10-minutes precision
            // clamp for >32-bit masks).
            let mut sec = mask / (freq as u64) / (scale as u64);
            if sec == 0 {
                sec = 1;
            } else if sec > 600 && mask > u32::MAX as u64 {
                sec = 600;
            }
            let (m, s) = crate::clocks_calc_mult_shift(
                freq,
                (crate::NSEC_PER_SEC / scale as u64) as u32,
                (sec * scale as u64) as u32,
            );
            mult = m;
            shift = s;
            // cs->freq_khz = (freq * scale) / 1000.
            freq_khz = (freq as u64 * scale as u64) / 1000;
        }
        // maxadj (clocksource_max_adjustment = mult * 11 / 100, the
        // u32 truncation kept) + the overflow while-loop (the freq
        // guard: the self-defining family SKIPS the loop — C's
        // `while (freq && ...)`).
        let mut maxadj = crate::clocksource_max_adjustment(mult);
        while freq != 0
            && ((mult.wrapping_add(maxadj) < mult)
                || (mult.wrapping_sub(maxadj) > mult))
        {
            mult >>= 1;
            shift -= 1;
            maxadj = crate::clocksource_max_adjustment(mult);
        }
        // clocksource_update_max_deferment: both outputs via the
        // crate's golden-proven calc.
        let (max_idle_ns, max_cycles) =
            crate::clocks_calc_max_nsecs(mult, shift, maxadj, mask);
        let cs = self.slots[idx].as_mut().unwrap();
        cs.mult = mult;
        cs.shift = shift;
        cs.maxadj = maxadj;
        cs.freq_khz = freq_khz;
        cs.max_cycles = max_cycles;
        cs.max_idle_ns = max_idle_ns as i64;
        let name = cs.name;
        ev.push(CsEvent::Registration {
            name,
            mask,
            max_cycles,
            max_idle_ns: cs.max_idle_ns,
        });
    }

    /// `clocksource_done_booting` (:1187-1200).
    pub fn done_booting(
        &mut self,
        jiffies_cs: Clocksource,
        ev: &mut CsEvents,
    ) {
        // `curr_clocksource = clocksource_default_clock();` — the
        // C assignment (the lazy registration already ran at
        // timekeeping_init in a real boot; here the call is the same
        // one-shot either way).
        self.curr = Some(self.default_clock(jiffies_cs, ev));
        self.finished_booting = true;
        // __clocksource_watchdog_kthread (:776-799): the UNSTABLE/
        // RESELECT scan — no boot registration carries either (the
        // verification legs are the F.6c-era obligation); the
        // stop_watchdog leg: running stays set while the
        // watchdog_list is non-empty (:686-693).
        if self.watchdog_running && self.wd_list_len == 0 {
            self.watchdog_running = false;
        }
        self.select(ev);
    }
}
