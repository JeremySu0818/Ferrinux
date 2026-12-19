//! `drivers/input/mouse/alps.c` — the ALPS touchpad detector
//! (pinned v7.3.9).
//!
//! Leg map: the protocol ids (alps.c:14-23), the flag bits
//! (:94-105), `alps_model_data[]` (:107-134), the fallback
//! protocol records (:140-163), `alps_rpt_cmd` (:221-243, a
//! `psmouse-base.c` helper of the same shape — see the pinned
//! file), `alps_match_table` (:2853-2867), `alps_exit_command_
//! mode` (:1827-1830), `alps_is_cs19_trackpoint` (:2869-2884),
//! `alps_identify` (:2886-2958), `alps_detect` (:3177-3233).
//!
//! The deep init zone — `alps_set_protocol` (per-protocol nibble
//! command tables, hw_init/process_packet wiring, the V7/V8
//! touchstick SMBus probes), `alps_init` and the SS4 v2/v3
//! machinery — is the fail-loud sentinel
//! (docs/inventory/08-functional-obligations.md).
//!
//! # Pinned contract
//!
//! The ladder reaches ALPS after the RESET_DIS preamble
//! (psmouse-base.c:1139). `alps_identify` runs the E6 report
//! command pair first; on the QEMU mouse the E6 report's rate
//! byte is not 10/100 (the thinking-probe ladder left rate 20 —
//! probe8/probe9 analysis, design §2.4), so the gate exits
//! -EINVAL before the E7/EC reports. Both orders are fully
//! implemented — the observable outcome (ALPS absent) is the
//! same.

use super::psmouse_base::{
    dev_of, psmouse_reset, push_evt, rec, set_str, PsmouseEvent, PSMOUSE_CMD_GETINFO,
    PSMOUSE_CMD_RESET_WRAP, PSMOUSE_CMD_SETRES, PSMOUSE_CMD_SETSCALE11, PSMOUSE_CMD_SETSCALE21,
    PSMOUSE_CMD_SETSTREAM,
};
use super::trackpoint::{make_ps2_cmd, TP_READ_ID, TP_VARIANT_ALPS};
use crate::serio::libps2;
use crate::ChipOps;

/// `ALPS_PROTO_*` (alps.h:14-23).
pub const ALPS_PROTO_V1: u32 = 0x100;
pub const ALPS_PROTO_V2: u32 = 0x200;
pub const ALPS_PROTO_V3: u32 = 0x300;
pub const ALPS_PROTO_V3_RUSHMORE: u32 = 0x310;
pub const ALPS_PROTO_V4: u32 = 0x400;
pub const ALPS_PROTO_V5: u32 = 0x500;
pub const ALPS_PROTO_V6: u32 = 0x600;
pub const ALPS_PROTO_V7: u32 = 0x700;
pub const ALPS_PROTO_V8: u32 = 0x800;
pub const ALPS_PROTO_V9: u32 = 0x900;

/// Protocol flags (alps.c:94-105 + :85-92 window).
pub const ALPS_DUALPOINT: u32 = 0x02;
#[allow(dead_code)] // consumed by the sentinel-zone protocol setup
pub const ALPS_PASS: u32 = 0x04;
#[allow(dead_code)]
pub const ALPS_WHEEL: u32 = 0x08;
#[allow(dead_code)]
pub const ALPS_FW_BK_1: u32 = 0x10;
#[allow(dead_code)]
pub const ALPS_FW_BK_2: u32 = 0x20;
#[allow(dead_code)]
pub const ALPS_FOUR_BUTTONS: u32 = 0x40;
#[allow(dead_code)]
pub const ALPS_PS2_INTERLEAVED: u32 = 0x80;
#[allow(dead_code)]
pub const ALPS_STICK_BITS: u32 = 0x100;
#[allow(dead_code)]
pub const ALPS_BUTTONPAD: u32 = 0x200;
#[allow(dead_code)]
pub const ALPS_DUALPOINT_WITH_PRESSURE: u32 = 0x400;

/// `struct alps_protocol_info` (alps.h) — the DETECT-reachable
/// fields (`proto` feeds `psmouse->model`, `flags` the
/// DualPoint/GlidePoint name; `enter`/`exit` belong to the
/// sentinel-zone command mode).
pub struct AlpsProtocol {
    pub proto: u32,
    pub flags: u32,
}

/// One `alps_model_data[]` row (:107-134) — signature + protocol.
struct AlpsModelInfo {
    signature: [u8; 3],
    protocol: AlpsProtocol,
}

/// `alps_model_data[]` (the 22 pinned rows).
const ALPS_MODEL_DATA: &[AlpsModelInfo] = &[
    AlpsModelInfo {
        signature: [0x20, 0x02, 0x0e],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_PASS | ALPS_DUALPOINT,
        },
    },
    AlpsModelInfo {
        signature: [0x22, 0x02, 0x0a],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_PASS | ALPS_DUALPOINT,
        },
    },
    AlpsModelInfo {
        signature: [0x22, 0x02, 0x14],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_PASS | ALPS_DUALPOINT,
        },
    },
    AlpsModelInfo {
        signature: [0x32, 0x02, 0x14],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_PASS | ALPS_DUALPOINT,
        },
    },
    AlpsModelInfo {
        signature: [0x33, 0x02, 0x0a],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V1,
            flags: 0,
        },
    },
    AlpsModelInfo {
        signature: [0x52, 0x01, 0x14],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_PASS | ALPS_DUALPOINT | ALPS_PS2_INTERLEAVED,
        },
    },
    AlpsModelInfo {
        signature: [0x53, 0x02, 0x0a],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: 0,
        },
    },
    AlpsModelInfo {
        signature: [0x53, 0x02, 0x14],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: 0,
        },
    },
    AlpsModelInfo {
        signature: [0x60, 0x03, 0xc8],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: 0,
        },
    },
    AlpsModelInfo {
        signature: [0x62, 0x02, 0x14],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_PASS | ALPS_DUALPOINT | ALPS_PS2_INTERLEAVED,
        },
    },
    AlpsModelInfo {
        signature: [0x63, 0x02, 0x0a],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: 0,
        },
    },
    AlpsModelInfo {
        signature: [0x63, 0x02, 0x14],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: 0,
        },
    },
    AlpsModelInfo {
        signature: [0x63, 0x02, 0x28],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_FW_BK_2,
        },
    },
    AlpsModelInfo {
        signature: [0x63, 0x02, 0x3c],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_WHEEL,
        },
    },
    AlpsModelInfo {
        signature: [0x63, 0x02, 0x50],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_FW_BK_1,
        },
    },
    AlpsModelInfo {
        signature: [0x63, 0x02, 0x64],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: 0,
        },
    },
    AlpsModelInfo {
        signature: [0x63, 0x03, 0xc8],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_PASS | ALPS_DUALPOINT,
        },
    },
    AlpsModelInfo {
        signature: [0x73, 0x00, 0x0a],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_DUALPOINT,
        },
    },
    AlpsModelInfo {
        signature: [0x73, 0x00, 0x14],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V6,
            flags: ALPS_DUALPOINT,
        },
    },
    AlpsModelInfo {
        signature: [0x73, 0x02, 0x0a],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: 0,
        },
    },
    AlpsModelInfo {
        signature: [0x73, 0x02, 0x14],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_FW_BK_2,
        },
    },
    AlpsModelInfo {
        signature: [0x73, 0x02, 0x50],
        protocol: AlpsProtocol {
            proto: ALPS_PROTO_V2,
            flags: ALPS_FOUR_BUTTONS,
        },
    },
];

/// `alps_v3_protocol_data` (alps.c:140-143).
const ALPS_V3_PROTOCOL: AlpsProtocol = AlpsProtocol {
    proto: ALPS_PROTO_V3,
    flags: ALPS_DUALPOINT | ALPS_DUALPOINT_WITH_PRESSURE,
};
/// `alps_v3_rushmore_data` (:144-147).
const ALPS_V3_RUSHMORE_PROTOCOL: AlpsProtocol = AlpsProtocol {
    proto: ALPS_PROTO_V3_RUSHMORE,
    flags: ALPS_DUALPOINT | ALPS_DUALPOINT_WITH_PRESSURE,
};
/// `alps_v4_protocol_data` (:148-151).
const ALPS_V4_PROTOCOL: AlpsProtocol = AlpsProtocol {
    proto: ALPS_PROTO_V4,
    flags: 0,
};
/// `alps_v5_protocol_data` (:152-155).
const ALPS_V5_PROTOCOL: AlpsProtocol = AlpsProtocol {
    proto: ALPS_PROTO_V5,
    flags: 0,
};
/// `alps_v7_protocol_data` (:156-159).
const ALPS_V7_PROTOCOL: AlpsProtocol = AlpsProtocol {
    proto: ALPS_PROTO_V7,
    flags: ALPS_DUALPOINT | ALPS_DUALPOINT_WITH_PRESSURE,
};
/// `alps_v8_protocol_data` (:160-163).
const ALPS_V8_PROTOCOL: AlpsProtocol = AlpsProtocol {
    proto: ALPS_PROTO_V8,
    flags: 0,
};

/// `alps_match_table` (alps.c:2853-2867): e7-signature match.
fn alps_match_table(e7: &[u8; 3]) -> Option<&'static AlpsProtocol> {
    ALPS_MODEL_DATA
        .iter()
        .find(|m| m.signature == *e7)
        .map(|m| &m.protocol)
}

/// `alps_rpt_cmd` (alps.c:221-243): init command (1 send), then
/// the repeated command three times (short-circuit), then the
/// GETINFO report read over the 0xFF-filled buffer.
fn alps_rpt_cmd<O: ChipOps>(
    slot: usize,
    init_command: u32,
    repeated_command: u32,
    param: &mut [u8; 3],
) -> i32 {
    param[0] = 0;
    if init_command != 0
        && libps2::ps2_command::<O>(dev_of(slot), Some(&mut param[..1]), init_command).is_err()
    {
        return -5; // -EIO
    }
    for _ in 0..3 {
        if libps2::ps2_command::<O>(dev_of(slot), None, repeated_command).is_err() {
            return -5; // -EIO
        }
    }
    param[0] = 0xff;
    param[1] = 0xff;
    param[2] = 0xff;
    if libps2::ps2_command::<O>(dev_of(slot), Some(param), PSMOUSE_CMD_GETINFO).is_err() {
        return -5; // -EIO
    }
    0
}

/// `alps_exit_command_mode` (alps.c:1827-1830): SETSTREAM.
fn alps_exit_command_mode<O: ChipOps>(slot: usize) -> i32 {
    match libps2::ps2_command::<O>(dev_of(slot), None, PSMOUSE_CMD_SETSTREAM) {
        Ok(()) => 0,
        Err(e) => e,
    }
}

/// `alps_identify` (alps.c:2886-2958). `with_priv` selects the
/// C `priv != NULL` leg: the saved e7/ec device-id state and
/// `alps_set_protocol` — the latter is the sentinel, so a MATCH
/// with `with_priv` diverges (the deep ALPS protocol setup is a
/// tracked obligation); the pinned contract never matches at all.
fn alps_identify<O: ChipOps>(slot: usize, with_priv: bool) -> Result<&'static AlpsProtocol, i32> {
    let mut e6 = [0u8; 3];
    let mut e7 = [0u8; 3];
    let mut ec = [0u8; 3];

    // E6 report first: ALPS answers 0,0,10 or 0,0,100 with no
    // buttons pressed (bits 0-2 of byte 0 when pressed).
    if alps_rpt_cmd::<O>(slot, PSMOUSE_CMD_SETRES, PSMOUSE_CMD_SETSCALE11, &mut e6) != 0 {
        return Err(-5); // -EIO
    }
    if (e6[0] & 0xf8) != 0 || e6[1] != 0 || (e6[2] != 10 && e6[2] != 100) {
        return Err(-22); // -EINVAL
    }

    // The E7 and EC reports uniquely identify most ALPS pads.
    if alps_rpt_cmd::<O>(slot, PSMOUSE_CMD_SETRES, PSMOUSE_CMD_SETSCALE21, &mut e7) != 0
        || alps_rpt_cmd::<O>(slot, PSMOUSE_CMD_SETRES, PSMOUSE_CMD_RESET_WRAP, &mut ec) != 0
        || alps_exit_command_mode::<O>(slot) != 0
    {
        return Err(-5); // -EIO
    }

    let protocol: &'static AlpsProtocol = match alps_match_table(&e7) {
        Some(p) => p,
        None => {
            // The hardcoded fallbacks (:2917-2946).
            if e7[0] == 0x73 && e7[1] == 0x02 && e7[2] == 0x64 && ec[2] == 0x8a {
                &ALPS_V4_PROTOCOL
            } else if e7[0] == 0x73
                && e7[1] == 0x03
                && e7[2] == 0x50
                && ec[0] == 0x73
                && (ec[1] == 0x01 || ec[1] == 0x02)
            {
                &ALPS_V5_PROTOCOL
            } else if ec[0] == 0x88 && ((ec[1] & 0xf0 == 0xb0) || (ec[1] & 0xf0 == 0xc0)) {
                &ALPS_V7_PROTOCOL
            } else if ec[0] == 0x88 && ec[1] == 0x08 {
                &ALPS_V3_RUSHMORE_PROTOCOL
            } else if ec[0] == 0x88 && ec[1] == 0x07 && (0x90..=0x9d).contains(&ec[2]) {
                &ALPS_V3_PROTOCOL
            } else if e7[0] == 0x73 && e7[1] == 0x03 && (e7[2] == 0x14 || e7[2] == 0x28) {
                &ALPS_V8_PROTOCOL
            } else if e7[0] == 0x73 && e7[1] == 0x03 && e7[2] == 0xc8 {
                // `psmouse_warn "Unsupported ALPS V9 touchpad:
                // E7=%3ph, EC=%3ph"` then -EINVAL.
                push_evt(PsmouseEvent::AlpsUnsupportedV9 {
                    e7: [e7[0], e7[1], e7[2]],
                    ec: [ec[0], ec[1], ec[2]],
                });
                return Err(-22); // -EINVAL
            } else {
                // `psmouse_dbg "Likely not an ALPS touchpad"`
                // (console-silent) then -EINVAL.
                return Err(-22); // -EINVAL
            }
        }
    };

    if with_priv {
        // C: `memcpy(priv->dev_id, e7, 3); memcpy(priv->fw_ver,
        // ec, 3); alps_set_protocol(psmouse, priv, protocol)` —
        // the per-protocol command tables, hw_init dispatch and
        // the V7/V8 touchstick probes. Fail-loud sentinel (the
        // reports above are the tracked data):
        let _ = protocol;
        unimplemented!("alps_set_protocol (per-protocol nibble tables, hw_init, SS4 setup) is a tracked functional obligation — docs/inventory/08-functional-obligations.md")
    }

    Ok(protocol)
}

/// `alps_init` (alps.c:2960+): `alps_identify(psmouse, priv)`,
/// the protocol hw_init sequence, ABS setup and the passthrough
/// port registration. Fail-loud sentinel zone (module docs).
pub fn alps_init<O: ChipOps>(_slot: usize) -> i32 {
    unimplemented!("alps_init (identify-with-priv + hw_init + ABS setup) is a tracked functional obligation — docs/inventory/08-functional-obligations.md")
}

/// `alps_is_cs19_trackpoint` (alps.c:2869-2884): the 2-response
/// `TP_READ_ID` read; ALPS-variant with firmware 0x20-0x2f.
fn alps_is_cs19_trackpoint<O: ChipOps>(slot: usize) -> bool {
    let mut param = [0u8; 2];
    if libps2::ps2_command::<O>(
        dev_of(slot),
        Some(&mut param),
        make_ps2_cmd(0, 2, TP_READ_ID),
    )
    .is_err()
    {
        return false;
    }
    param[0] == TP_VARIANT_ALPS && (param[1] & 0xf0) == 0x20
}

/// `alps_detect` (alps.c:3177-3233). The `kzalloc(priv)` is
/// structurally infallible in the static-slot model (recorded).
pub fn alps_detect<O: ChipOps>(slot: usize, set_properties: bool) -> i32 {
    // First pass — `alps_identify(psmouse, NULL)`; C returns the
    // error verbatim (-EIO command failure or -EINVAL gate/match).
    if let Err(e) = alps_identify::<O>(slot, false) {
        return e;
    }

    // ALPS CS19 trackpoint-only devices: -EINVAL, let
    // trackpoint.c drive.
    if alps_is_cs19_trackpoint::<O>(slot) {
        return -22; // -EINVAL
    }

    // Full reset ("make sure it is fully operational").
    psmouse_reset::<O>(slot);

    // Second pass — identify WITH priv (the C `priv` carries the
    // dev_id/fw_ver + protocol setup; a match diverges at the
    // set-protocol sentinel).
    let protocol = match alps_identify::<O>(slot, true) {
        Ok(p) => p,
        Err(e) => return e,
    };

    if set_properties {
        let r = rec(slot);
        set_str(&mut r.vendor, &mut r.vendor_len, b"ALPS");
        if protocol.flags & ALPS_DUALPOINT != 0 {
            set_str(&mut r.name, &mut r.name_len, b"DualPoint TouchPad");
        } else {
            set_str(&mut r.name, &mut r.name_len, b"GlidePoint");
        }
        // `psmouse->model = priv->proto_version` (the
        // `alps_protocol_info.proto` value).
        r.model = protocol.proto;
    }

    0
}
