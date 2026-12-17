/*
 * link.ld — Ferrinux x86_64 payload (bzImage payload at 0x100000).
 *
 * ABI constraints (verified against baseline v7.3.9):
 *   - payload offset 0 = 32-bit entry ("32bit entry is 0 and it is ABI so
 *     immutable!" — arch/x86/boot/compressed/head_64.S:83-84)
 *   - payload offset 0x200 = 64-bit entry (64-bit boot protocol: "start
 *     address of loaded 64-bit kernel plus 0x200" — boot.rst:1387-1389;
 *     head_64.S `.org 0x200` before startup_64, head_64.S:281)
 *   - M-B.1: non-relocatable, canonical load address 0x100000
 *     (tracked deviation; baseline is relocatable with CONFIG_PHYSICAL_START
 *     = 0x1000000).
 */
ENTRY(entry32)

SECTIONS
{
	. = 0x100000;
	/* M-B.5c payload-image geometry symbols (address assignments;
	 * they do NOT alter the layout -- the ABI anchors .entry32 at
	 * 0x100000 and .entry64 at 0x100200 are untouched). Consumed by
	 * the Rust payload for the "Memory:" line section figures and the
	 * kernel-image reservation (design note 3.4/4 M-B.5c). */
	ferrinux_text_start = .;

	.entry32 : {
		*(.entry32)
	}

	/* 64-bit entry at payload offset 0x200 (ABI) */
	. = 0x100200;
	.entry64 : {
		*(.entry64)
		. = ALIGN(16);
	}

	.text : {
		*(.text .text.*)
		. = ALIGN(16);
	}

	ferrinux_text_end = .;
	ferrinux_rodata_start = .;
	.rodata : {
		*(.rodata .rodata.*)
		. = ALIGN(16);
	}

	ferrinux_rodata_end = .;
	ferrinux_data_start = .;
	.data : {
		*(.data .data.*)
		. = ALIGN(16);
	}

	ferrinux_data_end = .;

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