//! `drivers/input/mouse/logips2pp.c` — the Logitech PS2++
//! detector (pinned v7.3.9).
//!
//! Leg map: model/kind/feature constants (:17-29),
//! `get_model_info` (:207-264), `ps2pp_detect` (:340-415) up to
//! the magic-init zone. The PS2++ magic init (TP3 RAM legs / the
//! magic knock via `ps2pp_cmd`), `ps2pp_set_smartscroll`,
//! `ps2pp_setup_protocol` (the `protocol_handler` override +
//! `ps2pp_process_byte`) and `ps2pp_set_model_properties` are the
//! fail-loud sentinel zone (docs/inventory/08-functional-
//! obligations.md) — reachable only when `get_model_info` matches
//! the detected model, which the pinned QEMU contract never
//! reaches (the E9 status byte yields model 0 → -ENXIO, probe8).

use super::super::BTN_MIDDLE;
use super::psmouse_base::{
    dev_of, push_evt, rec, set_keybit, set_str, PsmouseEvent, PSMOUSE_CMD_GETINFO,
    PSMOUSE_CMD_SETRES, PSMOUSE_CMD_SETSCALE11,
};
use crate::serio::libps2;
use crate::ChipOps;

/// `PS2PP_KIND_*` (logips2pp.c:18-21).
#[allow(dead_code)] // consumed by the sentinel-zone magic init
pub const PS2PP_KIND_WHEEL: u8 = 1;
#[allow(dead_code)]
pub const PS2PP_KIND_MX: u8 = 2;
#[allow(dead_code)]
pub const PS2PP_KIND_TP3: u8 = 3;
#[allow(dead_code)]
pub const PS2PP_KIND_TRACKMAN: u8 = 4;

/// `PS2PP_*` feature bits (logips2pp.c:24-29).
#[allow(dead_code)]
pub const PS2PP_WHEEL: u16 = 1 << 0;
#[allow(dead_code)]
pub const PS2PP_HWHEEL: u16 = 1 << 1;
#[allow(dead_code)]
pub const PS2PP_SIDE_BTN: u16 = 1 << 2;
#[allow(dead_code)]
pub const PS2PP_EXTRA_BTN: u16 = 1 << 3;
#[allow(dead_code)]
pub const PS2PP_TASK_BTN: u16 = 1 << 4;
#[allow(dead_code)]
pub const PS2PP_NAV_BTN: u16 = 1 << 5;

/// One `struct ps2pp_info` (:31-35).
struct Ps2ppInfo {
    model: u8,
    /// Consumed only by the sentinel-zone magic init (kind ==
    /// PS2PP_KIND_TP3 dispatch) and `ps2pp_set_model_properties`.
    #[allow(dead_code)]
    kind: u8,
    /// Consumed only by `ps2pp_set_model_properties` (sentinel
    /// zone).
    #[allow(dead_code)]
    features: u16,
}

/// `ps2pp_list[]` inside `get_model_info` (:209-256).
const PS2PP_LIST: &[Ps2ppInfo] = &[
    Ps2ppInfo {
        model: 1,
        kind: 0,
        features: 0,
    },
    Ps2ppInfo {
        model: 12,
        kind: 0,
        features: PS2PP_SIDE_BTN,
    },
    Ps2ppInfo {
        model: 13,
        kind: 0,
        features: 0,
    },
    Ps2ppInfo {
        model: 15,
        kind: PS2PP_KIND_MX,
        features: PS2PP_WHEEL
            | PS2PP_SIDE_BTN
            | PS2PP_TASK_BTN
            | PS2PP_EXTRA_BTN
            | PS2PP_NAV_BTN
            | PS2PP_HWHEEL,
    },
    Ps2ppInfo {
        model: 40,
        kind: 0,
        features: PS2PP_SIDE_BTN,
    },
    Ps2ppInfo {
        model: 41,
        kind: 0,
        features: PS2PP_SIDE_BTN,
    },
    Ps2ppInfo {
        model: 42,
        kind: 0,
        features: PS2PP_SIDE_BTN,
    },
    Ps2ppInfo {
        model: 43,
        kind: 0,
        features: PS2PP_SIDE_BTN,
    },
    Ps2ppInfo {
        model: 50,
        kind: 0,
        features: 0,
    },
    Ps2ppInfo {
        model: 51,
        kind: 0,
        features: 0,
    },
    Ps2ppInfo {
        model: 52,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_SIDE_BTN | PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 53,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 56,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_SIDE_BTN | PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 61,
        kind: PS2PP_KIND_MX,
        features: PS2PP_WHEEL | PS2PP_SIDE_BTN | PS2PP_TASK_BTN | PS2PP_EXTRA_BTN | PS2PP_NAV_BTN,
    },
    Ps2ppInfo {
        model: 66,
        kind: PS2PP_KIND_MX,
        features: PS2PP_WHEEL
            | PS2PP_SIDE_BTN
            | PS2PP_TASK_BTN
            | PS2PP_EXTRA_BTN
            | PS2PP_NAV_BTN
            | PS2PP_HWHEEL,
    },
    Ps2ppInfo {
        model: 72,
        kind: PS2PP_KIND_TRACKMAN,
        features: 0,
    },
    Ps2ppInfo {
        model: 73,
        kind: PS2PP_KIND_TRACKMAN,
        features: PS2PP_SIDE_BTN,
    },
    Ps2ppInfo {
        model: 75,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 76,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 79,
        kind: PS2PP_KIND_TRACKMAN,
        features: PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 80,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_SIDE_BTN | PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 81,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 83,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 85,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 86,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 87,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 88,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 96,
        kind: 0,
        features: 0,
    },
    Ps2ppInfo {
        model: 97,
        kind: PS2PP_KIND_TP3,
        features: PS2PP_WHEEL | PS2PP_HWHEEL,
    },
    Ps2ppInfo {
        model: 99,
        kind: PS2PP_KIND_WHEEL,
        features: PS2PP_WHEEL,
    },
    Ps2ppInfo {
        model: 100,
        kind: PS2PP_KIND_MX,
        features: PS2PP_WHEEL | PS2PP_SIDE_BTN | PS2PP_TASK_BTN | PS2PP_EXTRA_BTN | PS2PP_NAV_BTN,
    },
    Ps2ppInfo {
        model: 111,
        kind: PS2PP_KIND_MX,
        features: PS2PP_WHEEL | PS2PP_SIDE_BTN,
    },
    Ps2ppInfo {
        model: 112,
        kind: PS2PP_KIND_MX,
        features: PS2PP_WHEEL | PS2PP_SIDE_BTN | PS2PP_TASK_BTN | PS2PP_EXTRA_BTN | PS2PP_NAV_BTN,
    },
    Ps2ppInfo {
        model: 114,
        kind: PS2PP_KIND_MX,
        features: PS2PP_WHEEL | PS2PP_SIDE_BTN | PS2PP_TASK_BTN | PS2PP_EXTRA_BTN,
    },
];

/// `get_model_info` (:207-264).
fn get_model_info(model: u8) -> Option<&'static Ps2ppInfo> {
    PS2PP_LIST.iter().find(|m| model == m.model)
}

/// `ps2pp_detect` (:340-415). The command results are ignored by
/// C exactly as here (the model/buttons gate decides on the E9
/// report the pinned contract answers).
pub fn ps2pp_detect<O: ChipOps>(slot: usize, set_properties: bool) -> i32 {
    let dev = dev_of(slot);
    let mut param = [0u8; 4];
    // `param[0] = 0` (the SETRES send byte).
    param[0] = 0;
    let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRES);
    let _ = libps2::ps2_command::<O>(dev, None, PSMOUSE_CMD_SETSCALE11);
    let _ = libps2::ps2_command::<O>(dev, None, PSMOUSE_CMD_SETSCALE11);
    let _ = libps2::ps2_command::<O>(dev, None, PSMOUSE_CMD_SETSCALE11);
    param[1] = 0;
    let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_GETINFO);

    let model = ((param[0] >> 4) & 0x07) | (((param[0] as u32) << 3) & 0x78) as u8;
    let buttons = param[1];

    if model == 0 || buttons == 0 {
        return -6; // -ENXIO
    }

    if get_model_info(model).is_some() {
        // C runs the PS2++/TP3 magic init here (the TP3
        // RAM-unprotect/enable `0x30d1` legs, or the magic knock
        // `ps2pp_cmd(0x39)`/`ps2pp_cmd(0xDB)` + verification +
        // `ps2pp_set_smartscroll`) and sets `use_ps2pp`. Fail-
        // loud sentinel: tracked functional obligation (module
        // docs); the pinned contract never passes the gate with a
        // known model.
        unimplemented!("ps2pp PS2++/TP3 magic init is a tracked functional obligation — docs/inventory/08-functional-obligations.md")
    }

    // C: `psmouse_warn("Detected unknown Logitech mouse model %d")`.
    push_evt(PsmouseEvent::Ps2ppUnknownModel { model });

    if set_properties {
        let r = rec(slot);
        set_str(&mut r.vendor, &mut r.vendor_len, b"Logitech");
        r.model = model as u32;
        // `use_ps2pp` is necessarily false here (the known-model
        // arm diverges above): no `ps2pp_setup_protocol`, no
        // `ps2pp_set_model_properties`.
        if buttons >= 3 {
            set_keybit(slot, BTN_MIDDLE);
        }
    }

    // `return use_ps2pp ? 0 : -ENXIO;` (use_ps2pp false).
    -6 // -ENXIO
}
