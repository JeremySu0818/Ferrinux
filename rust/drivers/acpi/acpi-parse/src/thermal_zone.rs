//! Thermal zone temperature / trip-point legs
//! (drivers/acpi/thermal.c:128-182, 461-545): `_TMP`
//! and `_TZP` evaluation, the deci-Kelvin conversion,
//! trend computation, and the trip-point collection
//! loop. The `_PSV`/`_ACx` AML evaluation and device
//! binding are caller seams.
//!
//! `THERMAL_TEMP_INVALID` is -274000 (thermal.h:30).
//! `ACPI_THERMAL_MAX_ACTIVE` is 10 (thermal.c:45).

pub const THERMAL_TEMP_INVALID: i64 = -274000;
pub const ACPI_THERMAL_MAX_ACTIVE: usize = 10;
/// `ACPI_THERMAL_TRIP_PASSIVE` (thermal.c:48).
pub const ACPI_THERMAL_TRIP_PASSIVE: i32 = -1;

/// One trip point (the `temp_dk` of `acpi_thermal_trip`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThermalTrip {
    pub temp_dk: i64,
}

/// The passive trip plus its trend coefficients.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PassiveTrip {
    pub trip: ThermalTrip,
    pub tc1: i64,
    pub tc2: i64,
}

/// The `struct acpi_thermal` value model (subset).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiThermal {
    pub temp_dk: i64,
    pub last_temp_dk: i64,
    pub polling_frequency: u64,
    pub kelvin_offset: i64,
    pub passive: PassiveTrip,
    pub active: [ThermalTrip; ACPI_THERMAL_MAX_ACTIVE],
}

/// `acpi_thermal_get_temperature()` (thermal.c:128):
/// shift `temp_dk` into `last_temp_dk`, then evaluate
/// `_TMP`. `tmp` is `None` when `_TMP` fails.
pub fn acpi_thermal_get_temperature(tz: &mut AcpiThermal, tmp: Option<u64>) -> i32 {
    tz.last_temp_dk = tz.temp_dk;
    let Some(tmp) = tmp else {
        return -19; // -ENODEV
    };
    tz.temp_dk = tmp as i64;
    0
}

/// `acpi_thermal_get_polling_frequency()` (thermal.c:152):
/// evaluate `_TZP` into `polling_frequency`.
pub fn acpi_thermal_get_polling_frequency(tz: &mut AcpiThermal, tmp: Option<u64>) -> i32 {
    let Some(tmp) = tmp else {
        return -19; // -ENODEV
    };
    tz.polling_frequency = tmp;
    0
}

/// `celsius_to_deci_kelvin` (units.h): divide
/// `t * 1000 + 273150` by 100, rounding to nearest.
pub fn celsius_to_deci_kelvin(t: i64) -> i64 {
    let v = t * 1000 + 273150;
    (v + 50) / 100
}

/// `acpi_thermal_get_critical_trip()` (thermal.c:347):
/// the `crt` override wins; `crt == -1` disables; a
/// `_CRT` result at or below 2732 dK (below 0 °C) is
/// invalid. `crt_eval` models `acpi_critical_trip_temp`
/// (`None` = evaluation failed).
pub fn acpi_thermal_get_critical_trip(crt: i32, crt_eval: Option<i64>) -> i64 {
    if crt > 0 {
        return celsius_to_deci_kelvin(crt as i64);
    }
    if crt == -1 {
        return THERMAL_TEMP_INVALID;
    }
    let Some(temp) = crt_eval else {
        return THERMAL_TEMP_INVALID;
    };
    if temp <= 2732 {
        return THERMAL_TEMP_INVALID;
    }
    temp
}

/// `acpi_thermal_get_hot_trip()` (thermal.c:377):
/// a failed `_HOT` evaluation or an invalid value
/// yields `THERMAL_TEMP_INVALID`.
pub fn acpi_thermal_get_hot_trip(hot_eval: Option<i64>) -> i64 {
    match hot_eval {
        Some(v) if v != THERMAL_TEMP_INVALID => v,
        _ => THERMAL_TEMP_INVALID,
    }
}

/// `deci_kelvin_to_millicelsius_with_offset` (units.h).
pub fn deci_kelvin_to_millicelsius_with_offset(t: i64, offset: i64) -> i64 {
    t * 100 - offset
}

/// `acpi_thermal_temp()` (thermal.c:172): convert a
/// deci-Kelvin reading; an invalid reading or a
/// non-positive result is `THERMAL_TEMP_INVALID`.
pub fn acpi_thermal_temp(tz: &AcpiThermal, temp_deci_k: i64) -> i64 {
    if temp_deci_k == THERMAL_TEMP_INVALID {
        return THERMAL_TEMP_INVALID;
    }
    let temp = deci_kelvin_to_millicelsius_with_offset(temp_deci_k, tz.kelvin_offset);
    if temp <= 0 {
        THERMAL_TEMP_INVALID
    } else {
        temp
    }
}

/// Thermal trend (thermal.h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThermalTrend {
    Raising,
    Dropping,
    Stable,
}

/// `thermal_get_trend()` (thermal.c:500): passive trips
/// use the tc1/tc2 weighted delta (against the trip's
/// `temp_dk`); active trips raise when the current
/// temperature exceeds the trip's millidegree
/// temperature. Returns `Err(-22)` when neither applies.
pub fn thermal_get_trend(
    tz: &AcpiThermal,
    trip_type: i32,
    trip_value: i64,
) -> Result<ThermalTrend, i32> {
    match trip_type {
        // THERMAL_TRIP_PASSIVE
        0 => {
            let t = tz.passive.tc1 * (tz.temp_dk - tz.last_temp_dk)
                + tz.passive.tc2 * (tz.temp_dk - trip_value);
            Ok(if t > 0 {
                ThermalTrend::Raising
            } else if t < 0 {
                ThermalTrend::Dropping
            } else {
                ThermalTrend::Stable
            })
        }
        // THERMAL_TRIP_ACTIVE
        1 => {
            if acpi_thermal_temp(tz, tz.temp_dk) > trip_value {
                Ok(ThermalTrend::Raising)
            } else {
                Err(-22)
            }
        }
        _ => Err(-22),
    }
}

/// `acpi_thermal_aml_dependency_fix()` (thermal.c:711):
/// evaluate `_CRT`, `_HOT`, `_PSV`, then `_AC0.._AC9`
/// stopping at the first missing (`AE_NOT_FOUND`),
/// and finally `_TMP` — in that order. Returns the
/// evaluation sequence for the given `_ACx` presence
/// count.
pub fn acpi_thermal_aml_dependency_fix(ac_count: usize) -> (usize, [&'static str; 14]) {
    let mut seq = [
        "_CRT", "_HOT", "_PSV", "_AC0", "_AC1", "_AC2", "_AC3", "_AC4", "_AC5", "_AC6",
        "_AC7", "_AC8", "_AC9", "_TMP",
    ];
    let keep = 3 + ac_count.min(10);
    seq[keep] = "_TMP";
    (keep + 1, seq)
}

/// `acpi_thermal_guess_offset()` (thermal.c:737): pick
/// the Kelvin offset from the critical trip point —
/// a value ≡ 1 (mod 5) implies 273.1, otherwise 273.2.
pub fn acpi_thermal_guess_offset(crit_temp: i64) -> i64 {
    if crit_temp != THERMAL_TEMP_INVALID && crit_temp % 5 == 1 {
        273100
    } else {
        273200
    }
}

/// The `thermal_check_count` refcount gate of
/// `acpi_thermal_check_fn()` (thermal.c:747-770):
/// `refcount_dec_not_one` bails when the count was 1
/// (a check is already running); otherwise the zone
/// is updated and the count is incremented back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThermalCheckCount {
    pub count: u32,
}

impl ThermalCheckCount {
    /// Run one check cycle: returns `true` when the
    /// update should proceed (count was > 1), `false`
    /// when the caller must bail out. On proceed, the
    /// count is decremented then re-incremented around
    /// the update, so it is unchanged when this returns.
    pub fn run_check(&mut self, update: impl FnOnce()) -> bool {
        if self.count <= 1 {
            // refcount_dec_not_one fails: bail.
            return false;
        }
        self.count -= 1;
        update();
        self.count += 1;
        true
    }
}

/// Trip types (thermal.h enum order).
pub const THERMAL_TRIP_CRITICAL: u8 = 0;
pub const THERMAL_TRIP_HOT: u8 = 1;
pub const THERMAL_TRIP_PASSIVE: u8 = 2;
pub const THERMAL_TRIP_ACTIVE: u8 = 3;

/// One `thermal_trip` table entry (probe build).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProbeTripEntry {
    pub type_: u8,
    pub temperature: i64,
    /// Index into `active` (or -1 for critical/hot).
    pub active_index: i32,
}

/// `ACPI_THERMAL_MAX_NR_TRIPS` (thermal.c:50): active + 3.
pub const ACPI_THERMAL_MAX_NR_TRIPS: usize = ACPI_THERMAL_MAX_ACTIVE + 3;

/// `acpi_thermal_probe` trip-table build
/// (thermal.c:856-888): critical, hot, passive, then
/// actives in order stopping at the first invalid one.
/// Returns `(count, passive_delay, table)`.
pub fn acpi_thermal_probe_trip_table(
    tz: &AcpiThermal,
    crit_temp: i64,
    hot_temp: i64,
    passive_delay: i32,
) -> (usize, i32, [ProbeTripEntry; ACPI_THERMAL_MAX_NR_TRIPS]) {
    let mut table = [ProbeTripEntry::default(); ACPI_THERMAL_MAX_NR_TRIPS];
    let mut count = 0usize;
    if crit_temp != THERMAL_TEMP_INVALID {
        table[count] = ProbeTripEntry {
            type_: THERMAL_TRIP_CRITICAL,
            temperature: acpi_thermal_temp(tz, crit_temp),
            active_index: -1,
        };
        count += 1;
    }
    if hot_temp != THERMAL_TEMP_INVALID {
        table[count] = ProbeTripEntry {
            type_: THERMAL_TRIP_HOT,
            temperature: acpi_thermal_temp(tz, hot_temp),
            active_index: -1,
        };
        count += 1;
    }
    if tz.passive.trip.temp_dk != THERMAL_TEMP_INVALID {
        table[count] = ProbeTripEntry {
            type_: THERMAL_TRIP_PASSIVE,
            temperature: acpi_thermal_temp(tz, tz.passive.trip.temp_dk),
            active_index: -1,
        };
        count += 1;
    }
    for (i, trip) in tz.active.iter().enumerate() {
        if trip.temp_dk == THERMAL_TEMP_INVALID {
            break;
        }
        table[count] = ProbeTripEntry {
            type_: THERMAL_TRIP_ACTIVE,
            temperature: acpi_thermal_temp(tz, trip.temp_dk),
            active_index: i as i32,
        };
        count += 1;
    }
    (count, passive_delay, table)
}

/// The passive trip needs its delay too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassiveTripFull {
    pub tc1: i64,
    pub tc2: i64,
    pub delay: i32,
}

/// `passive_trip_params_init()` (thermal.c:380): `_TC1`
/// and `_TC2` are required; the delay comes from `_TFP`
/// when present, else `_TSP * 100`.
pub fn passive_trip_params_init(tc1: Option<u64>, tc2: Option<u64>, tfp: Option<u64>, tsp: Option<u64>) -> Option<PassiveTripFull> {
    let tc1 = tc1?;
    let tc2 = tc2?;
    let delay = match tfp {
        Some(v) => v as i32,
        None => tsp? as i32 * 100,
    };
    Some(PassiveTripFull {
        tc1: tc1 as i64,
        tc2: tc2 as i64,
        delay,
    })
}

/// `acpi_thermal_init_trip()` (thermal.c:422): resolve
/// the trip temperature for the passive (`index == -1`)
/// or active trip; `update_devices` models the
/// `update_trip_devices` binding leg. On any failure
/// the trip is invalidated.
pub fn acpi_thermal_init_trip(
    tz: &mut AcpiThermal,
    index: i32,
    psv: i32,
    act: i32,
    psv_eval: Option<i64>,
    act_eval: Option<i64>,
    update_devices: impl FnOnce() -> bool,
) -> bool {
    let fail = |tz: &mut AcpiThermal, index: i32| {
        if index == ACPI_THERMAL_TRIP_PASSIVE {
            tz.passive.trip.temp_dk = THERMAL_TEMP_INVALID;
        } else {
            tz.active[index as usize].temp_dk = THERMAL_TEMP_INVALID;
        }
        false
    };
    let temp = if index == ACPI_THERMAL_TRIP_PASSIVE {
        if psv == -1 {
            return fail(tz, index);
        }
        if psv > 0 {
            celsius_to_deci_kelvin(psv as i64)
        } else {
            match psv_eval {
                Some(v) => v,
                None => return fail(tz, index),
            }
        }
    } else {
        if act == -1 {
            return fail(tz, index);
        }
        let Some(mut temp) = act_eval else {
            return fail(tz, index);
        };
        if act > 0 {
            temp = temp.min(celsius_to_deci_kelvin(act as i64));
        }
        temp
    };
    if temp == THERMAL_TEMP_INVALID || !update_devices() {
        return fail(tz, index);
    }
    if index == ACPI_THERMAL_TRIP_PASSIVE {
        tz.passive.trip.temp_dk = temp;
    } else {
        tz.active[index as usize].temp_dk = temp;
    }
    true
}

/// `acpi_thermal_get_trip_points()` (thermal.c:461):
/// init the passive trip, then actives until the first
/// failure; the remaining actives are invalidated.
pub fn acpi_thermal_get_trip_points(
    tz: &mut AcpiThermal,
    mut init_trip: impl FnMut(&mut AcpiThermal, i32) -> bool,
) {
    init_trip(tz, ACPI_THERMAL_TRIP_PASSIVE);
    let mut i = 0usize;
    while i < ACPI_THERMAL_MAX_ACTIVE {
        if !init_trip(tz, i as i32) {
            break;
        }
        i += 1;
    }
    while i < ACPI_THERMAL_MAX_ACTIVE {
        tz.active[i].temp_dk = THERMAL_TEMP_INVALID;
        i += 1;
    }
}
