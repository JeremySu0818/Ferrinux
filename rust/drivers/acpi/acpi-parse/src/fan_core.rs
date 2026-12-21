//! Fan core (drivers/acpi/fan_core.c:72-330): `_FST`
//! status, `_FIF` fine-grain info with step-size
//! clamping, `_FPS` speed states sorted by speed, and
//! the ACPI4 state get/set math. AML evaluation is a
//! caller-supplied seam; `acpi_extract_package` is
//! modeled as fixed-integer sub-packages.
//!
//! Errno mapping: `-EIO` when the method is absent,
//! `-ENODATA` for a NULL object, `-EPROTO` for a bad
//! `_FST` shape, `-EINVAL` for bad `_FIF`/`_FPS` or an
//! out-of-range state, `-ENOMEM` on allocation failure.

pub const ACPI_STATE_D0: u8 = 0;
pub const ACPI_STATE_D3_HOT: u8 = 3;
pub const ACPI_STATE_D3_COLD: u8 = 4;
pub const ACPI_FPS_NAME_LEN: usize = 20;

/// `struct acpi_fan_fst` (fan.h).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiFanFst {
    pub revision: u64,
    pub control: u64,
    pub speed: u64,
}

/// `struct acpi_fan_fif` (fan.h).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiFanFif {
    pub revision: u8,
    pub fine_grain_ctrl: u8,
    pub step_size: u8,
    pub low_speed_notification: u8,
}

/// `struct acpi_fan_fps` (fan.h), value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiFanFps {
    pub control: u64,
    pub trip_point: u64,
    pub speed: u64,
    pub noise_level: u64,
    pub power: u64,
    pub name: [u8; ACPI_FPS_NAME_LEN],
}

/// `acpi_fan_get_fst()` (fan_core.c:72): a 3-integer
/// package. `fst` is `None` when `_FST` is absent.
pub fn acpi_fan_get_fst(fst: Option<&[u64]>) -> Result<AcpiFanFst, i32> {
    let Some(pkg) = fst else {
        return Err(-5); // -EIO
    };
    if pkg.len() != 3 {
        return Err(-71); // -EPROTO
    }
    Ok(AcpiFanFst {
        revision: pkg[0],
        control: pkg[1],
        speed: pkg[2],
    })
}

/// `acpi_fan_get_fif()` (fan_core.c:236): NNNN extract
/// with the step-size clamp (0 → 1, > 9 → 9).
pub fn acpi_fan_get_fif(fif: Option<&[u64]>) -> Result<AcpiFanFif, i32> {
    let Some(fields) = fif else {
        return Err(-5); // -EIO (acpi_status passthrough)
    };
    if fields.len() != 4 {
        return Err(-22); // -EINVAL
    }
    let step_size = fields[2].clamp(1, 9) as u8;
    Ok(AcpiFanFif {
        revision: fields[0] as u8,
        fine_grain_ctrl: fields[1] as u8,
        step_size,
        low_speed_notification: fields[3] as u8,
    })
}

/// One evaluated `_FPS` sub-package (NNNNN + name).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FpsEntry {
    pub fields: [u64; 5],
    pub name: [u8; ACPI_FPS_NAME_LEN],
}

/// `acpi_fan_get_fps()` (fan_core.c:287): at least 2
/// elements (revision + states); each state is a
/// NNNNN package; sorted by speed ascending.
pub fn acpi_fan_get_fps(
    entries: Option<&[FpsEntry]>,
    alloc_ok: bool,
) -> Result<([AcpiFanFps; 16], usize), i32> {
    let Some(entries) = entries else {
        return Err(-5); // -EIO
    };
    if entries.is_empty() || entries.len() > 16 {
        return Err(-22); // -EINVAL
    }
    if !alloc_ok {
        return Err(-12); // -ENOMEM
    }
    let mut fps = [AcpiFanFps::default(); 16];
    for (i, entry) in entries.iter().enumerate() {
        fps[i] = AcpiFanFps {
            control: entry.fields[0],
            trip_point: entry.fields[1],
            speed: entry.fields[2],
            noise_level: entry.fields[3],
            power: entry.fields[4],
            name: entry.name,
        };
    }
    // Insertion sort by speed (upstream `sort`).
    for i in 1..entries.len() {
        let mut j = i;
        while j > 0 && fps[j - 1].speed > fps[j].speed {
            fps.swap(j - 1, j);
            j -= 1;
        }
    }
    Ok((fps, entries.len()))
}

/// `fan_get_state_acpi4()` (fan_core.c:108): fine-grain
/// fans decode `control / step_size` (control > 100 is
/// invalid); otherwise match the control value in the
/// sorted `_FPS` table.
pub fn fan_get_state_acpi4(
    fst: &AcpiFanFst,
    fif: &AcpiFanFif,
    fps: &[AcpiFanFps],
    fps_count: usize,
) -> Result<u64, i32> {
    if fif.fine_grain_ctrl != 0 {
        if fst.control > 100 {
            // Falls through to fps matching in upstream.
        } else {
            return Ok(fst.control / fif.step_size as u64);
        }
    }
    for (i, entry) in fps.iter().take(fps_count).enumerate() {
        if entry.control == fst.control {
            return Ok(i as u64);
        }
    }
    Err(-22) // -EINVAL
}

/// `fan_get_state()` (fan_core.c:144): D3 states are
/// off (0), D0 is on (1), anything else is -1.
pub fn fan_get_state(acpi_state: u8) -> Result<u64, i32> {
    Ok(match acpi_state {
        ACPI_STATE_D3_COLD | ACPI_STATE_D3_HOT => 0,
        ACPI_STATE_D0 => 1,
        _ => return Err(-1),
    })
}

/// `acpi_fan_speed_valid` (fan.h:84): a speed below
/// `U32_MAX` (0xFFFFFFFF signals no reporting).
pub fn acpi_fan_speed_valid(speed: u64) -> bool {
    speed < u32::MAX as u64
}

/// `acpi_fan_dsm_init` granularity leg (fan_core.c:333):
/// values over `U32_MAX` are `-EOVERFLOW`.
pub fn acpi_fan_dsm_granularity(value: u64) -> Result<u32, i32> {
    if value > u32::MAX as u64 {
        Err(-34) // -EOVERFLOW
    } else {
        Ok(value as u32)
    }
}

/// `min_trip_distance` (fan_core.c:43).
pub const MIN_TRIP_DISTANCE: u64 = 100;

/// `roundup_u64` (math64.h:444).
pub fn roundup_u64(x: u64, y: u32) -> u64 {
    x.div_ceil(y as u64) * y as u64
}

/// `rounddown` for u32.
pub fn rounddown_u32(x: u32, y: u32) -> u32 {
    x - x % y
}

/// `acpi_fan_dsm_start` (fan_core.c:402): set the trip
/// points to `(granularity, 0)` then `(3g, 2g)` to
/// force a notification. Returns the `(upper, lower)`
/// pairs in order.
pub fn acpi_fan_dsm_start(granularity: u32) -> [(u64, u64); 2] {
    [
        (granularity as u64, 0),
        (granularity as u64 * 3, granularity as u64 * 2),
    ]
}

/// `acpi_fan_dsm_update_trips_points` (fan_core.c:432):
/// widen the trip window by `min_trip_distance` around
/// the current speed, rounded to the granularity.
/// Returns `Err(-22)` for an invalid speed, `None`
/// when no granularity is configured.
pub fn acpi_fan_dsm_update_trips_points(
    granularity: u32,
    speed: u64,
) -> Result<Option<(u64, u64)>, i32> {
    if granularity == 0 {
        return Ok(None);
    }
    if !acpi_fan_speed_valid(speed) {
        return Err(-22); // -EINVAL
    }
    let upper = roundup_u64(speed + MIN_TRIP_DISTANCE, granularity);
    let lower = if speed <= MIN_TRIP_DISTANCE {
        0
    } else {
        rounddown_u32((speed - MIN_TRIP_DISTANCE) as u32, granularity) as u64
    };
    Ok(Some((upper, lower)))
}

/// `acpi_fan_power_valid` (fan.h:98).
pub fn acpi_fan_power_valid(power: u64) -> bool {
    power < u32::MAX as u64
}

/// `acpi_fan_get_current_fps` (fan_hwmon.c:18): the
/// `_FPS` entry whose control matches.
pub fn acpi_fan_get_current_fps(fps: &[AcpiFanFps], fps_count: usize, control: u64) -> Option<usize> {
    fps.iter()
        .take(fps_count)
        .position(|entry| entry.control == control)
}

/// `acpi_fan_hwmon_is_visible` (fan_hwmon.c:30): the
/// sysfs mode (0444) or 0 (hidden). `type` 0 = fan,
/// 1 = power; `attr` 0 = input, 1 = target.
pub fn acpi_fan_hwmon_is_visible(
    acpi4: bool,
    fine_grain: bool,
    fps: &[AcpiFanFps],
    fps_count: usize,
    sensor_type: u8,
    attr: u32,
) -> u32 {
    match sensor_type {
        0 => match attr {
            0 => 0o444,
            1 => {
                if !acpi4 || fine_grain {
                    0
                } else {
                    0o444
                }
            }
            _ => 0,
        },
        1 => match attr {
            0 => {
                if !acpi4 || fine_grain {
                    return 0;
                }
                if fps.iter().take(fps_count).any(|e| acpi_fan_power_valid(e.power)) {
                    0o444
                } else {
                    0
                }
            }
            _ => 0,
        },
        _ => 0,
    }
}

/// `acpi_fan_hwmon_read` (fan_hwmon.c:89) over the
/// value model: fan input from `_FST` speed, fan
/// target from the current `_FPS` speed, power input
/// from the current `_FPS` power (mW → µW, ×1000).
pub fn acpi_fan_hwmon_read(
    fst: &AcpiFanFst,
    fps: &[AcpiFanFps],
    fps_count: usize,
    sensor_type: u8,
    attr: u32,
) -> Result<i64, i32> {
    match sensor_type {
        0 => match attr {
            0 => {
                if !acpi_fan_speed_valid(fst.speed) {
                    return Err(-19); // -ENODEV
                }
                if fst.speed > i64::MAX as u64 {
                    return Err(-34); // -EOVERFLOW
                }
                Ok(fst.speed as i64)
            }
            1 => {
                let idx = acpi_fan_get_current_fps(fps, fps_count, fst.control)
                    .ok_or(-5)?; // -EIO
                if fps[idx].speed > i64::MAX as u64 {
                    return Err(-34);
                }
                Ok(fps[idx].speed as i64)
            }
            _ => Err(-95), // -EOPNOTSUPP
        },
        1 => match attr {
            0 => {
                let idx = acpi_fan_get_current_fps(fps, fps_count, fst.control)
                    .ok_or(-5)?;
                if !acpi_fan_power_valid(fps[idx].power) {
                    return Err(-19);
                }
                if fps[idx].power > (i64::MAX / 1000) as u64 {
                    return Err(-34);
                }
                Ok(fps[idx].power as i64 * 1000)
            }
            _ => Err(-95),
        },
        _ => Err(-95),
    }
}

/// `show_state()` (fan_attr.c:19): render an `_FPS`
/// entry as `control:trip:speed:noise:power\n` with
/// `not-defined` sentinels (0xFFFFFFFF, control > 100,
/// trip_point > 9). Noise is scaled by 100. Returns
/// the rendered length in the fixed buffer.
fn show_push(out: &mut [u8; 128], n: &mut usize, bytes: &[u8]) {
    for &b in bytes {
        if *n < out.len() {
            out[*n] = b;
            *n += 1;
        }
    }
}

fn show_num(out: &mut [u8; 128], n: &mut usize, v: u64, suffix: &[u8]) {
    let mut digits = [0u8; 20];
    let mut d = 0;
    let mut x = v;
    if x == 0 {
        digits[d] = b'0';
        d = 1;
    }
    while x != 0 {
        digits[d] = b'0' + (x % 10) as u8;
        x /= 10;
        d += 1;
    }
    digits[..d].reverse();
    show_push(out, n, &digits[..d]);
    show_push(out, n, suffix);
}

fn show_field(out: &mut [u8; 128], n: &mut usize, v: u64, cap: Option<u64>) {
    if v == u32::MAX as u64 || cap.is_some_and(|c| v > c) {
        show_push(out, n, b"not-defined:");
    } else {
        show_num(out, n, v, b":");
    }
}

pub fn fan_attr_show_state(fps: &AcpiFanFps, out: &mut [u8; 128]) -> usize {
    let mut n = 0usize;
    show_field(out, &mut n, fps.control, Some(100));
    show_field(out, &mut n, fps.trip_point, Some(9));
    show_field(out, &mut n, fps.speed, None);
    if fps.noise_level == u32::MAX as u64 {
        show_push(out, &mut n, b"not-defined:");
    } else {
        show_num(out, &mut n, fps.noise_level * 100, b":");
    }
    if fps.power == u32::MAX as u64 {
        show_push(out, &mut n, b"not-defined\n");
    } else {
        show_num(out, &mut n, fps.power, b"\n");
    }
    n
}

/// `fan_set_state_acpi4()` (fan_core.c:180): compute
/// the `_FSL` value — fine-grain states scale by
/// `step_size` with last-step compensation to 100;
/// discrete states use the `_FPS` control. Returns
/// the value to write, or `Err(-22)` out of range.
pub fn fan_set_state_acpi4(
    state: u64,
    fif: &AcpiFanFif,
    fps: &[AcpiFanFps],
    fps_count: usize,
) -> Result<u64, i32> {
    let max_state = if fif.fine_grain_ctrl != 0 {
        100 / fif.step_size as u64
    } else {
        (fps_count - 1) as u64
    };
    if state > max_state {
        return Err(-22);
    }
    if fif.fine_grain_ctrl != 0 {
        let mut value = state * fif.step_size as u64;
        if value + fif.step_size as u64 > 100 {
            value = 100;
        }
        Ok(value)
    } else {
        Ok(fps[state as usize].control)
    }
}
