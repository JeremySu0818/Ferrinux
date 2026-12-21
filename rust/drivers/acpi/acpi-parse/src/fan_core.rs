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
