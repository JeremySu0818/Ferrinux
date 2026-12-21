//! P-state probing (drivers/acpi/processor_perflib.c:216-420):
//! `_PCT` control/status register extraction and `_PSS`
//! performance-state parsing with the invalid-frequency
//! gap-fill. The caller supplies the evaluated packages;
//! `acpi_evaluate_object` dispatch and the AMD MSR
//! fixup (`amd_fixup_frequency`, vendor-dependent) are
//! recorded seams — the fixup is a caller-supplied
//! callback over the parsed states.
//!
//! Errno mapping: `-ENODEV` when `_PCT`/`_PSS` is
//! absent, `-EFAULT` for malformed packages, `-ENOMEM`
//! when the states array cannot be allocated (caller
//! `alloc_ok` seam).

/// `struct acpi_pct_register` (processor.h): 15 bytes
/// packed (1 + 2 + 1 + 1 + 1 + 1 + 8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiPctRegister {
    pub descriptor: u8,
    pub length: u16,
    pub space_id: u8,
    pub bit_width: u8,
    pub bit_offset: u8,
    pub reserved: u8,
    pub address: u64,
}

impl AcpiPctRegister {
    pub fn from_bytes(buf: &[u8]) -> Option<AcpiPctRegister> {
        if buf.len() < 15 {
            return None;
        }
        Some(AcpiPctRegister {
            descriptor: buf[0],
            length: u16::from_le_bytes([buf[1], buf[2]]),
            space_id: buf[3],
            bit_width: buf[4],
            bit_offset: buf[5],
            reserved: buf[6],
            address: u64::from_le_bytes(buf[7..15].try_into().ok()?),
        })
    }
}

/// `struct acpi_processor_px` (processor.h): one `_PSS`
/// state, six integers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiProcessorPx {
    pub core_frequency: u64,
    pub power: u64,
    pub transition_latency: u64,
    pub bus_master_latency: u64,
    pub control: u64,
    pub status: u64,
}

/// One evaluated `_PCT` element (buffer entries only).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PctEntry {
    Buffer([u8; 16]),
    Other,
}

/// The `_PCT` result: control + status registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PctRegisters {
    pub control_register: AcpiPctRegister,
    pub status_register: AcpiPctRegister,
}

/// `acpi_processor_get_performance_control()`
/// (perflib.c:216-273): exactly two buffer entries, each
/// at least `sizeof(struct acpi_pct_register)`.
pub fn acpi_processor_get_performance_control(
    pct: Option<&[PctEntry]>,
) -> Result<PctRegisters, i32> {
    let Some(pkg) = pct else {
        return Err(-19); // -ENODEV
    };
    if pkg.len() != 2 {
        return Err(-14); // -EFAULT
    }
    let PctEntry::Buffer(control) = pkg[0] else {
        return Err(-14);
    };
    let PctEntry::Buffer(status) = pkg[1] else {
        return Err(-14);
    };
    let Some(control_register) = AcpiPctRegister::from_bytes(&control[..]) else {
        return Err(-14);
    };
    let Some(status_register) = AcpiPctRegister::from_bytes(&status[..]) else {
        return Err(-14);
    };
    Ok(PctRegisters {
        control_register,
        status_register,
    })
}

/// One evaluated `_PSS` element: a six-integer
/// sub-package ("NNNNNN").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PssEntry {
    Integers([u64; 6]),
    Other,
}

/// The perflib platform-limit state (value model).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerflibLimit {
    pub performance_platform_limit: i64,
    pub state_count: usize,
    pub states: [AcpiProcessorPx; 16],
    pub ppc_in_use: bool,
    pub freq_qos_active: bool,
}

/// `acpi_processor_get_platform_limit()`
/// (processor_perflib.c:51-108): evaluate `_PPC`;
/// a non-`AE_NOT_FOUND` result marks `ppc_in_use`;
/// an already-current or out-of-range index is a
/// no-op. Otherwise update the limit and the freq
/// QoS request (index 0 → `FREQ_QOS_MAX_DEFAULT_VALUE`
/// = `INT_MAX`; else `states[index].core_frequency * 1000`).
pub fn acpi_processor_get_platform_limit(
    limit: &mut PerflibLimit,
    ppc: Option<u64>,
) -> i32 {
    let Some(ppc) = ppc else {
        // AE_NOT_FOUND: index 0, ppc_in_use unchanged.
        return apply_ppc_index(limit, 0);
    };
    limit.ppc_in_use = true;
    apply_ppc_index(limit, ppc as i64)
}

fn apply_ppc_index(limit: &mut PerflibLimit, index: i64) -> i32 {
    if limit.performance_platform_limit == index || index >= limit.state_count as i64 {
        return 0;
    }
    limit.performance_platform_limit = index;
    if !limit.freq_qos_active {
        return 0;
    }
    let _qos_value: i64 = if index == 0 {
        i32::MAX as i64
    } else {
        limit.states[index as usize].core_frequency as i64 * 1000
    };
    0
}

/// `acpi_processor_ppc_has_changed()`
/// (processor_perflib.c:123-152): with `ignore_ppc`
/// or no performance table, only the notification
/// `_OST` leg fires (status 1); otherwise re-read
/// `_PPC`, notify with the result, and update cpufreq
/// limits on success.
pub fn acpi_processor_ppc_has_changed(
    limit: &mut PerflibLimit,
    has_performance: bool,
    ignore_ppc: bool,
    event_flag: bool,
    ppc: Option<u64>,
    mut ost: impl FnMut(i32),
    mut update_limits: impl FnMut(),
) -> i32 {
    if ignore_ppc || !has_performance {
        if event_flag {
            ost(1);
        }
        return 0;
    }
    let ret = acpi_processor_get_platform_limit(limit, ppc);
    if event_flag {
        if ret < 0 {
            ost(1);
        } else {
            ost(0);
        }
    }
    if ret >= 0 {
        update_limits();
    }
    ret
}

/// `acpi_processor_get_performance_info()`
/// (processor_perflib.c:420-465): require a `_PCT`
/// method, then run the control and states legs; the
/// `_PPC` platform limit is read once unless
/// `ignore_ppc`. Returns the first error; `bios_warn`
/// models the `_PPC`-present-but-no-frequencies FW_BUG
/// warning (only when the failure came before the
/// limit leg and `_PPC` exists with EST).
pub fn acpi_processor_get_performance_info(
    has_pct: bool,
    ignore_ppc: bool,
    has_ppc: bool,
    has_est: bool,
    control: impl FnOnce() -> i32,
    states: impl FnOnce() -> i32,
    platform_limit: impl FnOnce() -> i32,
) -> (i32, bool) {
    if !has_pct {
        return (-19, false); // -ENODEV
    }
    let mut result = control();
    if result != 0 {
        return (result, has_ppc && has_est);
    }
    result = states();
    if result != 0 {
        return (result, has_ppc && has_est);
    }
    if !ignore_ppc {
        result = platform_limit();
    }
    (result, false)
}

/// Result of `acpi_processor_get_performance_states`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PssStates {
    pub states: [AcpiProcessorPx; 16],
    pub state_count: usize,
}

/// `acpi_processor_get_performance_states()`
/// (perflib.c:323-417): each state is six integers; an
/// invalid frequency (zero or not representable as
/// u32 KHz) is remembered in `last_invalid` and the
/// next valid state is copied over it; if the first
/// state is invalid the whole table is rejected; a
/// trailing invalid run shrinks `state_count`.
/// `amd_fixup` runs per state before validation, as in
/// upstream. `alloc_ok` models the `states` allocation.
pub fn acpi_processor_get_performance_states(
    pss: Option<&[PssEntry]>,
    alloc_ok: bool,
    mut amd_fixup: impl FnMut(&mut AcpiProcessorPx, usize),
) -> Result<PssStates, i32> {
    let Some(pkg) = pss else {
        return Err(-19); // -ENODEV
    };
    if !alloc_ok {
        return Err(-12); // -ENOMEM
    }
    if pkg.len() > 16 {
        return Err(-14);
    }
    let mut states = [AcpiProcessorPx::default(); 16];
    let mut last_invalid: i64 = -1;
    for (i, entry) in pkg.iter().enumerate() {
        let PssEntry::Integers(vals) = entry else {
            return Err(-14);
        };
        states[i] = AcpiProcessorPx {
            core_frequency: vals[0],
            power: vals[1],
            transition_latency: vals[2],
            bus_master_latency: vals[3],
            control: vals[4],
            status: vals[5],
        };
        amd_fixup(&mut states[i], i);
        // `!px->core_frequency || (u32)(freq * 1000) != freq * 1000`
        let freq = states[i].core_frequency;
        if freq == 0 || (freq * 1000) != ((freq * 1000) as u32) as u64 {
            if last_invalid == -1 {
                last_invalid = i as i64;
            }
        } else if last_invalid != -1 {
            // Copy this valid entry over last_invalid.
            states[last_invalid as usize] = states[i];
            last_invalid += 1;
        }
    }
    if last_invalid == 0 {
        return Err(-14);
    }
    let state_count = if last_invalid > 0 {
        last_invalid as usize
    } else {
        pkg.len()
    };
    Ok(PssStates {
        states,
        state_count,
    })
}
