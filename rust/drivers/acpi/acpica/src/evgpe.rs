//! The GPE block/register/event model + runtime legs —
//! `drivers/acpi/acpica/evgpe.c` (enable/disable, references,
//! enable-mask, detect), `evgpeblk.c` (create, info blocks, install,
//! initialize-block) and `hwgpe.c` (low-level register access),
//! pinned v7.3.9.
//!
//! The xrupt grouping (`acpi_gpe_xrupt_info` list) collapses to a
//! single interrupt level in this era: both FADT blocks are created
//! with `interrupt_number = FADT.sci_interrupt`, so the block list
//! IS the walk order of every consumer (install, walk, detect).
//! Recorded model simplification — never a second-level walk here.

use crate::hw::{self, AcpiIo};
use crate::{AResult, AStatus};

/// `ACPI_GPE_REGISTER_WIDTH` (actypes.h:370).
pub const ACPI_GPE_REGISTER_WIDTH: usize = 8;

/* GPE flags (actypes.h:776-790) */
pub const ACPI_GPE_DISPATCH_NONE: u8 = 0x00;
pub const ACPI_GPE_DISPATCH_METHOD: u8 = 0x01;
pub const ACPI_GPE_DISPATCH_HANDLER: u8 = 0x02;
pub const ACPI_GPE_DISPATCH_NOTIFY: u8 = 0x03;
pub const ACPI_GPE_DISPATCH_RAW_HANDLER: u8 = 0x04;
pub const ACPI_GPE_DISPATCH_MASK: u8 = 0x07;
pub const ACPI_GPE_LEVEL_TRIGGERED: u8 = 0x08;
pub const ACPI_GPE_EDGE_TRIGGERED: u8 = 0x00;
pub const ACPI_GPE_XRUPT_TYPE_MASK: u8 = 0x08;
pub const ACPI_GPE_CAN_WAKE: u8 = 0x10;
pub const ACPI_GPE_AUTO_ENABLED: u8 = 0x20;
pub const ACPI_GPE_INITIALIZED: u8 = 0x40;

pub const fn gpe_dispatch_type(flags: u8) -> u8 {
    flags & ACPI_GPE_DISPATCH_MASK
}

/// `ACPI_GPE_IS_POLLING_NEEDED` (acevents.h:19-22, the
/// CONFIG_ACPI_ENABLED branch).
pub const fn gpe_is_polling_needed(runtime_count: u8, flags: u8) -> bool {
    runtime_count == 1
        && (flags & ACPI_GPE_INITIALIZED) != 0
        && (flags & ACPI_GPE_XRUPT_TYPE_MASK) == ACPI_GPE_EDGE_TRIGGERED
}

/// `acpi_hw_low_set_gpe` actions (aclocal.h `enum acpi_gpe_action`):
/// DISABLE (method walk + dispatch), ENABLE (initialize-block) and
/// CONDITIONAL_ENABLE (the `acpi_ev_finish_gpe` leg — only enables
/// when the register's `enable_mask` bit is set, else AE_BAD_PARAMETER
/// and no write, hwgpe.c:265-272).
pub const GPE_DISABLE: u32 = 1;
pub const GPE_ENABLE: u32 = 0;
pub const GPE_CONDITIONAL_ENABLE: u32 = 2;

/* ---- model capacity ----------------------------------------------------
 * The fixed-capacity bound replaces C's ACPI_ALLOCATE: the q35
 * fixture's FADT GPE0 block is 8 registers / 64 GPEs; a firmware
 * block larger than 16 register pairs exceeds the model and the
 * create returns AE_NO_MEMORY (the C leg when ACPI_ALLOCATE fails
 * — the payload then skips the block exactly as C's "Could not
 * create GPE Block 0" exception path does, never a silent truncation).
 */
pub const MAX_REGISTERS_PER_BLOCK: usize = 16;
pub const MAX_BLOCKS: usize = 2; // FADT GPE0 + GPE1

/// `struct acpi_gpe_address` (the status/enable register half-pair).
#[derive(Clone, Copy, Default)]
pub struct GpeAddress {
    pub address: u64,
    pub space_id: u8,
}

/// `struct acpi_gpe_register_info`.
#[derive(Clone, Copy, Default)]
pub struct GpeRegisterInfo {
    pub base_gpe_number: u16,
    pub status_address: GpeAddress,
    pub enable_address: GpeAddress,
    pub enable_for_run: u8,
    pub enable_for_wake: u8,
    pub mask_for_run: u8,
    pub enable_mask: u8,
}

/// `struct acpi_gpe_event_info`. C's union
/// `dispatch.method_node/handler` is modelled by `method_name` +
/// the dispatch bits in `flags` (method identity = the `_Lxx/_Exx`
/// nameseg; HANDLER/RAW dispatch is not installed at boot).
#[derive(Clone, Copy, Default)]
pub struct GpeEventInfo {
    pub gpe_number: u8,
    /// Index into the owning block's `registers` (C's
    /// `register_info` pointer). Never NULL once created.
    pub reg_index: u8,
    pub flags: u8,
    pub runtime_count: u8,
    pub disable_for_dispatch: bool,
    pub has_method: bool,
    pub method_name: [u8; 4],
}

/// `struct acpi_gpe_block_info` (the doubly-linked list becomes the
/// `GpeState::blocks` order).
#[derive(Clone, Copy)]
pub struct GpeBlockInfo {
    pub in_use: bool,
    pub address: u64,
    pub space_id: u8,
    pub gpe_count: u16,
    pub register_count: usize,
    pub block_base_number: u16,
    pub initialized: bool,
    pub interrupt_number: u32,
    pub registers: [GpeRegisterInfo; MAX_REGISTERS_PER_BLOCK],
    pub events: [GpeEventInfo; MAX_REGISTERS_PER_BLOCK * ACPI_GPE_REGISTER_WIDTH],
}

impl Default for GpeBlockInfo {
    // (manual: the fixed-capacity arrays exceed the derive'able
    // `Default for [T; N]` bound; the capacity constants document
    // why 128 event slots exist.)
    fn default() -> Self {
        GpeBlockInfo {
            in_use: false,
            address: 0,
            space_id: 0,
            gpe_count: 0,
            register_count: 0,
            block_base_number: 0,
            initialized: false,
            interrupt_number: 0,
            registers: [GpeRegisterInfo::default(); MAX_REGISTERS_PER_BLOCK],
            events: [GpeEventInfo::default(); MAX_REGISTERS_PER_BLOCK * ACPI_GPE_REGISTER_WIDTH],
        }
    }
}

/// The event-subsystem globals this model owns: the block list,
/// `acpi_current_gpe_count`, `acpi_gbl_all_gpes_initialized` and
/// the `acpi_gpe_count` signal counter (evgpeutil/evgpe).
#[derive(Default)]
pub struct GpeState {
    pub blocks: [GpeBlockInfo; MAX_BLOCKS],
    pub current_gpe_count: u32,
    pub all_gpes_initialized: bool,
    pub gpe_signal_count: u32,
}

impl GpeState {
    /// Const fresh state (the same content `Default` produces) so
    /// the payload can hold the whole `acpi_gbl_gpe_*` model in one
    /// `static mut` without a boot-time constructor.
    pub const NEW: GpeState = {
        const REG: GpeRegisterInfo = GpeRegisterInfo {
            base_gpe_number: 0,
            status_address: GpeAddress {
                address: 0,
                space_id: 0,
            },
            enable_address: GpeAddress {
                address: 0,
                space_id: 0,
            },
            enable_for_run: 0,
            enable_for_wake: 0,
            mask_for_run: 0,
            enable_mask: 0,
        };
        const EVT: GpeEventInfo = GpeEventInfo {
            gpe_number: 0,
            reg_index: 0,
            flags: 0,
            runtime_count: 0,
            disable_for_dispatch: false,
            has_method: false,
            method_name: [0; 4],
        };
        const BLOCK: GpeBlockInfo = GpeBlockInfo {
            in_use: false,
            address: 0,
            space_id: 0,
            gpe_count: 0,
            register_count: 0,
            block_base_number: 0,
            initialized: false,
            interrupt_number: 0,
            registers: [REG; MAX_REGISTERS_PER_BLOCK],
            events: [EVT; MAX_REGISTERS_PER_BLOCK * ACPI_GPE_REGISTER_WIDTH],
        };
        GpeState {
            blocks: [BLOCK; MAX_BLOCKS],
            current_gpe_count: 0,
            all_gpes_initialized: false,
            gpe_signal_count: 0,
        }
    };
}

/// The `acpi_ev_create_gpe_block` inputs (gpe_device node: the FADT
/// pseudo-device `acpi_gbl_fadt_gpe_device` — name-only model).
pub struct CreateGpeBlock<'a> {
    pub address: u64,
    pub space_id: u8,
    pub register_count: usize,
    pub gpe_block_base_number: u16,
    pub interrupt_number: u32,
    /// `acpi_gbl_osi_data == ACPI_OSI_WIN_XP` for the io-validate
    /// leg (the payload pins false: no "Windows XP" _OSI query in
    /// the fixture — asserted by the payload gate).
    pub osi_win_xp: bool,
    /// The namespace METHOD names the root-scope walk presents
    /// (4-char namesegs, walk order). `execute_by_owner_id` is
    /// FALSE for the FADT create (evgpeblk.c:379) — every name is
    /// examined.
    pub methods: &'a [&'a [u8; 4]],
}

/// Outcome of a create: the slot index, plus the match-walk's
/// registered-method count (the create's DEBUG-only number,
/// surfaced for the host cells / payload gates).
pub struct CreatedBlock {
    pub block: usize,
    pub matched_methods: usize,
}

/// `acpi_ev_create_gpe_info_blocks` (evgpeblk.c:168-267) for block
/// `bi`: fill the register/event info and run the disable+clear
/// I/O ledger (per register: `out8(enable, 0x00)` +
/// `out8(status, 0xFF)`).
pub fn create_gpe_info_blocks(io: &mut dyn AcpiIo, st: &mut GpeState, bi: usize) -> AResult<()> {
    let blk = &mut st.blocks[bi];
    for i in 0..blk.register_count {
        let reg = &mut blk.registers[i];
        reg.base_gpe_number = blk.block_base_number + (i * ACPI_GPE_REGISTER_WIDTH) as u16;
        reg.status_address = GpeAddress {
            address: blk.address + i as u64,
            space_id: blk.space_id,
        };
        reg.enable_address = GpeAddress {
            address: blk.address + i as u64 + blk.register_count as u64,
            space_id: blk.space_id,
        };
        for j in 0..ACPI_GPE_REGISTER_WIDTH {
            let ev = &mut blk.events[i * ACPI_GPE_REGISTER_WIDTH + j];
            ev.gpe_number = (reg.base_gpe_number + j as u16) as u8;
            ev.reg_index = i as u8;
        }
        // "Disable all GPEs within this register"
        hw::gpe_write(
            io,
            reg.enable_address.address,
            reg.enable_address.space_id,
            0x00,
        )?;
        // "Clear any pending GPE events within this register"
        hw::gpe_write(
            io,
            reg.status_address.address,
            reg.status_address.space_id,
            0xFF,
        )?;
    }
    Ok(())
}

/// `acpi_ev_create_gpe_block` (evgpeblk.c:295-412).
pub fn create_gpe_block(
    io: &mut dyn AcpiIo,
    st: &mut GpeState,
    p: &CreateGpeBlock<'_>,
) -> AResult<Option<CreatedBlock>> {
    if p.register_count == 0 {
        return Ok(None); // C: AE_OK with NO block
    }
    if p.space_id != hw::SPACE_SYSTEM_MEMORY && p.space_id != hw::SPACE_SYSTEM_IO {
        return Err(AStatus::Support); // "Unsupported address space"
    }
    if p.space_id == hw::SPACE_SYSTEM_IO {
        // acpi_hw_validate_io_block(address, 8-bit regs, count).
        hw::validate_io_block(p.address, 8, p.register_count as u32, p.osi_win_xp)?;
    }
    if p.register_count > MAX_REGISTERS_PER_BLOCK {
        return Err(AStatus::NoMemory); // model capacity (see header)
    }
    let slot = st
        .blocks
        .iter()
        .position(|b| !b.in_use)
        .ok_or(AStatus::NoMemory)?;

    // "Initialize the new GPE block" (evgpeblk.c:344-351).
    {
        let blk = &mut st.blocks[slot];
        *blk = GpeBlockInfo::default();
        blk.in_use = true;
        blk.address = p.address;
        blk.space_id = p.space_id;
        blk.gpe_count = (p.register_count * ACPI_GPE_REGISTER_WIDTH) as u16;
        blk.initialized = false;
        blk.register_count = p.register_count;
        blk.block_base_number = p.gpe_block_base_number;
        blk.interrupt_number = p.interrupt_number;
    }
    create_gpe_info_blocks(io, st, slot)?;

    // acpi_ev_install_gpe_block (evgpeblk.c:41-90): append to the
    // (single-level) block list — `in_use` + slot order already is
    // that order; sets `gpe_block->xrupt_block` (modeled by
    // `interrupt_number`).
    st.all_gpes_initialized = false; // evgpeblk.c:371

    // "Find all GPE methods (_Lxx or _Exx) for this block" —
    // acpi_ns_walk_namespace(ACPI_TYPE_METHOD, root, MAX,
    // match_gpe_method) with execute_by_owner_id = FALSE.
    let mut matched = 0usize;
    for name in p.methods {
        if crate::evgpeinit::match_gpe_method(io, st, slot, name)?
            == crate::evgpeinit::MatchOutcome::Registered
        {
            matched += 1;
        }
    }

    st.current_gpe_count += st.blocks[slot].gpe_count as u32; // evgpeblk.c:404
    Ok(Some(CreatedBlock {
        block: slot,
        matched_methods: matched,
    }))
}

/// `acpi_ev_low_get_gpe_info` (evgpe.c:251-269): the event index
/// for a raw GPE number in this block, `None` outside the block.
pub fn low_get_gpe_info(st: &GpeState, bi: usize, gpe_number: u32) -> Option<usize> {
    let blk = &st.blocks[bi];
    if !blk.in_use || gpe_number < blk.block_base_number as u32 {
        return None;
    }
    let idx = gpe_number - blk.block_base_number as u32;
    if idx >= blk.gpe_count as u32 {
        return None;
    }
    Some(idx as usize)
}

/// `acpi_hw_get_gpe_register_bit` (hwgpe.c:110-118).
pub fn get_gpe_register_bit(blk: &GpeBlockInfo, evt: usize) -> u32 {
    let e = &blk.events[evt];
    1 << (e.gpe_number as u32 - blk.registers[e.reg_index as usize].base_gpe_number as u32)
}

/// `acpi_hw_low_set_gpe` (hwgpe.c:133-196): read the enable byte,
/// set/clear the bit, write back unless the bit is masked
/// (`mask_for_run` — never set in this era).
pub fn low_set_gpe(
    io: &mut dyn AcpiIo,
    blk: &GpeBlockInfo,
    evt: usize,
    action: u32,
) -> AResult<()> {
    let reg = &blk.registers[blk.events[evt].reg_index as usize];
    let mut enable_mask =
        hw::gpe_read(io, reg.enable_address.address, reg.enable_address.space_id)?;
    let register_bit = get_gpe_register_bit(blk, evt) as u8;
    let new = match action {
        GPE_ENABLE => enable_mask | register_bit,
        GPE_DISABLE => enable_mask & !register_bit,
        GPE_CONDITIONAL_ENABLE => {
            // hwgpe.c:265-271: only enable if the enable_mask bit is
            // set — otherwise AE_BAD_PARAMETER, no write.
            if register_bit & reg.enable_mask == 0 {
                return Err(AStatus::BadParameter);
            }
            enable_mask | register_bit
        }
        _ => return Err(AStatus::BadParameter), // "Invalid GPE Action"
    };
    enable_mask = new;
    if register_bit & reg.mask_for_run == 0 {
        hw::gpe_write(
            io,
            reg.enable_address.address,
            reg.enable_address.space_id,
            enable_mask,
        )?;
    }
    Ok(())
}

/// `acpi_hw_clear_gpe` (hwgpe.c:210-235): write the single bit to
/// the status register (W1C).
pub fn hw_clear_gpe(io: &mut dyn AcpiIo, blk: &GpeBlockInfo, evt: usize) -> AResult<()> {
    let reg = &blk.registers[blk.events[evt].reg_index as usize];
    let register_bit = get_gpe_register_bit(blk, evt) as u8;
    hw::gpe_write(
        io,
        reg.status_address.address,
        reg.status_address.space_id,
        register_bit,
    )
}

/// `acpi_ev_update_gpe_enable_mask` (evgpe.c:36-67).
pub fn update_gpe_enable_mask(st: &mut GpeState, bi: usize, evt: usize) -> AResult<()> {
    let register_bit = get_gpe_register_bit(&st.blocks[bi], evt) as u8;
    let runtime_count = st.blocks[bi].events[evt].runtime_count;
    let reg = &mut st.blocks[bi].registers[st.blocks[bi].events[evt].reg_index as usize];
    reg.enable_for_run &= !register_bit;
    if runtime_count != 0 {
        reg.enable_for_run |= register_bit;
    }
    reg.enable_mask = reg.enable_for_run;
    Ok(())
}

/// `acpi_ev_enable_gpe` (evgpe.c:78-91).
pub fn enable_gpe(io: &mut dyn AcpiIo, st: &GpeState, bi: usize, evt: usize) -> AResult<()> {
    low_set_gpe(io, &st.blocks[bi], evt, GPE_ENABLE)
}

/// `acpi_ev_disable_gpe` (evgpe.c:103-137): low_set DISABLE.
pub fn disable_gpe(io: &mut dyn AcpiIo, st: &GpeState, bi: usize, evt: usize) -> AResult<()> {
    low_set_gpe(io, &st.blocks[bi], evt, GPE_DISABLE)
}

/// `acpi_ev_add_gpe_reference` (evgpe.c:158-206): bump; on the
/// 0→1 transition optionally clear the status, update the enable
/// mask, enable the hardware; roll the count back on failure.
pub fn add_gpe_reference(
    io: &mut dyn AcpiIo,
    st: &mut GpeState,
    bi: usize,
    evt: usize,
    clear_on_enable: bool,
) -> AResult<()> {
    if st.blocks[bi].events[evt].runtime_count == u8::MAX {
        return Err(AStatus::Limit);
    }
    st.blocks[bi].events[evt].runtime_count += 1;
    if st.blocks[bi].events[evt].runtime_count == 1 {
        if clear_on_enable {
            let _ = hw_clear_gpe(io, &st.blocks[bi], evt);
        }
        let status = update_gpe_enable_mask(st, bi, evt).and_then(|()| enable_gpe(io, st, bi, evt));
        if let Err(e) = status {
            st.blocks[bi].events[evt].runtime_count -= 1;
            return Err(e);
        }
    }
    Ok(())
}

/// `acpi_ev_remove_gpe_reference` (evgpe.c:214-233): drop; on the
/// 1→0 transition update the mask and hardware-DISABLE, rolling the
/// count back on failure.
pub fn remove_gpe_reference(
    io: &mut dyn AcpiIo,
    st: &mut GpeState,
    bi: usize,
    evt: usize,
) -> AResult<()> {
    if st.blocks[bi].events[evt].runtime_count == 0 {
        return Err(AStatus::Limit);
    }
    st.blocks[bi].events[evt].runtime_count -= 1;
    if st.blocks[bi].events[evt].runtime_count == 0 {
        let status = update_gpe_enable_mask(st, bi, evt)
            .and_then(|()| low_set_gpe(io, &st.blocks[bi], evt, GPE_DISABLE));
        if let Err(e) = status {
            st.blocks[bi].events[evt].runtime_count += 1;
            return Err(e);
        }
    }
    Ok(())
}

/// Outcome of `acpi_ev_initialize_gpe_block` — `gpe_enabled_count`
/// feeds the L183 line and `is_polling_needed` the post-unlock
/// detect run.
pub struct BlockInitOutcome {
    pub gpe_enabled_count: usize,
    pub is_polling_needed: bool,
}

/// `acpi_ev_initialize_gpe_block` (evgpeblk.c:416-500) for one
/// block: INITIALIZED flags; skip non-METHOD and CAN_WAKE;
/// `acpi_ev_add_gpe_reference(clear_on_enable=FALSE)`; AUTO_ENABLED;
/// the polling predicate; `initialized = TRUE`. (The walk of ALL
/// blocks is `update_all_gpes` below — the C block skips
/// already-initialized blocks, modeled by the caller filter.)
pub fn initialize_gpe_block(
    io: &mut dyn AcpiIo,
    st: &mut GpeState,
    bi: usize,
) -> AResult<BlockInitOutcome> {
    let mut outcome = BlockInitOutcome {
        gpe_enabled_count: 0,
        is_polling_needed: false,
    };
    if !st.blocks[bi].in_use || st.blocks[bi].initialized {
        return Ok(outcome);
    }
    let (register_count, gpe_width) = (st.blocks[bi].register_count, ACPI_GPE_REGISTER_WIDTH);
    for i in 0..register_count {
        for j in 0..gpe_width {
            let gpe_index = i * gpe_width + j;
            st.blocks[bi].events[gpe_index].flags |= ACPI_GPE_INITIALIZED;
            if gpe_dispatch_type(st.blocks[bi].events[gpe_index].flags) != ACPI_GPE_DISPATCH_METHOD
                || (st.blocks[bi].events[gpe_index].flags & ACPI_GPE_CAN_WAKE) != 0
            {
                continue;
            }
            if add_gpe_reference(io, st, bi, gpe_index, false).is_err() {
                // "Could not enable GPE 0x%02X" EXCEPTION + continue.
                continue;
            }
            st.blocks[bi].events[gpe_index].flags |= ACPI_GPE_AUTO_ENABLED;
            let (rc, flags) = (
                st.blocks[bi].events[gpe_index].runtime_count,
                st.blocks[bi].events[gpe_index].flags,
            );
            if gpe_is_polling_needed(rc, flags) {
                outcome.is_polling_needed = true;
            }
            outcome.gpe_enabled_count += 1;
        }
    }
    st.blocks[bi].initialized = true;
    Ok(outcome)
}

/// `acpi_update_all_gpes` (evxfgpe.c:46-77): the
/// `all_gpes_initialized` latch, the per-block
/// `initialize_gpe_block` walk, then — when any GPE needs polling —
/// the post-unlock `acpi_ev_gpe_detect` run.
///
/// `exec` is the F.13d method-EXEC seam: every ACTIVE GPE (status ∧
/// enable bit set) reaches the real dispatch sequence; the boot
/// fixture provably has status 0, so no method ever runs at boot
/// (the endstate gate asserts the signal counter stayed 0).
pub fn update_all_gpes(
    io: &mut dyn AcpiIo,
    st: &mut GpeState,
    exec: &mut dyn GpeExec,
) -> GpeUpdate {
    let mut res = GpeUpdate {
        skipped_latch: false,
        block_outcomes: [(0, false); MAX_BLOCKS],
        detect_polled: false,
        int_status: crate::ACPI_INTERRUPT_NOT_HANDLED,
    };
    if st.all_gpes_initialized {
        res.skipped_latch = true;
        return res;
    }
    for bi in 0..MAX_BLOCKS {
        if !st.blocks[bi].in_use {
            continue;
        }
        match initialize_gpe_block(io, st, bi) {
            Ok(o) => res.block_outcomes[bi] = (o.gpe_enabled_count, o.is_polling_needed),
            Err(_) => return res, // C: status propagated, latch NOT set
        }
    }
    st.all_gpes_initialized = true;
    let polling = res.block_outcomes.iter().any(|(_, p)| *p);
    if polling && st.all_gpes_initialized {
        res.detect_polled = true;
        res.int_status = gpe_detect(io, st, exec);
    }
    res
}

/// The `acpi_update_all_gpes` outcome record for the payload gates.
pub struct GpeUpdate {
    /// The C `acpi_gbl_all_gpes_initialized` early-return (second
    /// call: zero hardware legs).
    pub skipped_latch: bool,
    /// Per block: (gpe_enabled_count, is_polling_needed).
    pub block_outcomes: [(usize, bool); MAX_BLOCKS],
    pub detect_polled: bool,
    pub int_status: u32,
}

/// The method-EXEC seam for the DISPATCH_METHOD leg of
/// `acpi_ev_gpe_dispatch` (the F.13d boundary). The payload
/// implements it over the LIVE namespace: resolve the event's
/// `method_name` (`_Lxx`/`_Exx`) to the parsed method and run it
/// through `acpi_parse::exec` (C's `acpi_ns_evaluate` with
/// `ACPI_IGNORE_RETURN_VALUE`, evgpe.c:589-596). An `Err` models a
/// failed evaluation — C logs the `ACPI_EXCEPTION` and the
/// asynch leg STILL proceeds to finish (evgpe.c:598-603).
pub trait GpeExec {
    /// Run one GPE method (the deferred-context body is modelled
    /// INLINE — see `gpe_dispatch`'s D-deviation note).
    fn execute_gpe_method(
        &mut self,
        st: &GpeState,
        bi: usize,
        evt: usize,
    ) -> core::result::Result<(), AStatus>;
    /// Explicit out-of-model sink for dispatch types the tree has no
    /// executable target for (HANDLER/RAW/NOTIFY/NONE). Structurally
    /// unreachable on this family: `initialize_gpe_block` auto-enables
    /// ONLY `DISPATCH_METHOD` events (evgpe.c:493-497) and no kernel
    /// GPE handler is ever installed, so the hardware enable bit can
    /// only be set under a METHOD event. The payload fail-louds here.
    fn dispatch_type_not_modeled(&mut self, kind: u8, gpe_number: u32);
}

/// `acpi_ev_finish_gpe` (evgpe.c:655-687): LEVEL → clear the status
/// bit AFTER servicing, then CONDITIONAL_ENABLE, then
/// `disable_for_dispatch = FALSE`. Register-write failures propagate
/// as in C (the sole caller `acpi_ev_asynch_enable_gpe` discards).
pub fn finish_gpe(io: &mut dyn AcpiIo, st: &mut GpeState, bi: usize, evt: usize) {
    if (st.blocks[bi].events[evt].flags & ACPI_GPE_XRUPT_TYPE_MASK) == ACPI_GPE_LEVEL_TRIGGERED
        && hw_clear_gpe(io, &st.blocks[bi], evt).is_err()
    {
        return;
    }
    let _ = low_set_gpe(io, &st.blocks[bi], evt, GPE_CONDITIONAL_ENABLE);
    st.blocks[bi].events[evt].disable_for_dispatch = false;
}

/// `acpi_ev_gpe_dispatch` (evgpe.c:748-849) plus the deferred
/// `acpi_ev_asynch_execute_gpe_method` (:556-624) and
/// `acpi_ev_asynch_enable_gpe` (:637-649) legs — D-2 CLOSED (F.13d).
/// The pinned order: (1) ALWAYS `hw_low_set_gpe(DISABLE)` (also for
/// a no-target event — "prevent further pointless events"); (2) EDGE
/// clears the status bit NOW (LEVEL clears after servicing; a clear
/// failure conditionally re-enables and reports NOT_HANDLED);
/// (3) `disable_for_dispatch = TRUE`; (4) type switch — METHOD runs
/// the `_Lxx`/`_Exx` method then FINISHes regardless of evaluation
/// status; NOTIFY/HANDLER/RAW/NONE reach the model seam.
///
/// MODEL DEVIATION (D-11, recorded in the F.13 design note): C
/// defers the method run via `acpi_os_execute(OSL_GPE_HANDLER)` and
/// re-defers the enable via `OSL_NOTIFY_HANDLER`; this boot era has
/// no workqueue and the SCI leg runs to completion before any other
/// event source (single-threaded, interrupts-off handler context,
/// the F.11c D-1 precedent), so both defers execute INLINE — the
/// disable→exec→finish ordering against the registers is preserved
/// exactly, and the deferred-context ERROR legs (queue failure →
/// "event disabled") are the honest absence.
pub fn gpe_dispatch(
    io: &mut dyn AcpiIo,
    st: &mut GpeState,
    bi: usize,
    evt: usize,
    exec: &mut dyn GpeExec,
) -> u32 {
    // 1. Always disable (evgpe.c:769-777).
    if low_set_gpe(io, &st.blocks[bi], evt, GPE_DISABLE).is_err() {
        return crate::ACPI_INTERRUPT_NOT_HANDLED; // "Unable to disable GPE"
    }
    // 2. Edge-triggered clears now (evgpe.c:782-793).
    if (st.blocks[bi].events[evt].flags & ACPI_GPE_XRUPT_TYPE_MASK) == ACPI_GPE_EDGE_TRIGGERED
        && hw_clear_gpe(io, &st.blocks[bi], evt).is_err()
    {
        let _ = low_set_gpe(io, &st.blocks[bi], evt, GPE_CONDITIONAL_ENABLE);
        return crate::ACPI_INTERRUPT_NOT_HANDLED;
    }
    // 3. disable_for_dispatch = TRUE (evgpe.c:795).
    st.blocks[bi].events[evt].disable_for_dispatch = true;
    // 4. Type switch (evgpe.c:802-847).
    match gpe_dispatch_type(st.blocks[bi].events[evt].flags) {
        ACPI_GPE_DISPATCH_METHOD => {
            // C: acpi_ns_evaluate(method_node, IGNORE_RETURN_VALUE);
            // an AE failure is an ACPI_EXCEPTION only — the asynch
            // leg queues the enable (finish) REGARDLESS (:606-612).
            let _ = exec.execute_gpe_method(st, bi, evt);
            finish_gpe(io, st, bi, evt);
        }
        other => {
            let gpe_number = u32::from(st.blocks[bi].events[evt].gpe_number);
            exec.dispatch_type_not_modeled(other, gpe_number);
        }
    }
    crate::ACPI_INTERRUPT_HANDLED
}

/// `acpi_ev_gpe_detect` (evgpe.c:347-437) + `acpi_ev_detect_gpe`
/// (:625-723): per block, skip registers with
/// `enable_for_run | enable_for_wake == 0`; for every remaining
/// register examine all 8 bits — per GPE read the ENABLE byte then
/// the STATUS byte, and dispatch when `status & enable` holds the
/// bit (each active GPE bumps `gpe_signal_count` — C's
/// `acpi_gpe_count++` before the global event handler leg).
pub fn gpe_detect(io: &mut dyn AcpiIo, st: &mut GpeState, exec: &mut dyn GpeExec) -> u32 {
    let mut int_status = crate::ACPI_INTERRUPT_NOT_HANDLED;
    for bi in 0..MAX_BLOCKS {
        if !st.blocks[bi].in_use {
            continue;
        }
        let register_count = st.blocks[bi].register_count;
        for i in 0..register_count {
            let reg = st.blocks[bi].registers[i]; // Copy — no held borrow
            if reg.enable_for_run | reg.enable_for_wake == 0 {
                continue; // "Ignore disabled registers"
            }
            for j in 0..ACPI_GPE_REGISTER_WIDTH {
                let evt = i * ACPI_GPE_REGISTER_WIDTH + j;
                int_status |= detect_gpe(io, st, bi, evt, exec);
            }
        }
    }
    int_status
}

fn detect_gpe(
    io: &mut dyn AcpiIo,
    st: &mut GpeState,
    bi: usize,
    evt: usize,
    exec: &mut dyn GpeExec,
) -> u32 {
    let reg_idx = st.blocks[bi].events[evt].reg_index as usize;
    let register_bit = get_gpe_register_bit(&st.blocks[bi], evt);
    let reg = &st.blocks[bi].registers[reg_idx];
    // enable read, then status read (evgpe.c:664-678 order).
    let Ok(enable_reg) = hw::gpe_read(io, reg.enable_address.address, reg.enable_address.space_id)
    else {
        return crate::ACPI_INTERRUPT_NOT_HANDLED;
    };
    let Ok(status_reg) = hw::gpe_read(io, reg.status_address.address, reg.status_address.space_id)
    else {
        return crate::ACPI_INTERRUPT_NOT_HANDLED;
    };
    let enabled_status_byte = status_reg & enable_reg;
    if (enabled_status_byte & (register_bit as u8)) == 0 {
        return crate::ACPI_INTERRUPT_NOT_HANDLED;
    }
    st.gpe_signal_count += 1; // acpi_gpe_count++ (before dispatch)
    gpe_dispatch(io, st, bi, evt, exec)
}
