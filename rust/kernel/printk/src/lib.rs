// SPDX-License-Identifier: GPL-2.0-only
//! F.2 — the printk log buffer (functional track, AGENTS.md 2026-12-19).
//!
//! Rust implementation of the pinned v7.3.9 printk ringbuffer
//! (kernel/printk/printk_ringbuffer.c + .h) and the printk store/console
//! slice (kernel/printk/printk.c: vprintk_store, printk_get_next_message,
//! record_print_text/info_print_prefix/print_time,
//! suppress_message_printing, setup_log_buf's decision functions
//! log_buf_add_cpu/log_buf_len_update, print_log_buf_usage_stats,
//! add_to_rb).
//!
//! Every constant and layout fact is pinned from the reference build
//! config (`CONFIG_LOG_BUF_SHIFT=18`, `CONFIG_LOG_CPU_MAX_BUF_SHIFT=12`,
//! `CONFIG_PRINTK_TIME=y`, `CONFIG_PRINTK_CALLER` off,
//! `CONFIG_CONSOLE_LOGLEVEL_DEFAULT=7`,
//! `CONFIG_MESSAGE_LOGLEVEL_DEFAULT=4`, `CONFIG_NR_CPUS=64`).
//!
//! ## Recorded single-thread reductions (the boot-era context: one CPU,
//! interrupts disabled, no concurrency — the payload's execution model,
//! identical in spirit to the buddy model's spinlock reductions):
//! - All `atomic_long_t` state variables are plain fields; every
//!   `cmpxchg`/`try_cmpxchg` in the C code SUCCEEDS unconditionally
//!   (single writer), so each compare-exchange reduces to its success
//!   path. The value semantics (the state_var ID+state encoding, the
//!   `get_desc_state` ID-match `desc_miss` check, the
//!   `desc_reserve:E/F` prev-state validation, the
//!   `data_push_tail:D` tail update) are KEPT: they are consistency
//!   checks that stay live single-threaded.
//! - All `smp_rmb()`/`smp_wmb()`/`smp_mb()` pairs (the LMM comment
//!   families) are no-ops (no other CPUs).
//! - `local_irq_save/restore` around the reserve/commit window: no-op
//!   (interrupts are disabled at every payload call site).
//! - The `printk_enter/exit_irqsave` recursion protection: single
//!   thread, non-reentrant call discipline (record builders never call
//!   printk from inside a record) — recorded implicit.
//! - `desc_reopen_last`/`prb_reserve_in_last`/`data_realloc` (the
//!   `LOG_CONT` merge family, printk_ringbuffer.c:1331-1533,
//!   vprintk_store's `flags & LOG_CONT` leg): EXPLICITLY OUT OF MODEL
//!   for this crate revision — no payload producer emits a
//!   `KERN_CONT`/no-trailing-newline record (every modelled message is
//!   one complete line); the tracked obligation is named in
//!   docs/inventory/08 F.2 and lands with the first cont consumer.
//!   The transient committed→finalized state transitions ARE modeled.
//! - The `vprintk_store` `truncate_msg()` fallback (record larger than
//!   half the data ring, PRINTKRB_RECORD_MAX 1024 « 262144/2): not
//!   reachable from payload producers; recorded out of model.
//! - `printk_parse_prefix` (KERN level extraction): performed by the
//!   payload record builders BEFORE calling vprintk_store — the level
//!   argument carries the parsed level, `facility == 0` always here.
//! - NMI paths (`printk_nmi`, console_skip), the panic-CPU skip legs in
//!   `_prb_read_valid`, `printk_caller_id` (the payload boot runs "as
//!   pid 0"; caller_id is stored verbatim, never formatted since
//!   CONFIG_PRINTK_CALLER is off), the dev_printk `dev_info` fill
//!   (always zero here), `suppress_printk` (post-panic) and the
//!   `console_flush_one_record` multi-console/SRCU/nbcon machinery
//!   (ONE boot console, legacy class, CON_PRINTBUFFER): all reduced
//!   with the observable semantics preserved (the single boot console
//!   flushes synchronously after each store — the
//!   `vprintk_emit → legacy_direct console_unlock` shape).
//!
//! ## Layout facts (pinned)
//! - `struct prb_desc` = state_var(8) + begin(8) + next(8) = 24.
//! - `struct printk_info` = seq(8) + ts_nsec(8) + text_len(2) +
//!   facility(1) + flags/level(2) + caller_id(4) + dev_info(16+48) = 88
//!   (`PRINTK_INFO_SUBSYSTEM_LEN=16`, `PRINTK_INFO_DEVICE_LEN=48`,
//!   CONFIG_PRINTK_EXECUTION_CTX absent).
//!   8192 * (24 + 88) = 917504 = the golden
//!   "printk: log buffer data + meta data: 262144 + 917504 = 1179648
//!   bytes" meta figure — host-asserted.
//!
//! The lpos/ID arithmetic mirrors the C `unsigned long` U64 wrap
//! semantics exactly (`BLK0_LPOS = -(DATA_SIZE)`, `DESC0_ID`,
//! `DATA_WRAPS` via `>> size_bits`): all arithmetic here uses explicit
//! `wrapping_*` forms on masked/unmasked values exactly as the C
//! `DESC_ID()`/`DESC_SV()` macros do.

#![no_std]
#![forbid(unsafe_code)]

pub mod console;

/// `CONFIG_LOG_BUF_SHIFT` (reference defconfig).
pub const LOG_BUF_SHIFT: u32 = 18;
/// `__LOG_BUF_LEN` = the static text data ring size.
pub const LOG_BUF_LEN: usize = 1 << LOG_BUF_SHIFT;
/// `__LOG_CPU_MAX_BUF_LEN` (`CONFIG_LOG_CPU_MAX_BUF_SHIFT=12`).
pub const LOG_CPU_MAX_BUF_LEN: usize = 1 << 12;
/// `LOG_BUF_LEN_MAX` (printk.c: `log_buf_len_update` cap = 2G).
pub const LOG_BUF_LEN_MAX: usize = 1 << 31;
/// `PRB_AVGBITS` (printk_ringbuffer.c — 32-char average text).
pub const PRB_AVGBITS: u32 = 5;
/// The static ring's descriptor-ring bit count:
/// `_DEFINE_PRINTKRB(printk_rb_static, CONFIG_LOG_BUF_SHIFT - PRB_AVGBITS, PRB_AVGBITS, ...)`.
pub const STATIC_DESC_BITS: u32 = LOG_BUF_SHIFT - PRB_AVGBITS;
/// `PRINTKRB_RECORD_MAX` (internal.h:51) — max reserve_size.
pub const PRINTKRB_RECORD_MAX: usize = 1024;
/// `PRINTK_MESSAGE_MAX` (internal.h:48) — console outbuf size.
pub const PRINTK_MESSAGE_MAX: usize = 2048;
/// `LOG_LINE_MAX` (printk.c) — max text_len of one record.
pub const LOG_LINE_MAX: usize = 1024;
/// `CONFIG_CONSOLE_LOGLEVEL_DEFAULT` — the boot `console_loglevel`.
pub const CONSOLE_LOGLEVEL_DEFAULT: u8 = 7;
/// `CONFIG_MESSAGE_LOGLEVEL_DEFAULT` — the bare-`printk()` default.
pub const MESSAGE_LOGLEVEL_DEFAULT: u8 = 4;
/// `LEVEL_NR`/`LOGLEVEL_DEFAULT` (unspecified → default_message_loglevel).
pub const LOGLEVEL_DEFAULT: u8 = 8;
/// `KERN_INFO` severity.
pub const KERN_INFO: u8 = 6;
/// `KERN_WARNING` severity (FW_BUG pr_warn arms).
pub const KERN_WARNING: u8 = 4;
/// `KERN_NOTICE` severity (the calibrate_delay_direct pr_notice-
/// style printk arms, init/calibrate.c:101/:140/:146/:166).
pub const KERN_NOTICE: u8 = 5;
/// `KERN_ERR` severity (pci-gap pr_err arm).
pub const KERN_ERR: u8 = 3;

/// `enum printk_info_flags` (internal.h:54-59).
pub const LOG_FORCE_CON: u8 = 1;
/// text ended with a newline.
pub const LOG_NEWLINE: u8 = 2;
/// text is a fragment of a continuation line (out of model here).
pub const LOG_CONT: u8 = 8;
/// `r.info->flags = flags & 0x1f` (vprintk_store).
pub const FLAGS_MASK: u8 = 0x1f;

// --- descriptor state encoding (printk_ringbuffer.h). --------------

pub const DESC_FLAGS_SHIFT: u32 = 62; // BITS_PER_LONG - 2
pub const DESC_FLAGS_MASK: u64 = 3 << DESC_FLAGS_SHIFT;
pub const DESC_ID_MASK: u64 = !DESC_FLAGS_MASK;

/// `enum desc_state` values (the 2-bit state field).
pub const DESC_RESERVED: u64 = 0x0;
pub const DESC_COMMITTED: u64 = 0x1;
pub const DESC_FINALIZED: u64 = 0x2;
pub const DESC_REUSABLE: u64 = 0x3;
/// The `desc_miss` pseudo-state (ID mismatch).
pub const DESC_MISS: u64 = u64::MAX;

/// `DESC_SV(id, state)`.
#[inline]
pub const fn desc_sv(id: u64, state: u64) -> u64 {
    (state << DESC_FLAGS_SHIFT) | (id & DESC_ID_MASK)
}
/// `DESC_ID(sv)`.
#[inline]
pub const fn desc_id(sv: u64) -> u64 {
    sv & DESC_ID_MASK
}
/// `DESC_STATE(sv)`.
#[inline]
pub const fn desc_state_of(sv: u64) -> u64 {
    (sv >> DESC_FLAGS_SHIFT) & 3
}
/// `get_desc_state(id, state_val)` — the ID-match check yielding
/// `desc_miss` on mismatch.
#[inline]
pub fn get_desc_state(id: u64, state_val: u64) -> u64 {
    if id != desc_id(state_val) {
        DESC_MISS
    } else {
        desc_state_of(state_val)
    }
}

/// Special logical positions (printk_ringbuffer.h).
pub const FAILED_LPOS: u64 = 0x1;
pub const EMPTY_LINE_LPOS: u64 = 0x3;

#[inline]
fn lpos_dataless(lpos: u64) -> bool {
    lpos & 1 == 1
}

/// `struct prb_desc` (24 bytes: state_var + blk_lpos.begin + .next).
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct PrbDesc {
    pub state_var: u64,
    pub begin: u64,
    pub next: u64,
}

impl PrbDesc {
    /// All-zero descriptor (the `memset`-zeroed bootstrap state; the
    /// payload's static array initializer).
    pub const ZERO: PrbDesc = PrbDesc {
        state_var: 0,
        begin: 0,
        next: 0,
    };
}

/// `struct printk_info` (printk_ringbuffer.h:18-33: `flags:5` and
/// `level:3` are BITFIELDS packed into one byte — the 88-byte pin:
/// seq(8) + ts(8) + text_len(2) + facility(1) + flags:5|level:3(1) +
/// pad(2) + caller_id(4) + dev_info(16+48) = 88;
/// `PRINTK_INFO_SUBSYSTEM_LEN=16`, `PRINTK_INFO_DEVICE_LEN=48`,
/// CONFIG_PRINTK_EXECUTION_CTX absent; dev_info at offset 24). The
/// little-endian C bitfield order is flags = bits 0-4, level = bits
/// 5-7. All-zero dev_info at every payload call site.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct PrintkInfo {
    pub seq: u64,
    pub ts_nsec: u64,
    pub text_len: u16,
    pub facility: u8,
    /// `flags:5 | level:3 << 5` (the packed C bitfield byte).
    pub flags_level: u8,
    pub caller_id: u32,
    pub dev_subsystem: [u8; 16],
    pub dev_device: [u8; 48],
}

impl PrintkInfo {
    /// All-zero info (the `memset`-zeroed bootstrap state; the
    /// payload's static array initializer).
    pub const ZERO: PrintkInfo = PrintkInfo {
        seq: 0,
        ts_nsec: 0,
        text_len: 0,
        facility: 0,
        flags_level: 0,
        caller_id: 0,
        dev_subsystem: [0; 16],
        dev_device: [0; 48],
    };
    /// The C `info->flags` bitfield value.
    #[inline]
    pub const fn flags(&self) -> u8 {
        self.flags_level & FLAGS_MASK
    }
    /// The C `info->level` bitfield value.
    #[inline]
    pub const fn level(&self) -> u8 {
        (self.flags_level >> 5) & 7
    }
    /// Pack C's two bitfields into the shared byte.
    #[inline]
    pub const fn pack_flags_level(flags: u8, level: u8) -> u8 {
        (flags & FLAGS_MASK) | ((level & 7) << 5)
    }
}

impl Default for PrintkInfo {
    fn default() -> Self {
        PrintkInfo::ZERO
    }
}

// Compile-layout guards (the 24/88 pin; re-asserted in host tests).
const _: () = assert!(core::mem::size_of::<PrbDesc>() == 24);
const _: () = assert!(core::mem::size_of::<PrintkInfo>() == 88);

/// `struct printk_ringbuffer` (desc_ring + text_data_ring fused). The
/// buffers are BORROWED slices — the C pointers `descs/infos/data`; the
/// payload's statics and the host tests' heap buffers both fit this
/// shape.
pub struct PrintkRingbuffer<'a> {
    /// `desc_ring.count_bits`.
    pub desc_bits: u32,
    /// `text_data_ring.size_bits` (= desc_bits + avgtextbits).
    pub size_bits: u32,
    pub data: &'a mut [u8],
    pub descs: &'a mut [PrbDesc],
    pub infos: &'a mut [PrintkInfo],
    /// `desc_ring.head_id` / `tail_id` (ID-space; stored as
    /// `DESC_SV(id, desc_reserved)` in C, and `desc_reserved == 0`, so
    /// these equal the masked IDs).
    pub head_id: u64,
    pub tail_id: u64,
    /// `text_data_ring.head_lpos` / `tail_lpos`.
    pub head_lpos: u64,
    pub tail_lpos: u64,
    /// `desc_ring.last_finalized_seq`.
    pub last_finalized_seq: u64,
    /// `rb.fail` — descriptor-reservation failure count.
    pub fail: u64,
}

/// The reserved-entry handle (`struct prb_reserved_entry` reduced: the
/// id + the recorded text_space; `e->rb` and `irqflags` are no-ops
/// here).
pub struct Reserved {
    pub id: u64,
    pub text_space: u32,
}

/// `_prb_read_valid`/`prb_read` error family: C's -EINVAL (record does
/// not (yet) exist) and -ENOENT (exists; data lost/unavailable).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReadErr {
    Gone,
    Lost,
}

/// `DESC0_ID(ct_bits) = DESC_ID(-(_DESCS_COUNT(ct_bits) + 1))`.
fn desc0_id(desc_bits: u32) -> u64 {
    desc_id(0u64.wrapping_sub((1u64 << desc_bits) + 1))
}

impl<'a> PrintkRingbuffer<'a> {
    /// `_DEFINE_PRINTKRB` / `prb_init` bootstrap (printk_ringbuffer.c
    /// :2366-2394 + the header's static shape): zeroed descs/infos,
    /// then `descs[count-1].state_var = DESC0_SV`,
    /// `descs[count-1].blk_lpos = FAILED/FAILED`,
    /// `infos[0].seq = -count`, `infos[count-1].seq = 0`,
    /// head/tail_id = DESC0_ID, head/tail_lpos = BLK0_LPOS =
    /// -DATA_SIZE. `data`/`descs`/`infos` must have the power-of-two
    /// sizes the bits describe.
    pub fn new(
        data: &'a mut [u8],
        descs: &'a mut [PrbDesc],
        infos: &'a mut [PrintkInfo],
        desc_bits: u32,
        avgtextbits: u32,
    ) -> Self {
        let count = 1u64 << desc_bits;
        assert_eq!(data.len(), 1usize << (desc_bits + avgtextbits));
        assert_eq!(descs.len() as u64, count);
        assert_eq!(infos.len() as u64, count);
        for d in descs.iter_mut() {
            *d = PrbDesc::ZERO;
        }
        for i in infos.iter_mut() {
            *i = PrintkInfo::ZERO;
        }
        let desc0 = desc0_id(desc_bits);
        let idx_last = (count - 1) as usize;
        descs[idx_last].state_var = desc_sv(desc0, DESC_REUSABLE);
        descs[idx_last].begin = FAILED_LPOS;
        descs[idx_last].next = FAILED_LPOS;
        // Hack #1: infos[0].seq "has never been set" yet must NOT be
        // treated as unset (wraps; incremented to 0 on the first
        // reservation).
        infos[0].seq = 0u64.wrapping_sub(count);
        // Hack #2: report seq 0 during bootstrapping.
        infos[idx_last].seq = 0;
        let blk0 = 0u64.wrapping_sub(1u64 << (desc_bits + avgtextbits));
        PrintkRingbuffer {
            desc_bits,
            size_bits: desc_bits + avgtextbits,
            data,
            descs,
            infos,
            head_id: desc0,
            tail_id: desc0,
            head_lpos: blk0,
            tail_lpos: blk0,
            last_finalized_seq: 0,
            fail: 0,
        }
    }

    /// `prb_init` bootstrap onto this ring's (already-sized) buffers —
    /// the resize path installs NEW buffers then re-bootstraps
    /// (`prb_init(&printk_rb_dynamic, ...)` in `setup_log_buf`).
    pub fn prb_init(&mut self) {
        let count = self.desc_count();
        for d in self.descs.iter_mut() {
            *d = PrbDesc::ZERO;
        }
        for i in self.infos.iter_mut() {
            *i = PrintkInfo::ZERO;
        }
        let desc0 = desc0_id(self.desc_bits);
        let idx_last = (count - 1) as usize;
        self.descs[idx_last].state_var = desc_sv(desc0, DESC_REUSABLE);
        self.descs[idx_last].begin = FAILED_LPOS;
        self.descs[idx_last].next = FAILED_LPOS;
        self.infos[0].seq = 0u64.wrapping_sub(count);
        self.infos[idx_last].seq = 0;
        self.head_id = desc0;
        self.tail_id = desc0;
        let blk0 = 0u64.wrapping_sub(self.data_size());
        self.head_lpos = blk0;
        self.tail_lpos = blk0;
        self.last_finalized_seq = 0;
        self.fail = 0;
    }

    #[inline]
    fn desc_count(&self) -> u64 {
        1u64 << self.desc_bits
    }
    #[inline]
    fn desc_mask(&self) -> u64 {
        self.desc_count() - 1
    }
    #[inline]
    fn data_size(&self) -> u64 {
        1u64 << self.size_bits
    }
    #[inline]
    fn data_mask(&self) -> u64 {
        self.data_size() - 1
    }
    /// `DESC_INDEX(desc_ring, n)`.
    #[inline]
    fn desc_index(&self, n: u64) -> usize {
        (n & self.desc_mask()) as usize
    }
    /// `DATA_INDEX(data_ring, lpos)`.
    #[inline]
    fn data_index(&self, lpos: u64) -> usize {
        (lpos & self.data_mask()) as usize
    }
    /// `DATA_WRAPS(data_ring, lpos)`.
    #[inline]
    fn data_wraps(&self, lpos: u64) -> u64 {
        lpos >> self.size_bits
    }
    /// `DATA_THIS_WRAP_START_LPOS`.
    #[inline]
    fn this_wrap_start(&self, lpos: u64) -> u64 {
        lpos & !self.data_mask()
    }
    /// `DESC_ID_PREV_WRAP(desc_ring, id)`.
    #[inline]
    fn id_prev_wrap(&self, id: u64) -> u64 {
        desc_id(id.wrapping_sub(self.desc_count()))
    }

    /// The block ID header (`struct prb_data_block.id`) — the C
    /// `unsigned long` stored at the block start.
    fn write_block_id(&mut self, begin_lpos: u64, id: u64) {
        let i = self.data_index(begin_lpos);
        self.data[i..i + 8].copy_from_slice(&id.to_le_bytes());
    }
    fn read_block_id(&self, begin_lpos: u64) -> u64 {
        let i = self.data_index(begin_lpos);
        u64::from_le_bytes(self.data[i..i + 8].try_into().unwrap())
    }

    /// `to_blk_size(size)` — data size + ID header, aligned to the ID
    /// size.
    fn to_blk_size(size: usize) -> usize {
        (size + 8 + 7) & !7
    }

    /// `data_check_size`.
    fn data_check_size(&self, size: usize) -> bool {
        if size == 0 {
            return true;
        }
        Self::to_blk_size(size) <= (self.data_size() as usize / 2)
    }

    /// `need_more_space` (`lpos_target - lpos_current - 1 <
    /// DATA_SIZE`, U64-wrap arithmetic).
    fn need_more_space(&self, lpos_current: u64, lpos_target: u64) -> bool {
        lpos_target
            .wrapping_sub(lpos_current)
            .wrapping_sub(1)
            < self.data_size()
    }

    /// `is_blk_wrapped(begin, next)` (the C `data_wraps` helper:
    /// `DATA_WRAPS(begin) != DATA_WRAPS(next - 1)`).
    fn is_blk_wrapped(&self, begin: u64, next: u64) -> bool {
        self.data_wraps(begin) != self.data_wraps(next.wrapping_sub(1))
    }

    /// `get_next_lpos`.
    fn get_next_lpos(&self, lpos: u64, size: usize) -> u64 {
        let next = lpos.wrapping_add(size as u64);
        if !self.is_blk_wrapped(lpos, next) {
            return next;
        }
        // Wrapping data blocks store their data at the beginning.
        self.this_wrap_start(next).wrapping_add(size as u64)
    }

    /// `space_used`.
    fn space_used(&self, begin: u64, next: u64) -> u32 {
        if lpos_dataless(begin) && lpos_dataless(next) {
            return 0;
        }
        if !self.is_blk_wrapped(begin, next) {
            return next.wrapping_sub(begin) as u32;
        }
        (self.data_index(next) as u64 + self.data_size()
            - self.data_index(begin) as u64) as u32
    }

    // -------------------------------------------------------------
    // Descriptor state machine.
    // -------------------------------------------------------------

    /// `desc_read` (reduced): the state query + the blk_lpos/seq copy.
    /// In the single-thread model the pre/post state re-checks always
    /// agree (no concurrent mutation between the reads), so the final
    /// state is returned with a single copy (the C re-check
    /// reduces).
    fn desc_read(&self, id: u64) -> (u64, PrbDesc, u64) {
        let idx = self.desc_index(id);
        let d = self.descs[idx];
        let state = get_desc_state(id, d.state_var);
        let seq = self.infos[idx].seq;
        (state, d, seq)
    }

    /// `desc_make_reusable` — the cmpxchg fires only from finalized
    /// (single-thread).
    fn desc_make_reusable(&mut self, id: u64) {
        let idx = self.desc_index(id);
        if get_desc_state(id, self.descs[idx].state_var) == DESC_FINALIZED {
            self.descs[idx].state_var = desc_sv(id, DESC_REUSABLE);
        }
    }

    /// `desc_make_final` — committed → finalized + last_finalized
    /// update; the cmpxchg only fires from committed.
    fn desc_make_final(&mut self, id: u64) {
        let idx = self.desc_index(id);
        if get_desc_state(id, self.descs[idx].state_var) == DESC_COMMITTED {
            self.descs[idx].state_var = desc_sv(id, DESC_FINALIZED);
            self.desc_update_last_finalized();
        }
    }

    /// `desc_update_last_finalized` — walk forward over directly
    /// following finalized records; the cmpxchg
    /// (`__u64seq_to_ulseq` identity on 64-bit) succeeds directly.
    fn desc_update_last_finalized(&mut self) {
        let old_seq = self.last_finalized_seq;
        let mut finalized_seq = old_seq;
        let mut try_seq = finalized_seq.wrapping_add(1);
        while self._prb_read_valid(&mut try_seq).is_some() {
            finalized_seq = try_seq;
            try_seq = try_seq.wrapping_add(1);
        }
        if finalized_seq != old_seq {
            self.last_finalized_seq = finalized_seq;
        }
    }

    /// `data_make_reusable` — make all descriptors referencing data
    /// blocks in [lpos_begin, lpos_end) reusable; returns the advanced
    /// lpos or `false` (a blocker descriptor: miss/reserved/committed,
    /// or a descriptor whose blk_lpos does not point back).
    fn data_make_reusable(
        &mut self,
        mut lpos_begin: u64,
        lpos_end: u64,
    ) -> Option<u64> {
        while self.need_more_space(lpos_begin, lpos_end) {
            let id = self.read_block_id(lpos_begin);
            let (state, d, _seq) = self.desc_read(id);
            match state {
                DESC_MISS | DESC_RESERVED | DESC_COMMITTED => {
                    return None;
                }
                DESC_FINALIZED => {
                    if d.begin != lpos_begin {
                        return None;
                    }
                    self.desc_make_reusable(id);
                }
                DESC_REUSABLE => {
                    if d.begin != lpos_begin {
                        return None;
                    }
                }
                _ => return None,
            }
            // Advance to the next data block.
            lpos_begin = d.next;
        }
        Some(lpos_begin)
    }

    /// `data_push_tail` — advance the data tail to at least `lpos`,
    /// making crossed descriptors reusable.
    fn data_push_tail(&mut self, lpos: u64) -> bool {
        if lpos_dataless(lpos) {
            return true;
        }
        let tail_lpos = self.tail_lpos;
        if !self.need_more_space(tail_lpos, lpos) {
            return true;
        }
        // The C loop runs at most one more iteration once
        // data_make_reusable succeeds (its internal loop already
        // advances to or beyond @lpos, and the try_cmpxchg succeeds in
        // the single-thread model).
        match self.data_make_reusable(tail_lpos, lpos) {
            Some(next_lpos) => {
                self.tail_lpos = next_lpos;
                true
            }
            None => {
                // C reloads the tail and retries only if another
                // CPU pushed it; single-thread the reload always
                // equals the stale value → failure.
                false
            }
        }
    }

    /// `desc_push_tail` — advance the desc tail by one descriptor,
    /// invalidating its data first (data blocks must be invalidated
    /// before their descriptor).
    fn desc_push_tail(&mut self, tail_id: u64) -> bool {
        let (state, desc, _seq) = self.desc_read(tail_id);
        match state {
            DESC_MISS => {
                // "If the ID is exactly 1 wrap behind the expected, it
                // is in the process of being reserved by another
                // writer": single-thread this cannot occur while this
                // writer holds the reserve attempt; still check the
                // prev-wrap form for faithfulness.
                let sv = self.descs[self.desc_index(tail_id)].state_var;
                return desc_id(sv) != self.id_prev_wrap(tail_id);
            }
            DESC_RESERVED | DESC_COMMITTED => return false,
            DESC_FINALIZED => self.desc_make_reusable(tail_id),
            DESC_REUSABLE => {}
            _ => return false,
        }

        if !self.data_push_tail(desc.next) {
            return false;
        }

        // Check that the next descriptor is ready to become the tail
        // (the C cmpxchg on tail_id always succeeds single-thread).
        let next_id = desc_id(tail_id.wrapping_add(1));
        let (nstate, _d, _s) = self.desc_read(next_id);
        if nstate == DESC_FINALIZED || nstate == DESC_REUSABLE {
            self.tail_id = next_id;
            true
        } else {
            false
        }
    }

    /// `desc_reserve` — advance the head by one, pushing the tail when
    /// the descriptor ring is full.
    fn desc_reserve(&mut self) -> Option<u64> {
        let head_id = self.head_id;
        let id = desc_id(head_id.wrapping_add(1));
        let id_prev_wrap = self.id_prev_wrap(id);

        if id_prev_wrap == self.tail_id
            && !self.desc_push_tail(id_prev_wrap)
        {
            return None;
        }

        // The head_id cmpxchg (→ DESC_SV(id, desc_reserved), i.e. the
        // masked id since desc_reserved == 0): succeeds in ST.
        self.head_id = id;

        // Validate the recycled descriptor (a live consistency check
        // even single-threaded; on failure C's WARN_ON_ONCE(1) returns
        // false with head_id left advanced).
        let prev_state_val = self.descs[self.desc_index(id)].state_var;
        if prev_state_val != 0
            && get_desc_state(id_prev_wrap, prev_state_val)
                != DESC_REUSABLE
        {
            return None;
        }
        self.descs[self.desc_index(id)].state_var =
            desc_sv(id, DESC_RESERVED);
        Some(id)
    }

    /// `data_alloc` — allocate the text data block for descriptor
    /// index `desc_idx`/id `id`. Returns the block DATA offset (byte
    /// index into `data`, just past the ID header) or `None` for the
    /// data-less (FAILED) fallback — the descriptor lpos is updated
    /// either way.
    fn data_alloc(
        &mut self,
        size: usize,
        desc_idx: usize,
        id: u64,
    ) -> Option<usize> {
        if size == 0 {
            // Data blocks are not created for empty lines.
            self.descs[desc_idx].begin = EMPTY_LINE_LPOS;
            self.descs[desc_idx].next = EMPTY_LINE_LPOS;
            return None;
        }
        let size = Self::to_blk_size(size);
        let begin = self.head_lpos;
        let next = self.get_next_lpos(begin, size);

        // Double-check that the used space will not be bigger than the
        // ring buffer (wrapped messages reserve more, see
        // get_next_lpos) and make room.
        if next.wrapping_sub(begin) > self.data_size()
            || !self.data_push_tail(next.wrapping_sub(self.data_size()))
        {
            self.descs[desc_idx].begin = FAILED_LPOS;
            self.descs[desc_idx].next = FAILED_LPOS;
            return None;
        }
        // head_lpos cmpxchg: succeeds in ST.
        self.head_lpos = next;

        let wrapped = self.is_blk_wrapped(begin, next);
        self.write_block_id(begin, id);
        let data_off = if wrapped {
            // Wrapping data blocks store their data at the beginning.
            // "Store the ID on the wrapped block for consistency. The
            // printk_ringbuffer does not actually use it."
            self.write_block_id(0, id);
            8
        } else {
            self.data_index(begin) + 8
        };
        self.descs[desc_idx].begin = begin;
        self.descs[desc_idx].next = next;
        Some(data_off)
    }

    /// `prb_reserve` (the non-cont path). `text_buf_size` = the
    /// reserve size (vprintk_store's reserve_size, incl. the NUL
    /// space). On data-less fallback the record is committed anyway
    /// (the C "If text data allocation fails, a data-less record is
    /// committed" leg) and `None` is returned; a full/failed
    /// descriptor ring is counted in `fail`.
    pub fn prb_reserve(&mut self, text_buf_size: usize) -> Option<Reserved> {
        if !self.data_check_size(text_buf_size) {
            return None;
        }
        let id = match self.desc_reserve() {
            Some(i) => i,
            None => {
                self.fail = self.fail.wrapping_add(1);
                return None;
            }
        };
        let idx = self.desc_index(id);

        // All info fields except @seq are cleared and must be filled
        // in by the writer; @seq determines the new sequence number.
        let seq_old = self.infos[idx].seq;
        self.infos[idx] = PrintkInfo::ZERO;

        // "never been set" == seq 0, except infos[0] (bootstrap hack
        // #1): initialize to the descriptor index, else increment by a
        // full wrap.
        let seq = if seq_old == 0 && idx != 0 {
            idx as u64
        } else {
            seq_old.wrapping_add(self.desc_count())
        };
        self.infos[idx].seq = seq;

        // New data is about to be reserved: finalize the previous
        // descriptor (for seq==0 there is no previous descriptor).
        if seq > 0 {
            self.desc_make_final(desc_id(id.wrapping_sub(1)));
        }

        let data_off = self.data_alloc(text_buf_size, idx, id);
        if text_buf_size != 0 && data_off.is_none() {
            // A data-less record is committed.
            self.descs[idx].state_var = desc_sv(id, DESC_COMMITTED);
            if self.head_id != id {
                self.desc_make_final(id);
            }
            return None;
        }
        Some(Reserved {
            id,
            text_space: self
                .space_used(self.descs[idx].begin, self.descs[idx].next),
        })
    }

    /// The writer's fill between reserve and commit: store the record
    /// text and its info fields (the `r.text_buf` memcpy + the
    /// `r.info->*` assignments of vprintk_store; `info.seq` stays the
    /// ringbuffer-assigned value).
    pub fn fill(&mut self, r: &Reserved, info: &PrintkInfo, text: &[u8]) {
        let idx = self.desc_index(r.id);
        let mut info = *info;
        info.seq = self.infos[idx].seq; // set by the ringbuffer code
        self.infos[idx] = info;
        if text.is_empty() {
            return;
        }
        let begin = self.descs[idx].begin;
        let off = if self.is_blk_wrapped(begin, self.descs[idx].next) {
            8
        } else {
            self.data_index(begin) + 8
        };
        let n = text.len();
        self.data[off..off + n].copy_from_slice(&text[..n]);
    }

    /// `_prb_commit(committed)` + `prb_commit` — the head check
    /// finalizes when a newer record exists.
    pub fn prb_commit(&mut self, r: &Reserved) {
        let idx = self.desc_index(r.id);
        self.descs[idx].state_var = desc_sv(r.id, DESC_COMMITTED);
        if self.head_id != r.id {
            self.desc_make_final(r.id);
        }
    }

    /// `_prb_commit(finalized)` + `desc_update_last_finalized`.
    pub fn prb_final_commit(&mut self, r: &Reserved) {
        let idx = self.desc_index(r.id);
        self.descs[idx].state_var = desc_sv(r.id, DESC_FINALIZED);
        self.desc_update_last_finalized();
    }

    // -------------------------------------------------------------
    // Read side.
    // -------------------------------------------------------------

    /// `desc_read_finalized_seq` — Ok(()) / Gone(-EINVAL) /
    /// Lost(-ENOENT).
    fn desc_read_finalized_seq(
        &self,
        id: u64,
        seq: u64,
    ) -> Result<(), ReadErr> {
        let (state, d, s) = self.desc_read(id);
        if state == DESC_MISS
            || state == DESC_RESERVED
            || state == DESC_COMMITTED
            || s != seq
        {
            return Err(ReadErr::Gone);
        }
        if state == DESC_REUSABLE
            || (d.begin == FAILED_LPOS && d.next == FAILED_LPOS)
        {
            return Err(ReadErr::Lost);
        }
        Ok(())
    }

    /// `get_data` + `copy_data` — locate and copy the record text (up
    /// to `len` bytes, at most `out.len()`).
    fn copy_data(
        &self,
        begin: u64,
        next: u64,
        len: u16,
        out: &mut [u8],
    ) -> Result<(), ReadErr> {
        let (data_off, block_size) = if lpos_dataless(begin)
            && lpos_dataless(next)
        {
            // Records that are just empty lines are valid: get_data
            // returns "" with data_size 0, so copy_data succeeds only
            // for len 0 (0 < len fails the size check below).
            if begin == EMPTY_LINE_LPOS && next == EMPTY_LINE_LPOS {
                if len == 0 {
                    return Ok(());
                }
                return Err(ReadErr::Lost);
            }
            // Data lost, invalid, or otherwise unavailable.
            return Err(ReadErr::Lost);
        } else if !self.is_blk_wrapped(begin, next) {
            // Regular data block: @begin and @next in the same wrap.
            (
                self.data_index(begin) + 8,
                next.wrapping_sub(begin) as usize,
            )
        } else if !self.is_blk_wrapped(
            begin.wrapping_add(self.data_size()),
            next,
        ) {
            // Wrapping data block: @begin is one wrap behind @next.
            (8usize, self.data_index(next))
        } else {
            // Illegal block description (C's WARN_ON_ONCE).
            return Err(ReadErr::Lost);
        };
        // A valid data block will always have an ID and at least 1
        // byte of data.
        if block_size <= 8 {
            return Err(ReadErr::Lost);
        }
        // Subtract block ID space from size to reflect data size.
        let data_size = block_size - 8;
        // copy_data: "Actual cannot be less than expected."
        if data_size < len as usize {
            return Err(ReadErr::Lost);
        }
        // data_size = min(buf_size, len).
        let n = core::cmp::min(out.len(), len as usize);
        if n > 0 {
            out[..n].copy_from_slice(&self.data[data_off..data_off + n]);
        }
        Ok(())
    }

    /// `prb_read` (info + text). `None` arguments probe availability
    /// only (`prb_read_valid_info` / `_prb_read_valid` with r=NULL).
    fn prb_read(
        &self,
        seq: u64,
        info_out: Option<&mut PrintkInfo>,
        text_out: Option<&mut [u8]>,
    ) -> Result<(), ReadErr> {
        // The descriptor is indexed by SEQ; its state_var holds the
        // owning descriptor ID.
        let idx = self.desc_index(seq);
        let id = desc_id(self.descs[idx].state_var);
        self.desc_read_finalized_seq(id, seq)?;
        let info = self.infos[idx];
        let (_state, d, _s) = self.desc_read(id);
        if let Some(io) = info_out {
            *io = info;
        }
        if let Some(t) = text_out {
            self.copy_data(d.begin, d.next, info.text_len, t)?;
        }
        // Ensure the record is still finalized and has the same seq
        // (identical in the single-thread model).
        self.desc_read_finalized_seq(id, seq)
    }

    /// `_prb_read_valid` (the ST loop; the panic skip legs are the
    /// recorded reduction). On success returns Some(seq_read) — the
    /// record actually read (`*seq` is updated).
    fn _prb_read_valid(&mut self, seq: &mut u64) -> Option<u64> {
        loop {
            match self.prb_read(*seq, None, None) {
                Ok(()) => return Some(*seq),
                Err(lost) => {
                    let tail_seq = self.prb_first_seq();
                    if *seq < tail_seq {
                        // Behind the tail: catch up and try again.
                        *seq = tail_seq;
                    } else if lost == ReadErr::Lost {
                        // Record exists, but the data was lost. Skip.
                        *seq = seq.wrapping_add(1);
                    } else {
                        // Non-existent/non-finalized record. Must stop.
                        return None;
                    }
                }
            }
        }
    }

    /// `prb_read_valid` — read the record at/after `seq`.
    pub fn prb_read_valid(
        &mut self,
        mut seq: u64,
    ) -> Option<(u64, PrintkInfo, [u8; LOG_LINE_MAX])> {
        seq = self._prb_read_valid(&mut seq)?;
        let mut info = PrintkInfo::ZERO;
        let mut text = [0u8; LOG_LINE_MAX];
        match self.prb_read(seq, Some(&mut info), Some(&mut text)) {
            Ok(()) => Some((seq, info, text)),
            Err(_) => None,
        }
    }

    /// `prb_first_seq` — the tail descriptor's seq. (ST: the loop's
    /// single read always succeeds — "the tail is _always_ in the
    /// finalized or reusable state".)
    pub fn prb_first_seq(&self) -> u64 {
        let id = self.tail_id;
        self.infos[self.desc_index(id)].seq
    }

    /// `prb_first_valid_seq`.
    pub fn prb_first_valid_seq(&mut self) -> u64 {
        let mut seq = 0u64;
        if self._prb_read_valid(&mut seq).is_none() {
            return 0;
        }
        seq
    }

    /// `prb_next_seq` — the sequence number after the last available
    /// record.
    pub fn prb_next_seq(&mut self) -> u64 {
        let mut seq = self.last_finalized_seq;
        if seq != 0 {
            seq = seq.wrapping_add(1);
        }
        while self._prb_read_valid(&mut seq).is_some() {
            seq = seq.wrapping_add(1);
        }
        seq
    }

    /// `prb_next_reserve_seq` — the sequence number that will be
    /// assigned to the next reserved record.
    pub fn prb_next_reserve_seq(&mut self) -> u64 {
        let last_finalized_seq = self.last_finalized_seq;
        let head_id = self.head_id;

        let lf_idx = self.desc_index(last_finalized_seq);
        let last_finalized_id =
            desc_id(self.descs[lf_idx].state_var);
        let err = self
            .desc_read_finalized_seq(last_finalized_id, last_finalized_seq);
        let last_finalized_id = if err == Err(ReadErr::Gone) {
            if last_finalized_seq == 0 {
                // No record has been finalized or even reserved yet —
                // or the record at index 0 does not exist yet (hack
                // #2). Use the first reserved descriptor's ID for the
                // diff.
                if head_id == desc0_id(self.desc_bits) {
                    return 0;
                }
                desc0_id(self.desc_bits).wrapping_add(1)
            } else {
                // C's "record must have been overwritten. Try
                // again." — impossible between the loads in the
                // single-thread model.
                return 0;
            }
        } else {
            last_finalized_id
        };

        // Diff of known descriptor IDs to compute related sequence
        // numbers (plain unsigned subtract on the ID-space values, as
        // in C).
        let diff = head_id.wrapping_sub(last_finalized_id);
        last_finalized_seq.wrapping_add(diff).wrapping_add(1)
    }

    /// `log_buf_len` (printk.c's global — the text data ring size).
    pub fn log_buf_len(&self) -> usize {
        self.data_size() as usize
    }

    /// `print_log_buf_usage_stats`' figures over this ring:
    /// `descs_count = log_buf_len >> PRB_AVGBITS`;
    /// `meta = descs_count * (sizeof(prb_desc) + sizeof(printk_info))`.
    /// Returns `(data, meta)`.
    pub fn usage_stats(&self) -> (usize, usize) {
        let descs_count = self.log_buf_len() >> PRB_AVGBITS;
        let meta = descs_count
            * (core::mem::size_of::<PrbDesc>()
                + core::mem::size_of::<PrintkInfo>());
        (self.log_buf_len(), meta)
    }

    /// `add_to_rb` (printk.c:1111, the resize copy): reserve in this
    /// (new) ring, copy the record text and the SIX info fields
    /// (text_len/facility/level/flags/ts_nsec/caller_id + dev_info —
    /// NOT seq: the new ring assigns it), final commit. Returns
    /// `prb_record_text_space`, or 0 when the record could not be
    /// stored. `from_seq` must be a record the caller obtained from
    /// `from` (the C caller reads it via `prb_for_each_record` into
    /// `setup_text_buf`; here the source ring is read directly).
    pub fn add_to_rb(
        &mut self,
        from: &PrintkRingbuffer,
        from_seq: u64,
    ) -> usize {
        // C's prb_read pattern: the descriptor at index(seq) holds the
        // record's ID in its state_var.
        let idx = from.desc_index(from_seq);
        let id = desc_id(from.descs[idx].state_var);
        let (state, d, s) = from.desc_read(id);
        if state == DESC_MISS || s != from_seq {
            return 0;
        }
        let info = from.infos[idx];
        let text_len = info.text_len as usize;
        let mut text = [0u8; LOG_LINE_MAX];
        if text_len > LOG_LINE_MAX {
            return 0;
        }
        let r = match self.prb_reserve(text_len) {
            Some(r) => r,
            None => return 0,
        };
        if text_len > 0
            && from
                .copy_data(
                    d.begin,
                    d.next,
                    info.text_len,
                    &mut text[..text_len],
                )
                .is_err()
        {
            // C would still commit the record with a garbage buffer;
            // commit with empty text (data-less) instead — recorded
            // faithful-enough reduction for a case that cannot occur
            // for valid records.
            self.fill(&r, &info, b"");
            self.prb_final_commit(&r);
            return r.text_space as usize;
        }
        self.fill(&r, &info, &text[..text_len]);
        self.prb_final_commit(&r);
        r.text_space as usize
    }
}

// ---------------------------------------------------------------------------
// Console formatting (printk.c): info_print_prefix / print_time /
// record_print_text / suppress_message_printing, and the
// vprintk_store→console_unlock direct-print flush for the single
// boot console.
// ---------------------------------------------------------------------------

/// The console writer sink (the 8250 boot console's `write` callback;
/// CR/LF handling lives in the sink, per the driver's
/// `__serial8250_console_fifo_write` cr_sent state machine).
pub trait ConsoleWrite {
    fn write(&mut self, bytes: &[u8]);
}

/// The per-console reader state: `con->seq` (the seq after the last
/// record printed by this console) and `con->dropped`.
pub struct Console<R: ConsoleWrite> {
    pub seq: u64,
    pub dropped: u64,
    pub writer: R,
}

impl<R: ConsoleWrite> Console<R> {
    pub fn new(writer: R) -> Self {
        Console { seq: 0, dropped: 0, writer }
    }
}

/// The loglevel/time formatting state (`console_loglevel`,
/// `ignore_loglevel`, `printk_time`, and the plain non-extended,
/// non-syslog message format: `console_msg_format` =
/// MSG_FORMAT_NONE).
pub struct LogConsoleCfg {
    pub console_loglevel: u8,
    pub ignore_loglevel: bool,
    pub printk_time: bool,
}

impl Default for LogConsoleCfg {
    fn default() -> Self {
        LogConsoleCfg {
            console_loglevel: CONSOLE_LOGLEVEL_DEFAULT,
            ignore_loglevel: false,
            printk_time: true,
        }
    }
}

/// `suppress_message_printing`: `level >= console_loglevel &&
/// !ignore_loglevel`.
pub fn suppress_message_printing(level: u8, cfg: &LogConsoleCfg) -> bool {
    level >= cfg.console_loglevel && !cfg.ignore_loglevel
}

/// `print_time`: `sprintf(buf, "[%5lu.%06lu]", ts / 1000000000,
/// (ts % 1000000000) / 1000)` — always 14 bytes while secs < 100000
/// (host/boot range; see debug_assert).
pub fn print_time(ts_nsec: u64, out: &mut [u8]) -> usize {
    let secs = ts_nsec / 1_000_000_000;
    let usecs = (ts_nsec % 1_000_000_000) / 1000;
    debug_assert!(secs < 100_000, "boot-era timestamp field width");
    out[0] = b'[';
    dec_right(secs, &mut out[1..6], 5);
    out[6] = b'.';
    dec_zero(usecs, &mut out[7..13], 6);
    out[13] = b']';
    14
}

/// Right-aligned (space-padded) decimal into a fixed `width` field —
/// the `%5lu` seconds field. C sprintf expands past the width for
/// larger values; the boot case never does (debug_assert in
/// print_time), so oversized digit strings keep the LAST `width`
/// digits (unreachable defensive leg).
fn dec_right(v: u64, out: &mut [u8], width: usize) {
    let mut tmp = [0u8; 20];
    let mut i = tmp.len();
    if v == 0 {
        i -= 1;
        tmp[i] = b'0';
    } else {
        let mut x = v;
        while x > 0 {
            i -= 1;
            tmp[i] = b'0' + (x % 10) as u8;
            x /= 10;
        }
    }
    let digits = &tmp[i..];
    let avail = &mut out[..width];
    if digits.len() > width {
        avail[..width].copy_from_slice(&digits[digits.len() - width..]);
    } else {
        let off = width - digits.len();
        avail[..off].fill(b' ');
        avail[off..].copy_from_slice(digits);
    }
}

/// Zero-padded fixed-width decimal — the `%06lu` microseconds field.
fn dec_zero(v: u64, out: &mut [u8], width: usize) {
    let mut dd = [b'0'; 20];
    let mut x = v;
    let mut k = dd.len();
    while k > 0 {
        k -= 1;
        dd[k] = b'0' + (x % 10) as u8;
        x /= 10;
        if x == 0 {
            break;
        }
    }
    let digits = &dd[k..];
    if digits.len() > width {
        out[..width].copy_from_slice(&digits[digits.len() - width..]);
    } else {
        let off = width - digits.len();
        out[..off].fill(b'0');
        out[off..].copy_from_slice(digits);
    }
}

/// `info_print_prefix` (plain console format: syslog=false —
/// `console_msg_format` default; CONFIG_PRINTK_CALLER off —
/// `print_caller` empty): the time prefix plus the single trailing
/// space appended when `time` is true. Returns the prefix length
/// (15 with time, 0 without).
pub fn info_print_prefix(
    info: &PrintkInfo,
    cfg: &LogConsoleCfg,
    out: &mut [u8],
) -> usize {
    let mut len = 0usize;
    if cfg.printk_time {
        len = print_time(info.ts_nsec, out);
    }
    if cfg.printk_time {
        // if (IS_ENABLED(CONFIG_PRINTK_CALLER) || time) { buf[len++] = ' '; }
        out[len] = b' ';
        len += 1;
    }
    let _ = info;
    len
}

/// A fixed-capacity growable byte buffer (the
/// `printk_shared_pbufs.outbuf` analogue: capacity
/// `PRINTK_MESSAGE_MAX`).
pub struct OutBuf {
    buf: [u8; PRINTK_MESSAGE_MAX],
    len: usize,
}

impl OutBuf {
    pub const fn new() -> Self {
        OutBuf { buf: [0; PRINTK_MESSAGE_MAX], len: 0 }
    }
    pub fn clear(&mut self) {
        self.len = 0;
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn push(&mut self, b: u8) {
        if self.len < self.buf.len() {
            self.buf[self.len] = b;
            self.len += 1;
        }
    }
    pub fn extend_from_slice(&mut self, s: &[u8]) {
        for &b in s {
            self.push(b);
        }
    }
    pub fn as_slice(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl Default for OutBuf {
    fn default() -> Self {
        Self::new()
    }
}

/// `record_print_text` (plain console format) over the record text
/// already read from the ring. The in-place C algorithm produces the
/// byte sequence: for each line, prefix + line + '\n'; the trailing
/// newline removed by vprintk_store is re-added exactly once.
/// `out` capacity is the C `buf_size` (`PRINTK_MESSAGE_MAX`); the C
/// truncation arithmetic is mirrored so the return value and written
/// bytes match C for any input. Returns the prepared length.
pub fn record_print_text(
    info: &PrintkInfo,
    text: &[u8],
    cfg: &LogConsoleCfg,
    out: &mut OutBuf,
) -> usize {
    out.clear();
    let buf_size = PRINTK_MESSAGE_MAX;
    let mut prefix = [0u8; 16];
    let prefix_len = info_print_prefix(info, cfg, &mut prefix);

    // text_len: bytes of unprocessed text (C clips text_len to
    // buf_size: text_len ≤ PRINTKRB_RECORD_MAX here).
    let mut text_len = text.len();
    if text_len > buf_size {
        text_len = buf_size;
    }
    let mut text = &text[..text_len];
    let mut len = 0usize;
    let mut truncated = false;

    loop {
        let nl = text[..text_len].iter().position(|&b| b == b'\n');
        let line_len = match nl {
            Some(p) => p,
            None => {
                if truncated {
                    // Drop truncated line(s).
                    break;
                }
                text_len
            }
        };

        // Truncate the text if there is not enough space to add the
        // prefix, a trailing newline and a terminator.
        if len + prefix_len + text_len + 1 + 1 > buf_size {
            if len + prefix_len + line_len + 1 + 1 > buf_size {
                // Drop even the current line if no space.
                break;
            }
            text_len = buf_size - len - prefix_len - 1 - 1;
            truncated = true;
        }

        // C: memmove(text + prefix_len, text, text_len); memcpy(text,
        // prefix, prefix_len); — the in-place compaction means the
        // first `len` bytes of the buffer end up as the concatenation
        // of per-line regions (each later line's prefix is copied to
        // the exact offset the previous line's counted length ends
        // at, overwriting any longer copied region). For a middle
        // line the newline at text[line_len] is part of the copied
        // region; for the last line C sets it explicitly
        // (text[prefix_len + line_len] = '\n' — the trailing newline
        // removed in vprintk_store()). Hence per line: prefix +
        // line + '\n'.
        out.extend_from_slice(&prefix[..prefix_len]);
        out.extend_from_slice(&text[..line_len]);
        out.push(b'\n');

        // len += prefix_len + line_len + 1 (the line's newline, or
        // the final one added above).
        len += prefix_len + line_len + 1;
        debug_assert!(len < buf_size);

        if text_len == line_len {
            // This is the last line.
            break;
        }

        // Advance beyond the related line with its newline.
        text = &text[line_len + 1..];
        text_len -= line_len + 1;
    }
    debug_assert!(out.len() == len);
    len
}

/// The `vprintk_store` shape for a COMPLETE-LINE record with the level
/// pre-parsed by the caller (the recorded-subset contract of this
/// crate revision — see the module header for the LOG_CONT and
/// prefix-parse reductions). `text` is the message text with its
/// trailing newline (the newline is stripped here → LOG_NEWLINE, and
/// re-added by `record_print_text`). `ts_nsec` is the pre-taken
/// `local_clock()` value (vprintk_store grabs the timestamp before
/// reserving). Returns the record's seq, or None when the record was
/// dropped (C's `goto out`).
pub fn vprintk_store(
    rb: &mut PrintkRingbuffer<'_>,
    facility: u8,
    level: u8,
    ts_nsec: u64,
    caller_id: u32,
    text: &[u8],
) -> Option<u64> {
    // printk_sprint: mark and strip a trailing newline.
    let (body, flags) = match text.last() {
        Some(b'\n') => (&text[..text.len() - 1], LOG_NEWLINE),
        _ => (text, 0),
    };
    // The C reserve: vsnprintf(fmt)+1 (NUL space), capped to
    // PRINTKRB_RECORD_MAX; then LOG_CONT merge (out of model).
    let mut reserve_size = body.len() + 1;
    if reserve_size > PRINTKRB_RECORD_MAX {
        reserve_size = PRINTKRB_RECORD_MAX;
    }
    let level = if level == LOGLEVEL_DEFAULT {
        MESSAGE_LOGLEVEL_DEFAULT
    } else {
        level
    };
    // C's `if (dev_info) flags |= LOG_NEWLINE;` — the payload has no
    // dev_printk producers yet (dev_info always None here).

    let r = rb.prb_reserve(reserve_size)?;

    // fill message: the text (truncated to the reserve space:
    // vscnprintf writes at most reserve_size-1 bytes) + info fields.
    let n = core::cmp::min(body.len(), reserve_size - 1);
    let info = PrintkInfo {
        seq: 0, // set by fill() from the ring's assignment
        ts_nsec,
        text_len: n as u16,
        facility,
        flags_level: PrintkInfo::pack_flags_level(
            flags & FLAGS_MASK,
            level & 7,
        ),
        caller_id,
        dev_subsystem: [0; 16],
        dev_device: [0; 48],
    };
    rb.fill(&r, &info, &body[..n]);

    // A message without a trailing newline can be continued (out of
    // model — only complete-line producers here finalize).
    if flags & LOG_NEWLINE != 0 {
        rb.prb_final_commit(&r);
    } else {
        rb.prb_commit(&r);
    }
    Some(rb.infos[rb.desc_index(r.id)].seq)
}

/// The `vprintk_emit → legacy_direct console_unlock →
/// console_flush_all → console_emit_next_record` synchronous flush for
/// the single boot console: prints every record at/after `con.seq`
/// through the reader + suppress filter + `record_print_text`,
/// updating `con.seq`/`con.dropped` exactly as C. (The payload calls
/// this after each store; the console never blocks.)
pub fn console_flush(
    rb: &mut PrintkRingbuffer<'_>,
    con: &mut Console<impl ConsoleWrite>,
    cfg: &LogConsoleCfg,
) {
    let mut outbuf = OutBuf::new();
    loop {
        // printk_get_next_message: dropped = actual - requested (the
        // reader catches up over dropped/lost records internally).
        let requested = con.seq;
        let mut seq = requested;
        // printk_get_next_message: "Returns false if no record is
        // available."
        let Some(seq_read) = rb._prb_read_valid(&mut seq) else {
            break;
        };
        con.dropped =
            con.dropped.wrapping_add(seq_read.wrapping_sub(requested));
        con.seq = seq_read.wrapping_add(1);

        let mut info = PrintkInfo::ZERO;
        let mut text = [0u8; LOG_LINE_MAX];
        if rb.prb_read(seq_read, Some(&mut info), Some(&mut text)).is_err()
        {
            // C re-reads and bails on a race; ST unreachable.
            continue;
        }

        // printk_get_next_message: "Skip records that are not forced
        // to be printed on consoles and that have a level above the
        // console loglevel." (may_suppress=true; LOG_FORCE_CON is
        // never set by the payload producers.) A suppressed record
        // keeps outbuf_len 0 → the "formatted length 0" skip below
        // (seq already advanced).
        let force_con = info.flags() & LOG_FORCE_CON != 0;
        let mut len = 0usize;
        if force_con || !suppress_message_printing(info.level(), cfg) {
            len = record_print_text(
                &info,
                &text[..core::cmp::min(info.text_len as usize, LOG_LINE_MAX)],
                cfg,
                &mut outbuf,
            );
        }

        // "Skip messages of formatted length 0." (seq already
        // advanced above.)
        if len == 0 {
            continue;
        }
        con.writer.write(outbuf.as_slice());
    }
}

// ---------------------------------------------------------------------------
// setup_log_buf layer (printk.c) — the resize decision functions over
// the static ring and the cmdline-parsed resize request.
// ---------------------------------------------------------------------------

/// `log_buf_add_cpu` (printk.c:1074-1105): `Some(new_len)` when the
/// per-CPU contribution forces a resize of the STATIC
/// `__LOG_BUF_LEN`-sized ring; `None` (the default boot with
/// `CONFIG_NR_CPUS=64`, 4 possible CPUs: cpu_extra = 3 * 4096 = 12288
/// ≤ 262144/2 → return). The three `pr_info` lines C prints before
/// `log_buf_len_update(cpu_extra + __LOG_BUF_LEN)` belong to the
/// resize leg.
pub fn log_buf_add_cpu(possible_cpus: usize) -> Option<usize> {
    if possible_cpus == 1 {
        return None;
    }
    let cpu_extra = (possible_cpus - 1) * LOG_CPU_MAX_BUF_LEN;
    // "by default this will only continue through for large > 64 CPUs"
    if cpu_extra <= LOG_BUF_LEN / 2 {
        return None;
    }
    log_buf_len_update(cpu_extra + LOG_BUF_LEN)
}

/// `log_buf_len_update` (printk.c:1039-1056, the 2G cap pr_err line
/// excluded — a cmdline larger than 2G is a user error): `Some(size)`
/// when the (pow-of-two rounded) request exceeds the current
/// `log_buf_len`.
pub fn log_buf_len_update(requested: usize) -> Option<usize> {
    if requested == 0 {
        return None;
    }
    let mut size = requested;
    if size > LOG_BUF_LEN_MAX {
        size = LOG_BUF_LEN_MAX;
    }
    size = size.next_power_of_two();
    if size > LOG_BUF_LEN {
        Some(size)
    } else {
        None
    }
}
