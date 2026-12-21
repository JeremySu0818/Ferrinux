/*
 * link.ld — Ferrinux x86_64 payload (bzImage payload image).
 *
 * ABI constraints (verified against baseline v7.3.9):
 *   - payload offset 0 = 32-bit entry ("32bit entry is 0 and it is ABI so
 *     immutable!" — arch/x86/boot/compressed/head_64.S:83-84)
 *   - payload offset 0x200 = 64-bit entry (64-bit boot protocol: "start
 *     address of loaded 64-bit kernel plus 0x200" — boot.rst:1387-1389;
 *     head_64.S `.org 0x200` before startup_64, head_64.S:281)
 *   - PAYLOAD_BASE: supplied by xtask via `-C link-arg=--defsym` on
 *     EVERY real build (layout-dependent: uncompressed = 0x100000,
 *     compressed = 0x1000000 — design x86-compressed-boot.md D2/D3;
 *     probe-verified 2026-12-17 with rustc's linker). This script is
 *     consumed only through xtask's RUSTFLAGS -T (see
 *     kernel-x86-64/.cargo/config.toml note), so the symbol is always
 *     defined for any build that reads this script; cargo builds
 *     without -T never do. The M-B.1 fixed-0x100000 tracked deviation
 *     is RESOLVED for the compressed layout (pref_address =
 *     PAYLOAD_BASE = the baseline's LOAD_PHYSICAL_ADDR shape,
 *     head_64.S:322 / misc.c:508-511).
 */
ENTRY(entry32)

SECTIONS
{
	. = PAYLOAD_BASE;
	/* M-B.5c payload-image geometry symbols (address assignments;
	 * they do NOT alter the layout -- the ABI anchors .entry32 at
	 * PAYLOAD_BASE and .entry64 at PAYLOAD_BASE+0x200 are untouched).
	 * Consumed by the Rust payload for the "Memory:" line section figures
	 * and the kernel-image reservation (design note 3.4/4 M-B.5c). */
	ferrinux_text_start = .;

	.entry32 : {
		*(.entry32)
	}

	/* 64-bit entry at payload offset 0x200 (ABI) — BASE-RELATIVE:
	 * PAYLOAD_BASE + 0x200. (The M-B.1 absolute `. = 0x100200` moves the
	 * location counter BACKWARD for any base > 0x100200 -- lld then
	 * fails with "output file too large"; caught on the first
	 * compressed-layout build, 2026-12-17.) */
	. = PAYLOAD_BASE + 0x200;
	.entry64 : {
		*(.entry64)
		. = ALIGN(16);
	}

	.text : {
		*(.text .text.*)
		. = ALIGN(16);
	}

	ferrinux_text_end = .;

	/* F.21: the AP trampoline blob (docs/design/f21-ap-bringup.md
	 * §5.1) — a contiguous, self-relative 16/32/64-bit code image the
	 * BSP copies at runtime to the SIPI vector page (0x9000). Kept
	 * OUTSIDE the ferrinux_text_* span so the "Memory:" section
	 * figures (M-B.5c geometry) are untouched. */
	. = ALIGN(16);
	.tramp : {
		*(.tramp .tramp.*)
		. = ALIGN(16);
	}

	/* F.5: the initcall table — the INIT_CALLS mirror
	 * (include/asm-generic/vmlinux.lds.h:945-963). The cell order and
	 * symbols are the C script's: early, then per level the base +
	 * `s` (sync) sections; INIT_CALLS_LEVEL(rootfs) sits BETWEEN
	 * levels 5 and 6, so the rootfs cells fall inside the level-5
	 * span (the C initcall_levels[] table, init/main.c:1395-1406,
	 * bounds level 5 at __initcall6_start — the engine walks them
	 * in the fs pass). Upstream places INIT_CALLS inside the init
	 * segment; the payload has no .init section — this dedicated
	 * block directly after .text is the recorded layout deviation
	 * (cells are read-only at runtime either way; ALIGN(8) mirrors
	 * the 8-byte cell alignment the init.data placement gives
	 * them). KEEP survives the payload's --gc-sections. */
	. = ALIGN(8);
	.initcall : {
		__initcall_start = .;
		KEEP(*(.initcallearly.init))
		__initcall0_start = .;
		KEEP(*(.initcall0.init))
		KEEP(*(.initcall0s.init))
		__initcall1_start = .;
		KEEP(*(.initcall1.init))
		KEEP(*(.initcall1s.init))
		__initcall2_start = .;
		KEEP(*(.initcall2.init))
		KEEP(*(.initcall2s.init))
		__initcall3_start = .;
		KEEP(*(.initcall3.init))
		KEEP(*(.initcall3s.init))
		__initcall4_start = .;
		KEEP(*(.initcall4.init))
		KEEP(*(.initcall4s.init))
		__initcall5_start = .;
		KEEP(*(.initcall5.init))
		KEEP(*(.initcall5s.init))
		__initcallrootfs_start = .;
		KEEP(*(.initcallrootfs.init))
		KEEP(*(.initcallrootfss.init))
		__initcall6_start = .;
		KEEP(*(.initcall6.init))
		KEEP(*(.initcall6s.init))
		__initcall7_start = .;
		KEEP(*(.initcall7.init))
		KEEP(*(.initcall7s.init))
		__initcall_end = .;
		. = ALIGN(16);
	}

	/* F.11b: the CON_INITCALL mirror (include/asm-generic/
	 * vmlinux.lds.h:965-966, referenced immediately after
	 * INIT_CALLS at :1179-1180 — BOUNDED_SECTION_POST_LABEL
	 * (.con_initcall.init, __con_initcall, _start, _end) with its
	 * built-in ALIGN(8); the console_init() walk bounds the span
	 * at kernel/printk/printk.c:4428-4430). The payload carries
	 * EXACTLY ONE cell — univ8250_console_init (8250_core.c:543
	 * `console_initcall`); the con_init cell (vt.c:3915) is the
	 * recorded MODELED producer of golden L121 in the payload's
	 * console window (open functional obligation F.VT,
	 * docs/inventory/08). KEEP survives --gc-sections. */
	.con_initcall : {
		__con_initcall_start = .;
		KEEP(*(.con_initcall.init))
		__con_initcall_end = .;
		. = ALIGN(16);
	}

	/* No __init input sections exist in the payload yet
	 * (the initcall table lives in .initcall, kept);
	 * the initmem extent is therefore genuinely empty
	 * and free_initmem is a silent no-op on this image.
	 * Defining the pair at the same `.` changes no
	 * layout. */
	ferrinux_init_begin = .;
	ferrinux_init_end = .;

	ferrinux_rodata_start = .;
	.rodata : {
		*(.rodata .rodata.*)
		. = ALIGN(16);
	}

	ferrinux_rodata_end = .;
	ferrinux_data_start = .;
	.data : {
		/* The pattern mirrors the baseline DATA_MAIN
		 * (include/asm-generic/vmlinux.lds.h:135 —
		 * `.data.[0-9a-zA-Z_]*`): the character class EXCLUDES
		 * `.data..percpu` (the second `.`), so the per-cpu input
		 * sections are NOT swept into .data (the plain `.data.*`
		 * wildcard would — caught on the first M-B.18f.2 build:
		 * the templates landed in .data, the .data..percpu output
		 * section stayed empty). */
		*(.data .data.[0-9a-zA-Z_]*)
		. = ALIGN(16);
	}

	ferrinux_data_end = .;

	/* M-B.18f.2: the .data..percpu section (PERCPU_SECTION —
	 * include/asm-generic/vmlinux.lds.h:1127-1131; placement between
	 * the data sections and .bss — arch/x86/kernel/vmlinux.lds.S:342
	 * vs .bss :363). __per_cpu_start (vmlinux.lds.h:1103) /
	 * __per_cpu_end (:1116) — the percpu.c:2822 static_size bounds.
	 * The section is page-aligned before its start (:1128 —
	 * offset_in_page(__per_cpu_start) = 0 satisfies percpu.c:2601).
	 * The hot/cacheline sub-sections (vmlinux.lds.h:1105-1114) are
	 * absent — the payload has no hot per-cpu data yet (recorded). */
	. = ALIGN(4096);
	.data..percpu : {
		__per_cpu_start = .;
		*(.data..percpu)
		. = ALIGN(16);
		__per_cpu_end = .;
	}

	/* early boot page tables (6 pages = 24 KiB, 4096-aligned;
	 * mirrors BOOT_INIT_PGT_SIZE = 6*4096, asm/boot.h:48).
	 * Zeroed explicitly by entry32 before construction. */
	. = ALIGN(4096);
	.pgtable : {
		*(.pgtable)
		. = ALIGN(4096);
	}

	ferrinux_bss_start = .;
	.bss (NOLOAD) : {
		*(.bss .bss.*)
		*(.boot_bss .boot_bss.*)
		*(COMMON)
		. = ALIGN(16);
	}

	ferrinux_bss_end = .;
	ferrinux_image_end = .;

	/DISCARD/ : {
		*(.comment*)
		*(.note*)
		*(.eh_frame*)
		*(.gcc_exc_table*)
		*(.debug*)
	}
}