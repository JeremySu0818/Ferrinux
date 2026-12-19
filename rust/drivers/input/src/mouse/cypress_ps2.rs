//! `drivers/input/mouse/cypress_ps2.c` — the Cypress trackpad
//! detector (pinned v7.3.9).
//!
//! Leg map: `cypress_ps2_sendbyte` (:40-57), `cypress_ps2_ext_cmd`
//! (:59-92), `cypress_verify_cmd_state` (:94-122),
//! `cypress_send_ext_cmd` (:124-157), `cypress_detect` (:159-176);
//! the command encoding macros live in `cypress_ps2.h:7-33`.
//! `cypress_init` (:494+) is the fail-loud sentinel zone
//! (docs/inventory/08-functional-obligations.md).
//!
//! # Pinned contract
//!
//! `cypress_detect` sends `READ_CYPRESS_ID` = ENCODE_CMD(0,0,0,0):
//! four `0xE8 0x0` nibble slices, then `0xE9` with 3 receives —
//! one iteration (verify is auto-true for this command); the QEMU
//! response carries no 0x33 0xCC signature → -ENODEV (probe8).

use super::psmouse_base::{dev_of, rec, set_str, PSMOUSE_CMD_GETINFO, PSMOUSE_CMD_SETRES};
use crate::serio::libps2;
use crate::ChipOps;

/// `CMD_BITS_MASK` / `COMPOSIT` / `ENCODE_CMD` (cypress_ps2.h:6-11).
pub const fn encode_cmd(aa: u8, bb: u8, cc: u8, dd: u8) -> u8 {
    ((aa & 0x03) << 6) | ((bb & 0x03) << 4) | ((cc & 0x03) << 2) | (dd & 0x03)
}

/// `CYTP_CMD_READ_CYPRESS_ID` (cypress_ps2.h:17).
pub const CYTP_CMD_READ_CYPRESS_ID: u8 = encode_cmd(0, 0, 0, 0);
/// `CYTP_CMD_READ_TP_METRICS` (cypress_ps2.h:18).
pub const CYTP_CMD_READ_TP_METRICS: u8 = encode_cmd(0, 0, 0, 1);
/// `CYTP_CMD_STANDARD_MODE` (cypress_ps2.h:15).
pub const CYTP_CMD_STANDARD_MODE: u8 = encode_cmd(0, 2, 0, 0);

/// `CYTP_PS2_CMD_TRIES` / `CYTP_CMD_TIMEOUT` (cypress_ps2.h:67,
/// :71).
const CYTP_PS2_CMD_TRIES: i32 = 3;
const CYTP_CMD_TIMEOUT: u64 = 200;

/// `DFLT_RESP_BITS_VALID` / `DFLT_RESP_BIT_MODE` /
/// `DFLT_RESP_STREAM_MODE` (cypress_ps2.h:99-105).
const DFLT_RESP_BITS_VALID: u8 = 0x88;
const DFLT_RESP_BIT_MODE: u8 = 0x40;
const DFLT_RESP_STREAM_MODE: u8 = 0x00;

/// `cytp_rate` / `cytp_resolution` (cypress_ps2.c:35-36).
const CYTP_RATE: [u8; 6] = [10, 20, 40, 60, 100, 200];
const CYTP_RESOLUTION: [u8; 4] = [0x00, 0x01, 0x02, 0x03];

/// `cypress_ps2_sendbyte` (cypress_ps2.c:40-57): `ps2_sendbyte`
/// with `CYTP_CMD_TIMEOUT`; the -EAGAIN retries live in the
/// callers (the dbg legs are console-silent).
fn cypress_ps2_sendbyte<O: ChipOps>(slot: usize, cmd: u8) -> i32 {
    let dev = dev_of(slot);
    libps2::ps2_sendbyte::<O>(dev, cmd, CYTP_CMD_TIMEOUT)
}

/// `cypress_ps2_ext_cmd` (cypress_ps2.c:59-92): prefix+nibble
/// sendbyte pair with the documented recovery/retry legs, up to
/// `CYTP_PS2_CMD_TRIES` iterations (the mutex legs are the
/// recorded single-task no-op).
fn cypress_ps2_ext_cmd<O: ChipOps>(slot: usize, prefix: u8, nibble: u8) -> i32 {
    let mut tries = CYTP_PS2_CMD_TRIES;
    let mut rc: i32;
    loop {
        rc = cypress_ps2_sendbyte::<O>(slot, prefix);
        if rc == -11 {
            // -EAGAIN: recovery to the ready state.
            rc = cypress_ps2_sendbyte::<O>(slot, 0x00);
            if rc == -11 {
                rc = cypress_ps2_sendbyte::<O>(slot, 0x0a);
            }
        }
        if rc == 0 {
            rc = cypress_ps2_sendbyte::<O>(slot, nibble);
            if rc == -11 {
                rc = cypress_ps2_sendbyte::<O>(slot, nibble);
            }
            if rc == 0 {
                break;
            }
        }
        tries -= 1;
        if tries <= 0 {
            break;
        }
    }
    rc
}

/// `cypress_verify_cmd_state` (cypress_ps2.c:94-122).
fn cypress_verify_cmd_state(cmd: u8, param: &[u8]) -> bool {
    if cmd == CYTP_CMD_READ_CYPRESS_ID
        || cmd == CYTP_CMD_STANDARD_MODE
        || cmd == CYTP_CMD_READ_TP_METRICS
    {
        return true; // callers do the further checking
    }
    if (!param[0] & DFLT_RESP_BITS_VALID) == DFLT_RESP_BITS_VALID
        && (param[0] & DFLT_RESP_BIT_MODE) == DFLT_RESP_STREAM_MODE
    {
        let resolution_match = CYTP_RESOLUTION.iter().any(|&r| r == param[1]);
        let rate_match = CYTP_RATE.iter().any(|&r| r == param[2]);
        if resolution_match && rate_match {
            return true;
        }
    }
    false
}

/// `cypress_send_ext_cmd` (cypress_ps2.c:124-157): four nibble
/// slices DD, CC, BB, AA through `0xE8`, then the GETINFO-style
/// response read, up to `CYTP_PS2_CMD_TRIES` iterations.
fn cypress_send_ext_cmd<O: ChipOps>(slot: usize, cmd: u8, param: &mut [u8]) -> i32 {
    let cmd_prefix = (PSMOUSE_CMD_SETRES & 0xff) as u8; // 0xe8
    let resp_size = if cmd == CYTP_CMD_READ_TP_METRICS {
        8
    } else {
        3
    };
    let ps2_cmd = (PSMOUSE_CMD_GETINFO & 0xff) | ((resp_size as u32) << 8);
    let mut tries = CYTP_PS2_CMD_TRIES;
    let mut error: i32;
    loop {
        let _ = cypress_ps2_ext_cmd::<O>(slot, cmd_prefix, cmd & 0x03); // DD
        let _ = cypress_ps2_ext_cmd::<O>(slot, cmd_prefix, (cmd >> 2) & 0x03); // CC
        let _ = cypress_ps2_ext_cmd::<O>(slot, cmd_prefix, (cmd >> 4) & 0x03); // BB
        let _ = cypress_ps2_ext_cmd::<O>(slot, cmd_prefix, (cmd >> 6) & 0x03); // AA
        error = match libps2::ps2_command::<O>(dev_of(slot), Some(param), ps2_cmd) {
            Ok(()) => 0,
            Err(e) => e,
        };
        if error == 0 && cypress_verify_cmd_state(cmd, param) {
            return 0;
        }
        tries -= 1;
        if tries <= 0 {
            break;
        }
    }
    -5 // -EIO
}

/// `cypress_detect` (cypress_ps2.c:159-176).
pub fn cypress_detect<O: ChipOps>(slot: usize, set_properties: bool) -> i32 {
    let mut param = [0u8; 3];
    if cypress_send_ext_cmd::<O>(slot, CYTP_CMD_READ_CYPRESS_ID, &mut param) != 0 {
        return -19; // -ENODEV
    }
    // Cypress Trackpad signature bytes: 0x33 0xCC.
    if param[0] != 0x33 || param[1] != 0xCC {
        return -19; // -ENODEV
    }
    if set_properties {
        let r = rec(slot);
        set_str(&mut r.vendor, &mut r.vendor_len, b"Cypress");
        set_str(&mut r.name, &mut r.name_len, b"Trackpad");
    }
    0
}

/// `cypress_init` (cypress_ps2.c:494+): firmware-id read, mode
/// selection, ABS setup. Fail-loud sentinel zone (the pinned
/// contract never passes `cypress_detect`).
pub fn cypress_init<O: ChipOps>(_slot: usize) -> i32 {
    unimplemented!("cypress_init (fw-id/mode/ABS setup) is a tracked functional obligation — docs/inventory/08-functional-obligations.md")
}
