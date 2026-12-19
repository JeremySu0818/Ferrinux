//! `arch/x86/kernel/hpet.c` — the `CONFIG_HPET_EMULATE_RTC` subset
//! (pinned v7.3.9, hpet.c:1180-1382): the HPET channel-1 RTC
//! emulation state + the rtc_cmos-era entry points
//! `hpet_register_irq_handler` / `hpet_rtc_timer_init` /
//! `hpet_mask_rtc_irq_bit` / `hpet_set_rtc_irq_bit` /
//! `hpet_set_alarm_time` / `hpet_set_periodic_freq` + the
//! `hpet_rtc_interrupt` / `hpet_rtc_timer_reinit` runtime.
//!
//! The LIVE MMIO runs through the caller's `HpetAccess`. The
//! channel-0 clockevent's `mult`/`shift` (the `hpet_base.
//! channels[0].evt` fields C reads directly) are passed as plain
//! inputs by the payload, which owns the live device record — this
//! keeps the dependency direction clean.
//!
//! Boot-era boundary (fail-loud, never silent): the UIE/AIE/PIE
//! accumulation legs of `hpet_rtc_interrupt` require
//! `mc146818_get_time` + the RTC-core `rtc_update_irq` dispatch
//! (`/dev/rtc` era, a later unit). `hpet_rtc_flags` is provably 0
//! throughout the modelled boot window (only ioctl-era
//! `hpet_set_rtc_irq_bit` sets bits; the probe only masks), so the
//! handler returns `Err(())` when any flag bit is set — the payload
//! fails loud there instead of faking the dispatch.

use crate::{
    HpetAccess, HPET_COUNTER, HPET_T1_CFG, HPET_T1_CMP, HPET_TN_32BIT, HPET_TN_ENABLE,
    HPET_TN_PERIODIC,
};

/// `DEFAULT_RTC_INT_FREQ` / `DEFAULT_RTC_SHIFT` (hpet.c:1204-1205).
pub const DEFAULT_RTC_INT_FREQ: u32 = 64;
pub const DEFAULT_RTC_SHIFT: u32 = 6;

/// The `hpet_rtc_flags` bit space uses the RTC_CONTROL enable bits
/// (mc146818rtc.h): PIE 0x40, AIE 0x20, UIE 0x10.
pub const RTC_PIE: u32 = 0x40;
pub const RTC_AIE: u32 = 0x20;
pub const RTC_UIE: u32 = 0x10;
/// The UIE/AIE "read current time" gate in `hpet_rtc_interrupt`
/// (hpet.c: the `hpet_rtc_flags & (RTC_UIE | RTC_AIE)` leg).
pub const RTC_UIE_OR_AIE: u32 = RTC_UIE | RTC_AIE;

/// `IRQ_HANDLED` / `IRQ_NONE` (include/linux/irqreturn.h).
pub const IRQ_HANDLED: i32 = 1;

/// `hpet_cnt_ahead(c1, c2)` (hpet.c:1223-1226).
pub fn hpet_cnt_ahead(c1: u32, c2: u32) -> bool {
    (c2.wrapping_sub(c1) as i32) < 0
}

/// The handler-slot identity: C stores the raw `rtc_irq_handler`
/// pointer; the model records which known handler it is (`cmos_interrupt`
/// is the only registrant — `rtc_cmos` with `use_hpet_alarm()`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RtcIrqHandler {
    CmosInterrupt,
}

/// The file-static emulation state (hpet.c:1210-1217).
pub struct HpetRtcEmul {
    /// `rtc_irq_handler irq_handler` (NULL = unregistered).
    pub irq_handler: Option<RtcIrqHandler>,
    /// `unsigned long hpet_rtc_flags`.
    pub flags: u32,
    /// `int hpet_prev_update_sec` (C zero-initialised; set to -1
    /// when UIE is newly enabled).
    pub prev_update_sec: i32,
    /// `struct rtc_time hpet_alarm_time` — the h/m/s the emulation
    /// compares against.
    pub alarm_hms: [u32; 3],
    /// `unsigned long hpet_pie_count`.
    pub pie_count: u64,
    /// `u32 hpet_t1_cmp`.
    pub t1_cmp: u32,
    /// `u32 hpet_default_delta`.
    pub default_delta: u32,
    /// `u32 hpet_pie_delta`.
    pub pie_delta: u32,
    /// `unsigned long hpet_pie_limit`.
    pub pie_limit: u64,
    /// Cumulative `lost_ints` — the `pr_warn("Lost %d RTC
    /// interrupts")` leg (rate-limited); nonzero is observable-only
    /// via that print, recorded for the fail-loud gate.
    pub lost_ints_total: u64,
}

impl HpetRtcEmul {
    pub const NEW: HpetRtcEmul = HpetRtcEmul {
        irq_handler: None,
        flags: 0,
        prev_update_sec: 0,
        alarm_hms: [0; 3],
        pie_count: 0,
        t1_cmp: 0,
        default_delta: 0,
        pie_delta: 0,
        pie_limit: 0,
        lost_ints_total: 0,
    };

    /// `hpet_register_irq_handler` (hpet.c:1232-1242): -ENODEV when
    /// the HPET is disabled, -EBUSY when a handler is already
    /// registered, else the slot stores `cmos_interrupt`.
    pub fn register_irq_handler(&mut self, hpet_enabled: bool, h: RtcIrqHandler) -> i32 {
        if !hpet_enabled {
            return -19; // -ENODEV
        }
        if self.irq_handler.is_some() {
            return -16; // -EBUSY
        }
        self.irq_handler = Some(h);
        0
    }

    /// `hpet_unregister_irq_handler` (hpet.c:1248-1256).
    pub fn unregister_irq_handler(&mut self, hpet_enabled: bool) {
        if !hpet_enabled {
            return;
        }
        self.irq_handler = None;
        self.flags = 0;
    }

    /// `hpet_disable_rtc_channel` (hpet.c:1294-1300).
    pub fn disable_rtc_channel<A: HpetAccess + ?Sized>(&mut self, a: &mut A) {
        let mut cfg = a.readl(HPET_T1_CFG);
        cfg &= !HPET_TN_ENABLE;
        a.writel(cfg, HPET_T1_CFG);
    }

    /// `hpet_rtc_timer_init` (hpet.c:1264-1301): the lazy
    /// `hpet_default_delta` from the channel-0 event's mult/shift
    /// (`clc = mult * NSEC_PER_SEC >> (shift + DEFAULT_RTC_SHIFT)`),
    /// the delta select, then the live CMP write + CFG RMW
    /// (clear PERIODIC, set ENABLE|32BIT — one-shot mode).
    /// `Ok(1)`/`Ok(0)` is C's return.
    // The `Err(())` leg is the module-doc fail-loud seam (the
    // ioctl-era runtime), never an ad-hoc error enum.
    #[allow(clippy::result_unit_err)]
    pub fn timer_init<A: HpetAccess + ?Sized>(
        &mut self,
        hpet_enabled: bool,
        a: &mut A,
        evt_mult: u32,
        evt_shift: u32,
    ) -> Result<i32, ()> {
        if !hpet_enabled {
            return Ok(0);
        }
        if self.default_delta == 0 {
            let mut clc = (evt_mult as u64).checked_mul(1_000_000_000).ok_or(())?;
            clc >>= evt_shift + DEFAULT_RTC_SHIFT;
            self.default_delta = clc as u32;
        }
        let delta = if self.flags & RTC_PIE != 0 && self.pie_limit == 0 {
            self.pie_delta
        } else {
            self.default_delta
        };
        let cnt = delta.wrapping_add(a.readl(HPET_COUNTER));
        a.writel(cnt, HPET_T1_CMP);
        self.t1_cmp = cnt;
        let mut cfg = a.readl(HPET_T1_CFG);
        cfg &= !HPET_TN_PERIODIC;
        cfg |= HPET_TN_ENABLE | HPET_TN_32BIT;
        a.writel(cfg, HPET_T1_CFG);
        Ok(1)
    }

    /// `hpet_mask_rtc_irq_bit` (hpet.c:1316-1327): clear bits, and
    /// when the flags go fully clear the channel is disabled.
    pub fn mask_rtc_irq_bit<A: HpetAccess + ?Sized>(
        &mut self,
        hpet_enabled: bool,
        a: &mut A,
        bits: u32,
    ) -> i32 {
        if !hpet_enabled {
            return 0;
        }
        self.flags &= !bits;
        if self.flags == 0 {
            self.disable_rtc_channel(a);
        }
        1
    }

    /// `hpet_set_rtc_irq_bit` (hpet.c:1329-1344) — ioctl-era entry
    /// (never reached in the modelled window; the state leg is
    /// faithful so the boot-era handler gate above stays provably
    /// sound rather than accidental). The re-init on the 0 -> nonzero
    /// transition is the LIVE `hpet_rtc_timer_init`.
    // The `Err(())` leg is the module-doc fail-loud seam (the
    // ioctl-era runtime), never an ad-hoc error enum.
    #[allow(clippy::result_unit_err)]
    pub fn set_rtc_irq_bit<A: HpetAccess + ?Sized>(
        &mut self,
        hpet_enabled: bool,
        a: &mut A,
        bits: u32,
        evt_mult: u32,
        evt_shift: u32,
    ) -> Result<i32, ()> {
        if !hpet_enabled {
            return Ok(0);
        }
        let oldbits = self.flags;
        self.flags |= bits;
        if bits & RTC_UIE != 0 && oldbits & RTC_UIE == 0 {
            self.prev_update_sec = -1;
        }
        if oldbits == 0 {
            self.timer_init(true, a, evt_mult, evt_shift)?;
        }
        Ok(1)
    }

    /// `hpet_set_alarm_time` (hpet.c:1346-1358).
    pub fn set_alarm_time(&mut self, hpet_enabled: bool, hrs: u32, min: u32, sec: u32) -> i32 {
        if !hpet_enabled {
            return 0;
        }
        self.alarm_hms = [hrs, min, sec];
        1
    }

    /// `hpet_set_periodic_freq` (hpet.c:1361-1382): freq <= 64 ->
    /// pie_limit = 64/freq; else the live pie_delta from the
    /// channel-0 mult/shift (`clc = mult * NSEC_PER_SEC / freq >>
    /// shift`) + pie_limit 0. The probe's call is freq 1024 -> the
    /// second leg.
    // The `Err(())` leg is the module-doc fail-loud seam (the
    // ioctl-era runtime), never an ad-hoc error enum.
    #[allow(clippy::result_unit_err)]
    pub fn set_periodic_freq(
        &mut self,
        hpet_enabled: bool,
        freq: u32,
        evt_mult: u32,
        evt_shift: u32,
    ) -> Result<i32, ()> {
        if !hpet_enabled {
            return Ok(0);
        }
        if freq <= DEFAULT_RTC_INT_FREQ {
            self.pie_limit = (DEFAULT_RTC_INT_FREQ / freq) as u64;
        } else {
            let mut clc = (evt_mult as u64).checked_mul(1_000_000_000).ok_or(())?;
            clc /= freq as u64;
            clc >>= evt_shift;
            self.pie_delta = clc as u32;
            self.pie_limit = 0;
        }
        Ok(1)
    }

    /// `hpet_rtc_timer_reinit` (hpet.c:1384-1413): flags==0 ->
    /// disable the channel FIRST, then the comparator catch-up loop,
    /// then the lost-ints accounting (pie_count bump + the
    /// rate-limited pr_warn — recorded).
    pub fn timer_reinit<A: HpetAccess + ?Sized>(&mut self, a: &mut A) {
        if self.flags == 0 {
            self.disable_rtc_channel(a);
        }
        let delta = if self.flags & RTC_PIE != 0 && self.pie_limit == 0 {
            self.pie_delta
        } else {
            self.default_delta
        };
        let mut lost: i64 = -1;
        loop {
            self.t1_cmp = self.t1_cmp.wrapping_add(delta);
            a.writel(self.t1_cmp, HPET_T1_CMP);
            lost += 1;
            if hpet_cnt_ahead(self.t1_cmp, a.readl(HPET_COUNTER)) {
                break;
            }
        }
        if lost != 0 {
            if self.flags & RTC_PIE != 0 {
                self.pie_count += lost as u64;
            }
            self.lost_ints_total += lost as u64;
        }
    }

    /// `hpet_rtc_interrupt` (hpet.c:1415-1465) — the boot-era body:
    /// the reinit, then the (unreachable-at-boot) flag legs and the
    /// `irq_handler(rtc_int_flag, dev_id)` dispatch. `Err(())`
    /// marks the ioctl-era seam (any enable flag set): the payload
    /// fails loud — reaching it would require the RTC-core
    /// `rtc_update_irq` dispatch (later unit). Boot facts this
    /// models: the FIRST firing sees flags==0, the reinit DISABLES
    /// the channel, and the handler returns IRQ_HANDLED silently.
    // The `Err(())` leg is the module-doc fail-loud seam (the
    // ioctl-era runtime), never an ad-hoc error enum.
    #[allow(clippy::result_unit_err)]
    pub fn rtc_interrupt<A: HpetAccess + ?Sized>(&mut self, a: &mut A) -> Result<i32, ()> {
        self.timer_reinit(a);
        if self.flags != 0 {
            return Err(());
        }
        Ok(IRQ_HANDLED)
    }
}
