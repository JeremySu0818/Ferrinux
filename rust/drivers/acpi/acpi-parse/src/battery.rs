//! Battery `_BIF`/`_BIX`/`_BST` package extraction
//! (drivers/acpi/battery.c:414-660): the offset-table
//! `extract_package` over a named-field value model,
//! the info/state quirk adjustments, and
//! `acpi_battery_is_full`. AML evaluation is a
//! caller-supplied seam.
//!
//! Errno mapping: `-EFAULT` for a short/non-package
//! `_BIF`/`_BIX`/`_BST`, `-ENODEV` when `_BST` is
//! absent.
//!
//! `ACPI_BATTERY_VALUE_UNKNOWN` is -1 (battery.c).

pub const ACPI_BATTERY_VALUE_UNKNOWN: i64 = -1;
/// `ACPI_BATTERY_POWER_UNIT_MA` (battery.c).
pub const ACPI_BATTERY_POWER_UNIT_MA: i64 = 1;

/// One named `struct acpi_battery` field (the
/// `acpi_offsets` table, value model).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryField {
    PowerUnit,
    DesignCapacity,
    FullChargeCapacity,
    Technology,
    DesignVoltage,
    DesignCapacityWarning,
    DesignCapacityLow,
    CapacityGranularity1,
    CapacityGranularity2,
    ModelNumber,
    SerialNumber,
    Type,
    OemInfo,
    Revision,
    CycleCount,
    MeasurementAccuracy,
    MaxSamplingTime,
    MinSamplingTime,
    MaxAveragingInterval,
    MinAveragingInterval,
    State,
    RateNow,
    CapacityNow,
    VoltageNow,
}

/// `struct acpi_battery` (value model).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiBattery {
    pub power_unit: i64,
    pub design_capacity: i64,
    pub full_charge_capacity: i64,
    pub technology: i64,
    pub design_voltage: i64,
    pub design_capacity_warning: i64,
    pub design_capacity_low: i64,
    pub capacity_granularity_1: i64,
    pub capacity_granularity_2: i64,
    pub model_number: [u8; 16],
    pub serial_number: [u8; 16],
    pub type_: [u8; 16],
    pub oem_info: [u8; 16],
    pub revision: i64,
    pub cycle_count: i64,
    pub measurement_accuracy: i64,
    pub max_sampling_time: i64,
    pub min_sampling_time: i64,
    pub max_averaging_interval: i64,
    pub min_averaging_interval: i64,
    pub state: i64,
    pub rate_now: i64,
    pub capacity_now: i64,
    pub voltage_now: i64,
}

impl AcpiBattery {
    fn set_int(&mut self, field: BatteryField, value: i64) {
        match field {
            BatteryField::PowerUnit => self.power_unit = value,
            BatteryField::DesignCapacity => self.design_capacity = value,
            BatteryField::FullChargeCapacity => self.full_charge_capacity = value,
            BatteryField::Technology => self.technology = value,
            BatteryField::DesignVoltage => self.design_voltage = value,
            BatteryField::DesignCapacityWarning => self.design_capacity_warning = value,
            BatteryField::DesignCapacityLow => self.design_capacity_low = value,
            BatteryField::CapacityGranularity1 => self.capacity_granularity_1 = value,
            BatteryField::CapacityGranularity2 => self.capacity_granularity_2 = value,
            BatteryField::Revision => self.revision = value,
            BatteryField::CycleCount => self.cycle_count = value,
            BatteryField::MeasurementAccuracy => self.measurement_accuracy = value,
            BatteryField::MaxSamplingTime => self.max_sampling_time = value,
            BatteryField::MinSamplingTime => self.min_sampling_time = value,
            BatteryField::MaxAveragingInterval => self.max_averaging_interval = value,
            BatteryField::MinAveragingInterval => self.min_averaging_interval = value,
            BatteryField::State => self.state = value,
            BatteryField::RateNow => self.rate_now = value,
            BatteryField::CapacityNow => self.capacity_now = value,
            BatteryField::VoltageNow => self.voltage_now = value,
            _ => {}
        }
    }
    fn set_str(&mut self, field: BatteryField, value: &[u8]) {
        let target = match field {
            BatteryField::ModelNumber => &mut self.model_number,
            BatteryField::SerialNumber => &mut self.serial_number,
            BatteryField::Type => &mut self.type_,
            BatteryField::OemInfo => &mut self.oem_info,
            _ => return,
        };
        *target = [0; 16];
        let n = value.len().min(15);
        target[..n].copy_from_slice(&value[..n]);
    }
}

/// One evaluated package element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BatteryPkgEntry {
    Integer(u64),
    String([u8; 16]),
    Other,
}

/// `extract_package()` (battery.c:480): walk the
/// offset table; integers land in int fields
/// (non-integers become -1), strings in string fields
/// (other types clear). A package shorter than the
/// table is `-EFAULT`.
pub fn extract_package(
    battery: &mut AcpiBattery,
    pkg: &[BatteryPkgEntry],
    offsets: &[BatteryField],
) -> i32 {
    if pkg.len() < offsets.len() {
        return -14; // -EFAULT
    }
    for (entry, field) in pkg.iter().zip(offsets.iter()) {
        match entry {
            BatteryPkgEntry::Integer(v) => {
                battery.set_int(*field, *v as i64);
                if matches!(
                    field,
                    BatteryField::ModelNumber
                        | BatteryField::SerialNumber
                        | BatteryField::Type
                        | BatteryField::OemInfo
                ) {
                    // Integer string fields: the raw bytes.
                    let bytes = v.to_le_bytes();
                    battery.set_str(*field, &bytes);
                }
            }
            BatteryPkgEntry::String(s) => {
                let n = s.iter().position(|&b| b == 0).unwrap_or(16);
                battery.set_str(*field, &s[..n]);
            }
            BatteryPkgEntry::Other => {
                battery.set_int(*field, -1);
                battery.set_str(*field, &[]);
            }
        }
    }
    0
}

/// The `_BIF` offset table (battery.c:421).
pub const INFO_OFFSETS: &[BatteryField] = &[
    BatteryField::PowerUnit,
    BatteryField::DesignCapacity,
    BatteryField::FullChargeCapacity,
    BatteryField::Technology,
    BatteryField::DesignVoltage,
    BatteryField::DesignCapacityWarning,
    BatteryField::DesignCapacityLow,
    BatteryField::CapacityGranularity1,
    BatteryField::CapacityGranularity2,
    BatteryField::ModelNumber,
    BatteryField::SerialNumber,
    BatteryField::Type,
    BatteryField::OemInfo,
];

/// The `_BIX` offset table (battery.c:437).
pub const EXTENDED_INFO_OFFSETS: &[BatteryField] = &[
    BatteryField::Revision,
    BatteryField::PowerUnit,
    BatteryField::DesignCapacity,
    BatteryField::FullChargeCapacity,
    BatteryField::Technology,
    BatteryField::DesignVoltage,
    BatteryField::DesignCapacityWarning,
    BatteryField::DesignCapacityLow,
    BatteryField::CycleCount,
    BatteryField::MeasurementAccuracy,
    BatteryField::MaxSamplingTime,
    BatteryField::MinSamplingTime,
    BatteryField::MaxAveragingInterval,
    BatteryField::MinAveragingInterval,
    BatteryField::CapacityGranularity1,
    BatteryField::CapacityGranularity2,
    BatteryField::ModelNumber,
    BatteryField::SerialNumber,
    BatteryField::Type,
    BatteryField::OemInfo,
];

/// The `_BST` offset table (battery.c:414).
pub const STATE_OFFSETS: &[BatteryField] = &[
    BatteryField::State,
    BatteryField::RateNow,
    BatteryField::CapacityNow,
    BatteryField::VoltageNow,
];

/// Quirk flags for the info/state adjustments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatteryQuirks {
    pub percentage_capacity: bool,
    pub thinkpad_mah: bool,
    pub degraded_full_charge: bool,
}

/// `extract_battery_info` quirk legs (battery.c:540-570):
/// percentage capacity mirrors design into full-charge;
/// ThinkPad mAh rescales by 10000 / design_voltage;
/// degraded full-charge caps capacity_now.
pub fn battery_apply_info_quirks(battery: &mut AcpiBattery, quirks: &BatteryQuirks) {
    if quirks.percentage_capacity {
        battery.full_charge_capacity = battery.design_capacity;
    }
    if quirks.thinkpad_mah && battery.power_unit != 0 && battery.design_voltage != 0 {
        battery.design_capacity = battery.design_capacity * 10000 / battery.design_voltage;
        battery.full_charge_capacity =
            battery.full_charge_capacity * 10000 / battery.design_voltage;
        battery.design_capacity_warning =
            battery.design_capacity_warning * 10000 / battery.design_voltage;
    }
    if quirks.degraded_full_charge
        && battery.capacity_now > battery.full_charge_capacity
    {
        battery.capacity_now = battery.full_charge_capacity;
    }
}

/// `acpi_battery_get_state` post-extraction legs
/// (battery.c:635-660): the s16 (dis)charge-rate fix
/// for mA units, percentage-capacity scaling, ThinkPad
/// mAh rescale, and the degraded cap.
pub fn battery_apply_state_quirks(battery: &mut AcpiBattery, quirks: &BatteryQuirks) {
    if battery.power_unit == ACPI_BATTERY_POWER_UNIT_MA
        && battery.rate_now != ACPI_BATTERY_VALUE_UNKNOWN
        && (battery.rate_now as i16) < 0
    {
        battery.rate_now = (battery.rate_now as i16).unsigned_abs() as i64;
    }
    if quirks.percentage_capacity
        && (0..=100).contains(&battery.capacity_now)
    {
        battery.capacity_now =
            battery.capacity_now * battery.full_charge_capacity / 100;
    }
    if quirks.thinkpad_mah && battery.power_unit != 0 && battery.design_voltage != 0 {
        battery.capacity_now = battery.capacity_now * 10000 / battery.design_voltage;
    }
    if quirks.degraded_full_charge
        && battery.capacity_now > battery.full_charge_capacity
    {
        battery.capacity_now = battery.full_charge_capacity;
    }
}

/// `acpi_battery_get_info` method selection
/// (battery.c:570-609): when `_BIX` is present, try it
/// first and fall back to `_BIF`; a broken `_BIX`
/// package skips the revision offset. Returns the
/// table used (`true` = `_BIX`) or `Err(-19)` when
/// neither method evaluates.
pub fn battery_info_method(
    xinfo_present: bool,
    bix_available: bool,
    bif_available: bool,
    bix_broken_package: bool,
) -> Result<(&'static [BatteryField], bool), i32> {
    if xinfo_present && bix_available {
        if bix_broken_package {
            return Ok((&EXTENDED_INFO_OFFSETS[1..], true));
        }
        return Ok((EXTENDED_INFO_OFFSETS, true));
    }
    if bif_available {
        return Ok((INFO_OFFSETS, false));
    }
    Err(-19) // -ENODEV
}

/// `acpi_battery_get_state` cache window
/// (battery.c:620-623): skip re-evaluation while
/// `jiffies < update_time + msecs_to_jiffies(cache_time)`
/// and `update_time` is set.
pub fn battery_state_cache_hit(update_time: u64, jiffies: u64, cache_time_ms: u64, hz: u64) -> bool {
    update_time != 0 && jiffies < update_time + cache_time_ms * hz / 1000
}

/// `acpi_battery_is_full()` (battery.c:572): unknown or
/// zero capacity is not full; full-charge equality or
/// capacity ≥ design capacity.
pub fn acpi_battery_is_full(battery: &AcpiBattery) -> bool {
    if battery.capacity_now == ACPI_BATTERY_VALUE_UNKNOWN || battery.capacity_now == 0 {
        return false;
    }
    if battery.full_charge_capacity == battery.capacity_now {
        return true;
    }
    battery.design_capacity <= battery.capacity_now
}
