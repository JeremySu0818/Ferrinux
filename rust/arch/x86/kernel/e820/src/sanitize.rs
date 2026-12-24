// SPDX-License-Identifier: GPL-2.0-only
//! e820 sanitize/merge — mirror of `e820__update_table`
//! (arch/x86/kernel/e820.c:344-446), `cpcompare` (:309-325) and
//! `e820_type_mergeable` (:329-342).
//!
//! Baseline algorithm (design note docs/design/x86-memory-slice.md §3.2):
//! 1. `nr_entries < 2` → return -1, table UNTOUCHED (a single entry is
//!    never merged/sorted).
//! 2. `BUG_ON(nr_entries > max_nr_entries)`.
//! 3. Per-entry overflow bail: `addr + size < addr` (wrapping u64) →
//!    return -1, table untouched.
//! 4. Change points: for every NON-EMPTY entry (size != 0), a start
//!    point (addr = entry->addr) and an end point (addr = entry->addr +
//!    entry->size), both referencing the entry.
//! 5. Sort the change points by address; equal addresses: an END marker
//!    (`cp->addr != cp->entry->addr`) sorts GREATER than a start marker
//!    (cpcompare, e820.c:309-325). Two markers of the same kind at the
//!    same address compare equal.
//! 6. Sweep: start marker → push entry onto the overlap list; end
//!    marker → remove the entry (scan, swap-with-last, decrement —
//!    e820.c:396-406, including the no-break scan). `current_type` =
//!    MAX type over the overlap list ("larger value takes precedence",
//!    e820.c:408-413).
//! 7. Emit rule (e820.c:418-434): if `current_type != last_type ||
//!    !e820_type_mergeable(current_type)`: close the previous segment
//!    (size = cp->addr - last_addr; skip if zero; bounds check
//!    `++new_nr_entries >= max_nr_entries` → break, discarding the
//!    remaining change points); if current_type nonzero, open a new
//!    segment at cp->addr.
//! 8. Copy new_entries back over entries; nr_entries = new_nr_entries;
//!    return 0.
//!
//! Tie-order invariance: the overlap resolution is set-based (max over
//! the list; removal by identity), and every emit uses only cp->addr
//! (equal for tied change points) — so the relative order of
//! equal-comparing change points cannot affect the result. The baseline
//! uses lib/sort.c (unstable hybrid); this mirror uses a STABLE
//! insertion sort, which is deterministic and satisfies the same strict
//! weak ordering. The C-oracle differential (tools/oracle/e820/) runs
//! adversarial same-address scenarios against the REAL lib/sort.c to
//! verify this empirically rather than by argument.
//!
//! Performance note: insertion sort is O(n²) worst case (n ≤ 2*320 =
//! 640 change points); firmware maps are near-sorted (append order), so
//! the common case is near-linear. Clarity-first, same trade-off as
//! decompress-gz; optimization path recorded for later slices.

use crate::types::E820Entry;
use crate::types::E820Type;
use crate::types::E820_MAX_ENTRIES;

/// One change point — mirror of `struct change_member` (e820.c:300-303).
/// The baseline stores an entry POINTER; this mirror stores the entry
/// INDEX (safe, no unsafe; the entries slice outlives the sweep).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cp {
    pub addr: u64,
    pub entry_idx: u32,
}

/// Caller-provided scratch mirroring the baseline `__initdata` statics
/// (e820.c:304-307): change_point_list (2*E820_MAX_ENTRIES),
/// overlap_list (E820_MAX_ENTRIES), new_entries (E820_MAX_ENTRIES).
/// Fixed-size like the baseline statics (they are not parameterized);
/// the sweep requires `entries.len() <= E820_MAX_ENTRIES`.
pub struct UpdateScratch {
    pub cps: [Cp; 2 * E820_MAX_ENTRIES],
    pub overlap: [u32; E820_MAX_ENTRIES],
    pub new_entries: [E820Entry; E820_MAX_ENTRIES],
}

impl UpdateScratch {
    /// Zeroed scratch (baseline statics are __initdata = zero at boot).
    pub const fn new() -> Self {
        Self {
            cps: [Cp {
                addr: 0,
                entry_idx: 0,
            }; 2 * E820_MAX_ENTRIES],
            overlap: [0; E820_MAX_ENTRIES],
            new_entries: [E820Entry {
                addr: 0,
                size: 0,
                r#type: 0,
            }; E820_MAX_ENTRIES],
        }
    }
}

impl Default for UpdateScratch {
    fn default() -> Self {
        Self::new()
    }
}

/// Outcome of [`update_table`], mirroring the baseline int return:
/// - `Skipped` ↔ -1 (nr < 2, or overflow bail): table UNTOUCHED.
/// - `Done(new_nr)` ↔ 0 (sanitized; `entries[..new_nr]` overwritten,
///   the caller's nr becomes `new_nr`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UpdateOutcome {
    Skipped,
    Done { new_nr: u32 },
}

/// Can two consecutive entries of this type be merged? (mirror of
/// `e820_type_mergeable`, e820.c:329-342: PRAM and SOFT_RESERVED may
/// indicate distinct platform ranges — NUMA node, protection domain,
/// performance domain — and are NOT merged; everything else is.)
pub fn e820_type_mergeable(r#type: E820Type) -> bool {
    if r#type == crate::types::E820_TYPE_PRAM {
        return false;
    }
    if r#type == crate::types::E820_TYPE_SOFT_RESERVED {
        return false;
    }
    true
}

/// cpcompare mirror (e820.c:309-325): `cmp(a, b)` is the Sign of the
/// baseline's three-way comparison. Address dominates; equal addresses:
/// the END marker (`cp.addr != entries[cp.entry_idx].addr`) is GREATER.
fn cp_cmp(a: Cp, b: Cp, entries: &[E820Entry]) -> core::cmp::Ordering {
    if a.addr != b.addr {
        return if a.addr > b.addr {
            core::cmp::Ordering::Greater
        } else {
            core::cmp::Ordering::Less
        };
    }
    // e820.c:323: (ap->addr != ap->entry->addr) - (bp->addr != bp->entry->addr)
    let a_end = (a.addr != entries[a.entry_idx as usize].addr) as i32;
    let b_end = (b.addr != entries[b.entry_idx as usize].addr) as i32;
    a_end.cmp(&b_end)
}

/// Sanitize/merge an e820 table in place (mirror of `e820__update_table`,
/// e820.c:344-446). See the module docs for the algorithm and the
/// tie-order invariance argument.
///
/// Caller invariants: single-threaded early boot; `entries.len()` is the
/// table capacity (`max_nr_entries` in baseline terms),
/// `(nr as usize) <= entries.len()`, and `entries.len() <=
/// E820_MAX_ENTRIES` (the scratch arrays are fixed-size, mirroring the
/// baseline statics).
pub fn update_table(
    entries: &mut [E820Entry],
    nr: u32,
    scratch: &mut UpdateScratch,
) -> UpdateOutcome {
    let max_nr_entries = entries.len();

    // e820.c:352-353: "If there's only one memory region, don't bother".
    if nr < 2 {
        return UpdateOutcome::Skipped;
    }

    // e820.c:355: BUG_ON(table->nr_entries > max_nr_entries). Unreachable
    // by construction (range_add caps appends at the table size; the
    // fallback resets nr to 0 and adds 2). panic! mirrors the BUG die
    // semantics — fail loud if the invariant is ever violated.
    if (nr as usize) > max_nr_entries {
        panic!("e820: BUG_ON(nr_entries > max_nr_entries)");
    }

    // e820.c:358-362: bail out on unreasonable addresses (wrapping u64
    // addition — baseline kernel arithmetic wraps).
    for e in &entries[..nr as usize] {
        if e.addr.wrapping_add(e.size) < e.addr {
            return UpdateOutcome::Skipped;
        }
    }

    // e820.c:365-380: record change points, omitting empty regions.
    // (Baseline: change_point[chg_idx]->addr = X; change_point[chg_idx++]->entry = Y;
    //  — consecutive slots, each cp referencing its entry.)
    let mut chg_idx = 0usize;
    for (i, e) in entries.iter().enumerate().take(nr as usize) {
        if e.size != 0 {
            scratch.cps[chg_idx] = Cp {
                addr: e.addr,
                entry_idx: i as u32,
            };
            chg_idx += 1;
            scratch.cps[chg_idx] = Cp {
                addr: e.addr.wrapping_add(e.size),
                entry_idx: i as u32,
            };
            chg_idx += 1;
        }
    }
    let chg_nr = chg_idx;

    // e820.c:383: sort(change_point, chg_nr, ..., cpcompare, NULL).
    // Stable insertion sort (tie-order invariance: module docs).
    let mut i = 1usize;
    while i < chg_nr {
        let mut j = i;
        while j > 0
            && cp_cmp(scratch.cps[j - 1], scratch.cps[j], entries) == core::cmp::Ordering::Greater
        {
            scratch.cps.swap(j - 1, j);
            j -= 1;
        }
        i += 1;
    }

    // e820.c:386-390: overlap sweep state.
    let mut overlap_entries = 0usize;
    let mut new_nr_entries = 0usize;
    let mut last_type: E820Type = 0;
    let mut last_addr: u64 = 0;

    // e820.c:393-434: loop through change points.
    for chg in 0..chg_nr {
        let cp = scratch.cps[chg];
        let cp_entry_addr = entries[cp.entry_idx as usize].addr;

        if cp.addr == cp_entry_addr {
            // e820.c:395-398: start marker — add to the overlap list.
            scratch.overlap[overlap_entries] = cp.entry_idx;
            overlap_entries += 1;
        } else {
            // e820.c:400-406: end marker — remove the entry (scan,
            // swap-with-last, decrement). The baseline scan does NOT
            // break after a match; mirrored exactly (pointers/indices
            // are distinct per entry, so the continued scan is inert).
            for idx in 0..overlap_entries {
                if scratch.overlap[idx] == cp.entry_idx {
                    scratch.overlap[idx] = scratch.overlap[overlap_entries - 1];
                }
            }
            overlap_entries -= 1;
        }

        // e820.c:408-413: current_type = max over the overlap list
        // ("larger value takes precedence -- 1=usable, 2,3,4,4+=unusable").
        let mut current_type: E820Type = 0;
        for idx in 0..overlap_entries {
            let t = entries[scratch.overlap[idx] as usize].r#type;
            if t > current_type {
                current_type = t;
            }
        }

        // e820.c:418-434: emit rule.
        if current_type != last_type || !e820_type_mergeable(current_type) {
            if last_type != 0 {
                // Close the previous segment. NOTE: the baseline writes
                // .size into new_entries[new_nr_entries] BEFORE the
                // bounds check, and skips the increment when the size is
                // zero — mirrored exactly (the .size slot is later
                // overwritten by the close event of the segment that
                // reuses it; see design note §3.2 trace).
                scratch.new_entries[new_nr_entries].size = cp.addr - last_addr;
                if scratch.new_entries[new_nr_entries].size != 0 {
                    // e820.c:424-426: no more space? break (discard the
                    // remaining change points).
                    new_nr_entries += 1;
                    if new_nr_entries >= max_nr_entries {
                        break;
                    }
                }
            }
            if current_type != 0 {
                // Open a new segment. The baseline writes .addr/.type
                // here and .size at the segment's close event.
                scratch.new_entries[new_nr_entries].addr = cp.addr;
                scratch.new_entries[new_nr_entries].r#type = current_type;
                last_addr = cp.addr;
            }
            last_type = current_type;
        }
    }

    // e820.c:437-439: copy the new entries into the original location.
    entries[..new_nr_entries].copy_from_slice(&scratch.new_entries[..new_nr_entries]);

    UpdateOutcome::Done {
        new_nr: new_nr_entries as u32,
    }
}
