//! `kernel/exit.c` `check_stack_usage` (pinned v7.3.9,
//! CONFIG_DEBUG_STACK_USAGE) + `stack_not_used`
//! (arch/x86/kernel/process.c).
//!
//! `check_stack_usage` runs from `do_exit`: it computes
//! `free = stack_not_used(current)` — the distance from
//! the stack bottom to the deepest word ever touched,
//! found by scanning the pattern-filled stack — and, when
//! `free` beats the static `lowest_to_date` (initialized
//! to `THREAD_SIZE`), prints
//! `"%s (%d) used greatest stack depth: %lu bytes left"`
//! and updates the low-water mark.
//!
//! Honest absence: Ferrinux has no task exit path yet
//! (no fork/kworker threads), so the payload measures its
//! own BSP boot stack through this tracker at the f26b
//! seam. The report therefore names the BSP task
//! (`init`, pid 1) instead of the first exiting kworker
//! the reference kernel reports — a documented
//! measurement-class deviation, to be re-earned from a
//! real `do_exit` when the task substrate lands.

#![no_std]

/// x86_64 `THREAD_SIZE` (16 KiB).
pub const THREAD_SIZE: u64 = 16 * 1024;
/// The stack pattern (asm/stack-protector convention).
pub const STACK_PATTERN: u64 = 0xDEADBEEFDEADBEEF;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StackUsageReport {
    pub comm: [u8; 16],
    pub comm_len: usize,
    pub pid: u32,
    pub free_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct StackUsageTracker {
    /// `lowest_to_date` (exit.c:856), initialized to THREAD_SIZE.
    pub lowest_to_date: u64,
    pub reports: usize,
}

impl Default for StackUsageTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl StackUsageTracker {
    pub const fn new() -> Self {
        StackUsageTracker {
            lowest_to_date: THREAD_SIZE,
            reports: 0,
        }
    }

    /// Seed `lowest_to_date` with the stack's own size
    /// (C initializes it to THREAD_SIZE because that is
    /// the stack size; the payload's unified boot stack
    /// is 64 KiB, so its effective size seeds the mark).
    pub const fn with_stack_size(size: u64) -> Self {
        StackUsageTracker {
            lowest_to_date: size,
            reports: 0,
        }
    }

    /// `check_stack_usage` (exit.c:853): only a strictly
    /// lower free count than the low-water mark reports.
    pub fn check_stack_usage(
        &mut self,
        comm: &[u8],
        pid: u32,
        free: u64,
    ) -> Option<StackUsageReport> {
        if free >= self.lowest_to_date {
            return None;
        }
        self.lowest_to_date = free;
        self.reports += 1;
        let mut r = StackUsageReport {
            comm: [0; 16],
            comm_len: 0,
            pid,
            free_bytes: free,
        };
        let n = comm.len().min(15);
        r.comm[..n].copy_from_slice(&comm[..n]);
        r.comm_len = n;
        Some(r)
    }
}

/// `stack_not_used` (kernel/exit.c:804, !STACK_GROWSUP):
/// scan upward from the stack base (`end_of_stack`) for
/// the first word that differs from the untouched
/// pattern — that word is the deepest use, and the bytes
/// below it are the free (never-touched) bottom of the
/// stack. Returns the free byte count (offset of the
/// first non-pattern word), or the full span when the
/// stack is untouched.
///
/// # Safety
/// `[base, top)` must be a readable, 8-byte-aligned
/// stack region; the caller guarantees the pattern fill.
pub unsafe fn probe_stack_not_used(base: *const u8, top: *const u8) -> u64 {
    let mut p = base;
    while p < top {
        // SAFETY: [base, top) is the boot stack, readable.
        if unsafe { core::ptr::read_unaligned(p as *const u64) } != STACK_PATTERN {
            return p as usize as u64 - base as usize as u64;
        }
        p = p.add(8);
    }
    top as usize as u64 - base as usize as u64
}
