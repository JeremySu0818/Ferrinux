//! `drivers/input/serio/libps2.c` — the PS/2 device command engine
//! (pinned v7.3.9).
//!
//! Leg map: `ps2_do_sendbyte` (:44-95), `ps2_sendbyte` (:111-124),
//! `__ps2_command` (:262-382), `ps2_command` (:404-411),
//! `ps2_drain` (:155-173), `ps2_is_keyboard_id` (:181-196),
//! `ps2_adjust_timeout` (:205-246), `ps2_handle_response`
//! (:500-514), `ps2_handle_ack` (:522-585), `ps2_cleanup`
//! (:591-604), `ps2_interrupt` (:620-645), `ps2_init` (:451-467).
//! `ps2_sliced_command` (:393-425) is RECORDED ABSENT — its only
//! consumers (logips2pp magic knock, thinking quirks, vmmouse)
//! sit behind detect legs that the pinned QEMU contract shows
//! failing before any sliced command (docs/evidence/
//! f11c-qemu-contract-20261219/), and no reachable boot-era path
//! issues one; a call attempt would hit the explicit unimplemented
//! sentinel rather than silently misbehave.
//!
//! # Locks and waiting
//!
//! The C `serio->lock` guards map to the `ChipOps::irq_save/
//! irq_restore` discipline (pause/continue pairs follow the C
//! `guard`/`scoped_guard`/`__releases`/`__acquires` legs exactly:
//! `ps2_sendbyte`'s whole-body guard, `__ps2_command`'s
//! acquire-entry/release-before-wait/re-acquire/
//! `out_reset_flags`-release, `ps2_do_sendbyte`'s
//! continue-write-wait-pause retry loop). `ps2dev->cmd_mutex` and
//! the `serio->ps2_cmd_mutex = &i8042_mutex` redirect are
//! single-task no-ops in this era (the command stream is strictly
//! sequential — recorded; the mutex STATE is the i8042 module's).
//! `wait_event_timeout` maps to the era's busy-poll loop
//! (`O::poll_wait` pacing, `O::jiffies` deadlines): the same
//! observable completion condition, the recorded scheduling
//! deviation (design §4).
//!
//! # Concurrency
//!
//! `Ps2Dev` instances live in the driver module statics (atkbd /
//! psmouse). The interrupt-path core mutates them only while IF=1
//! (never concurrently with a process-context `irq_save` critical
//! section); the wait loops re-read `flags` through
//! `read_volatile` (C: lockless condition reads under the
//! waitqueue), everything else follows the codebase `static mut`
//! kernel-global discipline.

use crate::ChipOps;

/// `PS2_CMD_*` encodings (`send<<12 | receive<<8 | byte`),
/// libps2.c:23-29.
pub const PS2_CMD_SETSCALE11: u32 = 0x00e6;
pub const PS2_CMD_SETRES: u32 = 0x10e8;
pub const PS2_CMD_EX_SETLEDS: u32 = 0x20eb;
pub const PS2_CMD_SETLEDS: u32 = 0x10ed;
pub const PS2_CMD_GETID: u32 = 0x02f2;
pub const PS2_CMD_SETREP: u32 = 0x10f3;
pub const PS2_CMD_RESET_BAT: u32 = 0x02ff;

/// `PS2_RET_*` (libps2.c:31-35).
pub const PS2_RET_BAT: u8 = 0xaa;
pub const PS2_RET_ID: u8 = 0x00;
pub const PS2_RET_ACK: u8 = 0xfa;
pub const PS2_RET_NAK: u8 = 0xfe;
pub const PS2_RET_ERR: u8 = 0xfc;

/// `PS2_FLAG_*` (libps2.c:37-42).
pub const PS2_FLAG_ACK: u32 = 1 << 0;
pub const PS2_FLAG_CMD: u32 = 1 << 1;
pub const PS2_FLAG_CMD1: u32 = 1 << 2;
pub const PS2_FLAG_WAITID: u32 = 1 << 3;
pub const PS2_FLAG_NAK: u32 = 1 << 4;
pub const PS2_FLAG_PASS_NOACK: u32 = 1 << 5;

/// `CONFIG_HZ` (pinned reference .config `CONFIG_HZ=1000`; the
/// workspace source is `rust/kernel/time/clocksource`) — with
/// HZ=1000 `msecs_to_jiffies(ms) == ms`.
pub const HZ: u64 = 1000;

/// `msecs_to_jiffies` (jiffies.h) at the pinned HZ=1000.
#[must_use]
pub const fn msecs_to_jiffies(ms: u64) -> u64 {
    ms * HZ / 1000
}

/// `struct ps2dev` minus the handlers (the handlers become the
/// driver-module closures at the `ps2_interrupt` call sites) and
/// the lock/waitqueue objects (era mapping above). `serio` is the
/// crate port index (`struct serio *` in C).
#[derive(Clone, Copy)]
pub struct Ps2Dev {
    pub flags: u32,
    pub cmdbuf: [u8; 8],
    pub cmdcnt: u8,
    pub nak: u8,
    pub serio_port: usize,
}

/// `ps2_init` (libps2.c:451-467): the zero-state (`flags`/`cmdcnt`
/// 0, `nak` 1 from a prior-command residue-free start — C leaves
/// `nak` untouched at kzalloc/zero-time: 0; the field is fully
/// command-local, and `serio_set_drvdata` maps to the bus drv-tag
/// set at `serio_open`), plus the port binding.
pub fn ps2_init(dev: &mut Ps2Dev, serio_port: usize) {
    dev.flags = 0;
    dev.cmdbuf = [0; 8];
    dev.cmdcnt = 0;
    dev.nak = 0;
    dev.serio_port = serio_port;
}

/// `ps2_is_keyboard_id` (libps2.c:181-196).
#[must_use]
pub const fn ps2_is_keyboard_id(id_byte: u8) -> bool {
    matches!(id_byte, 0xab | 0xac | 0x2b | 0x5d | 0x60 | 0x47)
}

/// One busy-poll `wait_event_timeout(wait, !(flags & mask),
/// timeout_jiffies)`: returns the remaining jiffies (>= 1) when
/// the condition became true, 0 on expiry (the C `___wait_event`
/// normalization). `flags` is read `read_volatile` — the loop
/// itself runs outside the pause windows, exactly where the ISR
/// may mutate the device (the waitqueue wake in C).
/// ISR-shared field accessors — the `flags`/`nak`/`cmdcnt`/
/// `cmdbuf` slots the interrupt-dispatch path (`ps2_interrupt` and
/// its handlers) mutates while IF=1, i.e. exactly across the
/// `serio_continue_rx` windows this module's process-context legs
/// open. A plain load through the `&mut Ps2Dev` reference would be
/// CACHED by the compiler against the ISR's memory writes (Rust's
/// exclusive-reference semantics legally assume no other writer —
/// the live-boot f11c trace showed every command failing with the
/// stale `nak = 1` classification while the wire bytes were all
/// present), so every access after a continue_rx window goes
/// through these volatile pairs. Plain stores BEFORE the windows
/// stay plain: a store must land in memory before the next
/// `read_volatile` observes it.
#[inline]
fn v_flags(dev: &mut Ps2Dev) -> u32 {
    // SAFETY: the field slot is the documented ISR-shared state
    // (module Concurrency note); single boot CPU, so the volatile
    // access itself never races an instruction-slice of the ISR.
    unsafe { core::ptr::read_volatile(core::ptr::from_ref(&dev.flags)) }
}

#[inline]
fn v_flags_set(dev: &mut Ps2Dev, bits: u32) {
    let v = v_flags(dev) | bits;
    // SAFETY: as the read.
    unsafe { core::ptr::write_volatile(core::ptr::from_mut(&mut dev.flags), v) }
}

#[inline]
fn v_flags_clr(dev: &mut Ps2Dev, bits: u32) {
    let v = v_flags(dev) & !bits;
    // SAFETY: as the read.
    unsafe { core::ptr::write_volatile(core::ptr::from_mut(&mut dev.flags), v) }
}

#[inline]
fn v_nak(dev: &mut Ps2Dev) -> u8 {
    // SAFETY: as v_flags.
    unsafe { core::ptr::read_volatile(core::ptr::from_ref(&dev.nak)) }
}

#[inline]
fn v_cmdcnt(dev: &mut Ps2Dev) -> u8 {
    // SAFETY: as v_flags.
    unsafe { core::ptr::read_volatile(core::ptr::from_ref(&dev.cmdcnt)) }
}

#[inline]
fn v_cmdbuf(dev: &mut Ps2Dev, i: usize) -> u8 {
    // SAFETY: as v_flags.
    unsafe { core::ptr::read_volatile(core::ptr::from_ref(&dev.cmdbuf[i])) }
}

fn wait_flag<O: ChipOps>(dev: &mut Ps2Dev, mask: u32, timeout_j: u64) -> u64 {
    if timeout_j == 0 {
        // wait_event_timeout(.., 0) still evaluates the condition
        // once (C) — then reports expiry.
        return if v_flags(dev) & mask == 0 { 1 } else { 0 };
    }
    let deadline = O::jiffies().wrapping_add(timeout_j);
    loop {
        if v_flags(dev) & mask == 0 {
            let now = O::jiffies();
            return if deadline > now { deadline - now } else { 1 };
        }
        if O::jiffies() >= deadline {
            return 0;
        }
        O::poll_wait();
    }
}

/// `ps2_do_sendbyte` (libps2.c:44-95). The caller HOLDS the pause
/// (port lock) and passes its token; the retry loop's
/// continue/pause legs keep the token current (on return the lock
/// is again held). Returns the C `error` (0 ok, -EAGAIN/-EPROTO/
/// -EIO from the `nak` classification, or the write error).
pub fn ps2_do_sendbyte<O: ChipOps>(
    dev: &mut Ps2Dev,
    byte: u8,
    timeout_ms: u64,
    max_attempts: u32,
    tok: &mut usize,
) -> i32 {
    let mut attempt: u32 = 0;
    let mut error: i32;
    loop {
        dev.nak = 1;
        v_flags_set(dev, PS2_FLAG_ACK);

        O::irq_restore(*tok); // serio_continue_rx

        // serio_write: the C port write op — the only serio
        // backend this era is the i8042 module (its kbd/aux write
        // fns take the i8042_lock internally, as in C).
        error = crate::serio::i8042::serio_write::<O>(dev.serio_port, byte);
        if error == 0 {
            wait_flag::<O>(dev, PS2_FLAG_ACK, msecs_to_jiffies(timeout_ms));
        }

        *tok = O::irq_save(); // serio_pause_rx

        // :68 `while (ps2dev->nak == PS2_RET_NAK && ++attempt <
        // max_attempts)`
        if v_nak(dev) == PS2_RET_NAK {
            attempt += 1;
            if attempt < max_attempts {
                continue;
            }
        }
        break;
    }

    v_flags_clr(dev, PS2_FLAG_ACK);

    if error == 0 {
        // :75-87: the nak classification.
        error = match v_nak(dev) {
            0 => 0,
            PS2_RET_NAK => -11, // -EAGAIN
            PS2_RET_ERR => -71, // -EPROTO
            _ => -5,            // -EIO
        };
    }
    error
}

/// `ps2_sendbyte` (libps2.c:111-124): the whole-body pause guard,
/// single attempt.
pub fn ps2_sendbyte<O: ChipOps>(dev: &mut Ps2Dev, byte: u8, timeout_ms: u64) -> i32 {
    let mut tok = O::irq_save();
    let rc = ps2_do_sendbyte::<O>(dev, byte, timeout_ms, 1, &mut tok);
    O::irq_restore(tok);
    rc
}

/// `ps2_adjust_timeout` (libps2.c:205-246). Callers hold the
/// pause (the C `scoped_guard(serio_pause_rx)` mutations are
/// bracketed at the `__ps2_command` call site).
fn ps2_adjust_timeout(dev: &mut Ps2Dev, command: u32, timeout_j: u64) -> u64 {
    let mut timeout = timeout_j;
    match command {
        PS2_CMD_RESET_BAT => {
            if timeout > msecs_to_jiffies(100) {
                timeout = msecs_to_jiffies(100);
            }
        }
        PS2_CMD_GETID => {
            // The cmdbuf bytes arrive via the ISR — volatile load
            // (the v_* note); one load feeds both legs, as C's two
            // plain re-reads see the same memory.
            let id_hi = v_cmdbuf(dev, 1);
            // :228-234: the single-byte "mouse-as-keyboard" leg.
            if id_hi == 0xaa {
                dev.flags = 0;
                timeout = 0;
            }
            // :239-244: not a keyboard behind the port — kill the
            // command NOW (this is the doomed atkbd-AUX
            // fast-fail, design §2.3).
            if !ps2_is_keyboard_id(id_hi) {
                dev.flags = 0;
                dev.cmdcnt = 0;
                timeout = 0;
            }
        }
        _ => {}
    }
    timeout
}

/// `__ps2_command` (libps2.c:262-382). `param` carries the send
/// parameters in and deposits the received response (C: the same
/// buffer both ways). The -EAGAIN normalization at the tail is
/// included.
pub fn ps2_command<O: ChipOps>(
    dev: &mut Ps2Dev,
    mut param: Option<&mut [u8]>,
    command: u32,
) -> Result<(), i32> {
    let send = ((command >> 12) & 0xf) as usize;
    let receive = ((command >> 8) & 0xf) as usize;
    if receive > dev.cmdbuf.len() {
        return Err(-22); // WARN_ON(receive > sizeof(cmdbuf)) leg
    }
    if send != 0 && param.is_none() {
        return Err(-22); // WARN_ON(send && !param) leg
    }
    // memcpy(send_param, param, send) (:279) — used for the param
    // sends (the buffer is not yet otherwise touched).
    let mut send_param = [0u8; 16];
    if let Some(p) = param.as_mut() {
        send_param[..send].copy_from_slice(&p[..send]);
    }

    let mut tok = O::irq_save(); // serio_pause_rx

    dev.cmdcnt = receive as u8;
    dev.flags = match command {
        PS2_CMD_GETID => PS2_FLAG_WAITID,
        PS2_CMD_SETLEDS | PS2_CMD_EX_SETLEDS | PS2_CMD_SETREP => PS2_FLAG_PASS_NOACK,
        _ => 0,
    };
    if receive != 0 {
        dev.flags |= PS2_FLAG_CMD | PS2_FLAG_CMD1;
        if let Some(p) = param.as_mut() {
            for (j, &b) in p.iter().enumerate().take(receive) {
                dev.cmdbuf[receive - 1 - j] = b;
            }
        }
    }

    let timeout = if command == PS2_CMD_RESET_BAT {
        1000
    } else {
        200
    };
    let rc = ps2_do_sendbyte::<O>(dev, (command & 0xff) as u8, timeout, 2, &mut tok);
    if rc != 0 {
        O::irq_restore(tok); // out_reset_flags: continue_rx
        return Err(if rc == -11 { -71 } else { rc }); // -EAGAIN -> -EPROTO
    }

    for &b in send_param[..send].iter() {
        let rc = ps2_do_sendbyte::<O>(dev, b, 200, 2, &mut tok);
        if rc != 0 {
            O::irq_restore(tok);
            return Err(if rc == -11 { -71 } else { rc });
        }
    }

    O::irq_restore(tok); // serio_continue_rx before the waits

    let mut timeout = msecs_to_jiffies(if command == PS2_CMD_RESET_BAT {
        4000
    } else {
        500
    });
    timeout = wait_flag::<O>(dev, PS2_FLAG_CMD1, timeout);

    if v_cmdcnt(dev) != 0 && (v_flags(dev) & PS2_FLAG_CMD1) == 0 {
        timeout = {
            // The C adjust leg re-takes the port lock for its
            // mutations; bracket identically.
            let tok2 = O::irq_save();
            let t = ps2_adjust_timeout(dev, command, timeout);
            O::irq_restore(tok2);
            t
        };
        wait_flag::<O>(dev, PS2_FLAG_CMD, timeout);
    }

    tok = O::irq_save(); // serio_pause_rx

    if let Some(p) = param.as_mut() {
        for (j, slot) in p.iter_mut().enumerate().take(receive) {
            *slot = v_cmdbuf(dev, receive - 1 - j);
        }
    }

    let cmdcnt = v_cmdcnt(dev);
    if cmdcnt != 0 && (command != PS2_CMD_RESET_BAT || cmdcnt != 1) {
        O::irq_restore(tok);
        dev.flags = 0;
        return Err(-71); // -EPROTO
    }

    // out_reset_flags:
    dev.flags = 0;
    O::irq_restore(tok);
    Ok(())
}

/// `ps2_command` (libps2.c:404-411): the `ps2_begin_/end_command`
/// mutex legs are the recorded single-task no-op (§ module docs).
pub fn ps2_command_lock<O: ChipOps>(
    dev: &mut Ps2Dev,
    param: Option<&mut [u8]>,
    command: u32,
) -> Result<(), i32> {
    ps2_command::<O>(dev, param, command)
}

/// `ps2_drain` (libps2.c:155-173): flags=CMD + cmdcnt=maxbytes
/// under the pause, then the CMD wait (C leaves the residue —
/// every later command re-initializes both).
pub fn ps2_drain<O: ChipOps>(dev: &mut Ps2Dev, maxbytes: usize, timeout_ms: u64) {
    let maxbytes = maxbytes.min(dev.cmdbuf.len());
    let tok = O::irq_save(); // scoped_guard(serio_pause_rx)
    dev.flags = PS2_FLAG_CMD;
    dev.cmdcnt = maxbytes as u8;
    O::irq_restore(tok);
    wait_flag::<O>(dev, PS2_FLAG_CMD, msecs_to_jiffies(timeout_ms));
}

/// `enum ps2_disposition` (libps2.h:24-29).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Disposition {
    Process,
    Ignore,
    Error,
}

/// `ps2_cleanup` (libps2.c:591-604): reset all flags except the
/// last-NAK flag; an outstanding ACK/CDM waiter sees `nak = 1`.
fn ps2_cleanup(dev: &mut Ps2Dev) {
    let old_flags = dev.flags;
    dev.flags &= PS2_FLAG_NAK;
    if old_flags & PS2_FLAG_ACK != 0 {
        dev.nak = 1;
    }
    // (old_flags & (ACK|CMD)) wake_up: the busy loops re-check.
    let _ = old_flags;
}

/// `ps2_handle_response` (libps2.c:500-514).
fn ps2_handle_response(dev: &mut Ps2Dev, data: u8) {
    if dev.cmdcnt != 0 {
        dev.cmdcnt -= 1;
        dev.cmdbuf[dev.cmdcnt as usize] = data;
    }
    if dev.flags & PS2_FLAG_CMD1 != 0 {
        dev.flags &= !PS2_FLAG_CMD1;
        // if (cmdcnt) wake_up — loops re-check.
    }
    if dev.cmdcnt == 0 {
        dev.flags &= !PS2_FLAG_CMD;
    }
}

/// `ps2_handle_ack` (libps2.c:522-585): the NAK/ERR classification
/// plus the WAITID workaround for mice not acknowledging GET ID
/// (bytes 0x00/0x03/0x04 accepted as ACKs while the command is
/// GET ID — the mouse-ID fast-completion leg pinned in design
/// §2.3). `recv` models the `PS2_FLAG_PASS_NOACK`
/// receive-handler leg.
fn ps2_handle_ack<R: FnMut(&mut Ps2Dev, u8)>(dev: &mut Ps2Dev, data: u8, recv: &mut R) {
    match data {
        PS2_RET_ACK => {
            dev.nak = 0;
        }
        PS2_RET_NAK => {
            dev.flags |= PS2_FLAG_NAK;
            dev.nak = PS2_RET_NAK;
        }
        PS2_RET_ERR => {
            if dev.flags & PS2_FLAG_NAK != 0 {
                dev.flags &= !PS2_FLAG_NAK;
                dev.nak = PS2_RET_ERR;
            } else {
                // fallthrough to the default leg
                ack_default(dev, data, recv);
                return;
            }
        }
        // :551-562: a mouse answering GETID with an ID byte in
        // the ACK phase (WAITID in flight) — the workaround
        // consumes it as the response. Non-WAITID IDs take the
        // `_` default leg (C's fall-through to default).
        0x00 | 0x03 | 0x04 if dev.flags & PS2_FLAG_WAITID != 0 => {
            dev.nak = 0;
        }
        _ => {
            ack_default(dev, data, recv);
            return;
        }
    }

    if dev.nak == 0 {
        dev.flags &= !PS2_FLAG_NAK;
    }
    dev.flags &= !PS2_FLAG_ACK;

    if dev.nak == 0 && data != PS2_RET_ACK {
        ps2_handle_response(dev, data);
    }
    // else wake_up — loops re-check.
}

/// The `ps2_handle_ack` default leg (:563-581): unexpected byte
/// during the ACK phase — optionally handed to the receive
/// handler (SETLEDS/SETREP/EX_SETLEDS), then the one-shot
/// workaround flags drop.
fn ack_default<R: FnMut(&mut Ps2Dev, u8)>(dev: &mut Ps2Dev, data: u8, recv: &mut R) {
    if dev.flags & PS2_FLAG_PASS_NOACK != 0 {
        recv(dev, data);
    }
    dev.flags &= !(PS2_FLAG_WAITID | PS2_FLAG_PASS_NOACK);
}

/// `ps2_interrupt` (libps2.c:620-645): the driver pre-receive
/// disposition, then the ACK-phase / CMD-phase / data-stream
/// dispatch. `pre`/`recv` are the driver-module handler bodies
/// (atkbd / psmouse).
pub fn ps2_interrupt<P, R>(dev: &mut Ps2Dev, data: u8, flags: u8, pre: &mut P, recv: &mut R)
where
    P: FnMut(&mut Ps2Dev, u8, u8) -> Disposition,
    R: FnMut(&mut Ps2Dev, u8),
{
    match pre(dev, data, flags) {
        Disposition::Error => ps2_cleanup(dev),
        Disposition::Ignore => {}
        Disposition::Process => {
            if dev.flags & PS2_FLAG_ACK != 0 {
                ps2_handle_ack(dev, data, recv);
            } else if dev.flags & PS2_FLAG_CMD != 0 {
                ps2_handle_response(dev, data);
            } else {
                recv(dev, data);
            }
        }
    }
}

/// `ps2_sliced_command` (libps2.c:420-443): `PS2_CMD_SETSCALE11`,
/// then the command's four 2-bit slices, MSB-first, through
/// `PS2_CMD_SETRES`. The `ps2_begin_/end_command` mutex legs are
/// the recorded single-task no-op (module docs); the C body calls
/// `__ps2_command` directly under that mutex, matching the
/// [`ps2_command`] binding used here.
pub fn ps2_sliced_command<O: ChipOps>(dev: &mut Ps2Dev, command: u8) -> i32 {
    if let Err(e) = ps2_command::<O>(dev, None, PS2_CMD_SETSCALE11) {
        return e;
    }
    let mut retval = 0i32;
    // `for (i = 6; i >= 0; i -= 2)`.
    let mut i = 6u32;
    loop {
        let d = (command >> i) & 3;
        if let Err(e) = ps2_command::<O>(dev, Some(&mut [d]), PS2_CMD_SETRES) {
            retval = e;
            break;
        }
        if i == 0 {
            break;
        }
        i -= 2;
    }
    retval
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_id_membership() {
        for id in [0xabu8, 0xac, 0x2b, 0x5d, 0x60, 0x47] {
            assert!(ps2_is_keyboard_id(id), "{id:02x}");
        }
        for id in [0x00u8, 0x03, 0x04, 0xff, 0xa5] {
            assert!(!ps2_is_keyboard_id(id), "{id:02x}");
        }
    }

    #[test]
    fn handle_ack_waitid_workaround() {
        // GETID in flight (WAITID): a mouse answering 00 in the
        // ACK phase completes as nak=0 AND feeds the response
        // (cmdcnt 2 -> 1, cmdbuf[1] = 00) — the exact state the
        // doomed atkbd-AUX adjust then fast-fails on.
        let mut dev = Ps2Dev {
            flags: PS2_FLAG_ACK | PS2_FLAG_WAITID | PS2_FLAG_CMD | PS2_FLAG_CMD1,
            cmdbuf: [0xa5; 8],
            cmdcnt: 2,
            nak: 1,
            serio_port: 0,
        };
        ps2_handle_ack(&mut dev, 0x00, &mut |_, _| panic!("no recv expected"));
        assert_eq!(dev.nak, 0);
        assert_eq!(dev.cmdcnt, 1);
        assert_eq!(dev.cmdbuf[1], 0x00);
        assert_eq!(dev.flags & PS2_FLAG_ACK, 0);
        assert_eq!(dev.flags & PS2_FLAG_CMD1, 0); // first byte arrived

        // Adjust then zeroes flags+cmdcnt (timeout 0):
        let t = ps2_adjust_timeout(&mut dev, PS2_CMD_GETID, 500);
        assert_eq!(t, 0);
        assert_eq!(dev.cmdcnt, 0);
        assert_eq!(dev.flags, 0);
    }

    #[test]
    fn handle_ack_err_needs_prior_nak() {
        let mut dev = Ps2Dev {
            flags: PS2_FLAG_ACK,
            cmdbuf: [0; 8],
            cmdcnt: 0,
            nak: 1,
            serio_port: 0,
        };
        // FC without a prior NAK: default leg (flags drop).
        ps2_handle_ack(&mut dev, PS2_RET_ERR, &mut |_, _| {});
        assert_eq!(dev.flags & PS2_FLAG_ACK, PS2_FLAG_ACK); // still waiting
                                                            // With the NAK flag: FC is accepted.
        dev.flags = PS2_FLAG_ACK | PS2_FLAG_NAK;
        ps2_handle_ack(&mut dev, PS2_RET_ERR, &mut |_, _| {});
        assert_eq!(dev.nak, PS2_RET_ERR);
        assert_eq!(dev.flags & (PS2_FLAG_ACK | PS2_FLAG_NAK), 0);
    }

    #[test]
    fn handle_response_flow() {
        let mut dev = Ps2Dev {
            flags: PS2_FLAG_CMD | PS2_FLAG_CMD1,
            cmdbuf: [0; 8],
            cmdcnt: 3,
            nak: 0,
            serio_port: 0,
        };
        ps2_handle_response(&mut dev, 0xfa);
        assert_eq!(dev.cmdcnt, 2);
        assert_eq!(dev.cmdbuf[2], 0xfa);
        assert_eq!(dev.flags & PS2_FLAG_CMD1, 0);
        ps2_handle_response(&mut dev, 0x00);
        ps2_handle_response(&mut dev, 0x64);
        assert_eq!(dev.cmdcnt, 0);
        assert_eq!(dev.flags & PS2_FLAG_CMD, 0);
        assert_eq!(&dev.cmdbuf[..3], &[0x64, 0x00, 0xfa]);
    }

    #[test]
    fn cleanup_keeps_nak_flag() {
        let mut dev = Ps2Dev {
            flags: PS2_FLAG_ACK | PS2_FLAG_NAK | PS2_FLAG_CMD,
            cmdbuf: [0; 8],
            cmdcnt: 1,
            nak: 0,
            serio_port: 0,
        };
        ps2_cleanup(&mut dev);
        assert_eq!(dev.flags, PS2_FLAG_NAK);
        assert_eq!(dev.nak, 1); // ACK was outstanding
    }
}
