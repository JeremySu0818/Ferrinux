// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
#![forbid(unsafe_code)]

//! Ferrinux in-tree Rust e820 memory-map processing.
//!
//! Baseline-semantics mirror of the early-boot subset of
//! `arch/x86/kernel/e820.c` from the pinned reference tree
//! (Linux stable v7.3.9, commit `d88db0afbbce`):
//!
//! - [`append`]      — `__e820__range_add` / `e820__range_add` (e820.c:165-188)
//!                     and `append_e820_table` (e820.c:449-473)
//! - [`sanitize`]    — `e820__update_table` (e820.c:344-446) with
//!                     `cpcompare` (e820.c:309-325) and
//!                     `e820_type_mergeable` (e820.c:329-342)
//! - [`fallback`]    — the no-e820 fallback map of
//!                     `e820__memory_setup_default` (e820.c:1244-1259)
//! - [`setup`]       — the `e820__memory_setup_default` composition
//!                     (e820.c:1234-1265), minus the kexec/firmware table
//!                     copies and the print (the payload's protocol layer
//!                     prints; see docs/design/x86-memory-slice.md §3.2).
//!
//! Design note: `docs/design/x86-memory-slice.md` (M-B.5a). Every mirror
//! decision carries its baseline citation in-line. Differential
//! verification: `tools/oracle/e820/` (frozen-baseline C oracle) +
//! the QEMU-map golden differential in `tests/e820_tests.rs`.
//!
//! Storage model: the baseline's `__initdata` statics (change_point_list,
//! change_point, overlap_list, new_entries — e820.c:304-307) are mirrored
//! as CALLER-PROVIDED scratch ([`sanitize::UpdateScratch`]), keeping this
//! crate `forbid(unsafe_code)` and free of global state. Single-threaded
//! early-boot use is a caller invariant (documented per function).

pub mod append;
pub mod fallback;
pub mod sanitize;
pub mod setup;
pub mod trim;
pub mod types;

pub use append::{
    append_e820_table, format_table_full, range_add, AppendError, TABLE_FULL_MSG_MAX,
};
pub use fallback::{build_fallback_map, HIGH_MEMORY, LOWMEMSIZE};
pub use sanitize::{e820_type_mergeable, update_table, Cp, UpdateOutcome, UpdateScratch};
pub use setup::memory_setup_default;
pub use trim::{range_remove, range_update, trim_bios_range, BIOS_BEGIN, BIOS_END, PAGE_SIZE};
pub use types::*;