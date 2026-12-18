// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
#![forbid(unsafe_code)]

//! Ferrinux in-tree Rust zeropage (`boot_params`) processing.
//!
//! Baseline-semantics mirror of `sanitize_boot_params`
//! (`arch/x86/include/asm/bootparam_utils.h:38-96`, frozen tree v7.3.9
//! `d88db0afbbce`) — the zeropage hygiene step that resolves tracked
//! deviation #1 (the M-B.2 fail-loud sentinel check). Design note:
//! `docs/design/x86-memory-slice.md` §3.1/§4 (M-B.5b).
//!
//! Baseline semantics:
//! - Gate: `if (boot_params->sentinel)` — the sentinel byte at 0x1ef
//!   (bootparam.h:143-154; the boot spec sets it to 0xff in the setup
//!   image; a spec-compliant bootloader copies ONLY `setup_header` into
//!   a clean buffer, leaving the sentinel 0).
//! - On gate: the WHOLE 4096-byte struct is rebuilt — a zeroed scratch
//!   receives the 20-field preserve list (bootparam_utils.h:60-80,
//!   order = `to_save[]`), then the scratch is copied back. Net effect:
//!   every byte keeps its value IFF it lies in a preserve range, else
//!   zero. (The preserve ranges are pairwise disjoint and in-bounds —
//!   verified in tests; the in-place equivalent "zero non-preserved
//!   bytes" is exact.)
//! - Idempotence: the sentinel (0x1ef) is NOT preserved, so the first
//!   pass zeroes it and every later pass no-ops. The baseline calls
//!   sanitize at head64.c:206 (x86_64_start_kernel), misc.c:422
//!   (decompressor) and pgtable_64.c:110 — multiple passes are expected.
//!
//! Consequences recorded (mirror faithfully, do not "fix" — design note
//! §3.1): when the sentinel fires, fields NOT preserved are zeroed —
//! including kbd_status (0x1eb), acpi_rsdp_addr (0x070),
//! ext_ramdisk_image/size (0x0c0/0x0c4) and ext_cmd_line_ptr (0x0c8 —
//! outside `hdr`, which starts at 0x1f1). A broken bootloader therefore
//! loses initrd/cmdline-ext locations. That is baseline behavior.
//!
//! Differential verification: `tools/oracle/bootparam/` — the REAL
//! frozen `bootparam_utils.h` + `bootparam.h` (uapi) compiled host-side
//! against stub `linux/types.h`/`linux/ioctl.h`; full 4096-byte result
//! comparison per scenario.

/// `sizeof(struct boot_params)` — 0x1000 = 4096 (bootparam.h:116-163;
/// arithmetic verified in docs/design/x86-memory-slice.md §3.1: eddbuf
/// 6×36 ends 0xdd8, `_pad9[276]` → 0xeec, + 276 = 0x1000).
pub const BOOT_PARAMS_SIZE: usize = 0x1000;

/// Sentinel byte offset (bootparam.h:143-154: `__u8 sentinel; /* 0x1ef */`).
pub const SENTINEL_OFFSET: usize = 0x1ef;

/// The preserve list — `to_save[]` in bootparam_utils.h:60-80 (order
/// preserved for auditability; semantics are order-independent because
/// the ranges are disjoint). Offsets/sizes: bootparam.h:117-163 field
/// comments + struct definitions; the oracle differential (real
/// `offsetof`/`sizeof` via `BOOT_PARAM_PRESERVE`) verifies every entry.
///
/// | # | field                       | off   | len  |
/// |---|-----------------------------|-------|------|
/// | 1 | screen_info                 | 0x000 | 64   |
/// | 2 | apm_bios_info               | 0x040 | 20   |
/// | 3 | tboot_addr                  | 0x058 | 8    |
/// | 4 | ist_info                    | 0x060 | 16   |
/// | 5 | hd0_info                    | 0x080 | 16   |
/// | 6 | hd1_info                    | 0x090 | 16   |
/// | 7 | sys_desc_table              | 0x0a0 | 16   |
/// | 8 | olpc_ofw_header             | 0x0b0 | 16   |
/// | 9 | efi_info                    | 0x1c0 | 32   |
/// | 10| alt_mem_k                   | 0x1e0 | 4    |
/// | 11| scratch                     | 0x1e4 | 4    |
/// | 12| e820_entries                | 0x1e8 | 1    |
/// | 13| eddbuf_entries              | 0x1e9 | 1    |
/// | 14| edd_mbr_sig_buf_entries    | 0x1ea | 1    |
/// | 15| edd_mbr_sig_buffer         | 0x290 | 64   |
/// | 16| secure_boot                 | 0x1ec | 1    |
/// | 17| hdr                         | 0x1f1 | 123  |
/// | 18| e820_table                  | 0x2d0 | 2560 |
/// | 19| eddbuf                      | 0xd00 | 492  |
/// | 20| cc_blob_address             | 0x13c | 4    |
pub const PRESERVE_LIST: [(usize, usize); 20] = [
    (0x000, 64),   // screen_info
    (0x040, 20),   // apm_bios_info
    (0x058, 8),    // tboot_addr
    (0x060, 16),   // ist_info
    (0x080, 16),   // hd0_info
    (0x090, 16),   // hd1_info
    (0x0a0, 16),   // sys_desc_table
    (0x0b0, 16),   // olpc_ofw_header
    (0x1c0, 32),   // efi_info
    (0x1e0, 4),    // alt_mem_k
    (0x1e4, 4),    // scratch
    (0x1e8, 1),    // e820_entries
    (0x1e9, 1),    // eddbuf_entries
    (0x1ea, 1),    // edd_mbr_sig_buf_entries
    (0x290, 64),   // edd_mbr_sig_buffer
    (0x1ec, 1),    // secure_boot
    (0x1f1, 123),  // hdr
    (0x2d0, 2560), // e820_table
    (0xd00, 492),  // eddbuf (EDDMAXNR=6 × sizeof(struct edd_info)=82;
                   //   ends 0xeec — the C oracle caught the initial
                   //   wrong 216; see design note §3.1 correction)
    (0x13c, 4),    // cc_blob_address
];

/// Is byte `i` inside a preserve range?
fn in_preserve(i: usize) -> bool {
    PRESERVE_LIST.iter().any(|&(off, len)| i >= off && i < off + len)
}

/// Rebuild the zeropage when the sentinel is set (mirror of
/// `sanitize_boot_params`, bootparam_utils.h:38-96).
///
/// `bp` must be exactly [`BOOT_PARAMS_SIZE`] bytes (the fixed struct —
/// the type system enforces it). Caller invariant: single-threaded
/// early boot.
pub fn sanitize(bp: &mut [u8; BOOT_PARAMS_SIZE]) {
    // Compile-time audit of the preserve table: in-bounds. (Disjointness
    // is verified by the runtime check below + the oracle differential.)
    const {
        let mut i = 0;
        while i < PRESERVE_LIST.len() {
            assert!(PRESERVE_LIST[i].0 + PRESERVE_LIST[i].1 <= BOOT_PARAMS_SIZE);
            i += 1;
        }
    }

    // bootparam_utils.h:56: `if (boot_params->sentinel) { ... }`
    if bp[SENTINEL_OFFSET] == 0 {
        return;
    }

    // Baseline (bootparam_utils.h:57-93): zeroed scratch <- preserve
    // fields <- whole scratch back into boot_params. The preserve
    // ranges are pairwise disjoint (audit below), so the exact
    // in-place equivalent is: zero every non-preserved byte.
    debug_assert_disjoint();
    for i in 0..BOOT_PARAMS_SIZE {
        if !in_preserve(i) {
            bp[i] = 0;
        }
    }
}

/// Pairwise-disjointness audit of the preserve table (debug builds;
/// the table is a const literal — the oracle differential is the
/// release-grade check that the offsets/sizes match the real
/// `offsetof`/`sizeof` values).
fn debug_assert_disjoint() {
    let mut i = 0;
    while i < PRESERVE_LIST.len() {
        let mut j = i + 1;
        while j < PRESERVE_LIST.len() {
            let (a_off, a_len) = PRESERVE_LIST[i];
            let (b_off, b_len) = PRESERVE_LIST[j];
            let a_end = a_off + a_len;
            let b_end = b_off + b_len;
            // disjoint iff a_end <= b_off || b_end <= a_off
            assert!(a_end <= b_off || b_end <= a_off,
                "preserve ranges {} and {} overlap", i, j);
            j += 1;
        }
        i += 1;
    }
}