// SPDX-License-Identifier: GPL-2.0-only
//! Core e820 types — mirror of the baseline uapi/kernel definitions.
//!
//! Citations (frozen tree, v7.3.9 `d88db0afbbce`):
//! - Type enum values: `arch/x86/include/asm/e820/types.h:10-38`
//!   (RAM=1, RESERVED=2, ACPI=3, NVS=4, UNUSABLE=5, PMEM=7, PRAM=12,
//!   SOFT_RESERVED=0xefffffff).
//! - `struct boot_e820_entry` (the zeropage/uapi entry):
//!   `arch/x86/include/uapi/asm/setup_data.h:45-49` — packed
//!   `{__u64 addr; __u64 size; __u32 type;}` = 20 bytes. The kernel-side
//!   `struct e820_entry` (types.h:47-50) is the same layout, also packed.
//!   M-B.2 established the 20-byte packed stride as the uapi ABI
//!   (e820.c `BUILD_BUG_ON(sizeof(struct boot_e820_entry) != 20)` at
//!   e820.c:1279; baseline memory.c:22/28 uses sizeof = 20).
//! - Table sizes: `E820_MAX_ENTRIES_ZEROPAGE` = 128
//!   (arch/x86/include/uapi/asm/bootparam.h:108); kernel table
//!   `E820_MAX_ENTRIES = E820_MAX_ENTRIES_ZEROPAGE + 3*MAX_NUMNODES`
//!   (types.h:80). MAX_NUMNODES = 1 << NODES_SHIFT
//!   (include/linux/nodemask_types.h:13); the reference defconfig has
//!   CONFIG_NUMA=y, CONFIG_NODES_SHIFT=6
//!   (builds/defconfig-20261217T021654Z/.config) → MAX_NUMNODES = 64 →
//!   E820_MAX_ENTRIES = 128 + 192 = 320. The C oracle harness pins this
//!   under the real config semantics.

/// Baseline e820 type values (types.h:10-38). The kernel compares types
/// numerically ("larger value takes precedence", e820.c:408-411), so the
/// values — not just the names — are part of the mirrored semantics.
pub type E820Type = u32;

pub const E820_TYPE_RAM: E820Type = 1;
pub const E820_TYPE_RESERVED: E820Type = 2;
pub const E820_TYPE_ACPI: E820Type = 3;
pub const E820_TYPE_NVS: E820Type = 4;
pub const E820_TYPE_UNUSABLE: E820Type = 5;
pub const E820_TYPE_PMEM: E820Type = 7;
/// Non-standardized ADR/NVDIMM persistent region (types.h:18-29).
pub const E820_TYPE_PRAM: E820Type = 12;
/// EFI_MEMORY_SP translation (types.h:31-37).
pub const E820_TYPE_SOFT_RESERVED: E820Type = 0xefffffff;

/// One e820 map entry — packed 20-byte uapi/kernel layout.
///
/// `#[repr(C, packed)]` is load-bearing: the baseline struct is
/// `__attribute__((packed))` (setup_data.h:49, types.h:50), giving a
/// 20-byte stride and align-1. A padded repr would silently change the
/// stride (the M-B.1 24-byte-stride defect class — see PROGRESS.md
/// M-B.2). Field order matches the baseline: addr, size, type.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(C, packed)]
pub struct E820Entry {
    pub addr: u64,
    pub size: u64,
    pub r#type: E820Type,
}

/// Packed stride of [`E820Entry`] — must stay 20 (uapi ABI).
pub const E820_ENTRY_SIZE: usize = 20;

const _: () = assert!(core::mem::size_of::<E820Entry>() == E820_ENTRY_SIZE);
const _: () = assert!(core::mem::align_of::<E820Entry>() == 1);

/// Zeropage e820 table capacity (bootparam.h:108).
pub const E820_MAX_ENTRIES_ZEROPAGE: usize = 128;

/// defconfig NODES_SHIFT (CONFIG_NODES_SHIFT=6, reference .config).
pub const NODES_SHIFT: usize = 6;

/// MAX_NUMNODES = 1 << NODES_SHIFT (nodemask_types.h:13).
pub const MAX_NUMNODES: usize = 1 << NODES_SHIFT;

/// Kernel e820 table capacity (types.h:80):
/// E820_MAX_ENTRIES_ZEROPAGE + 3*MAX_NUMNODES = 320 under the reference
/// defconfig.
pub const E820_MAX_ENTRIES: usize = E820_MAX_ENTRIES_ZEROPAGE + 3 * MAX_NUMNODES;
