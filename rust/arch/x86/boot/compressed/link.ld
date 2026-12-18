/*
 * link.ld — Ferrinux decompressor boot stub (M-B.6b).
 *
 * The stub IS the bzImage payload image (pad4k(setup.bin) || stub.bin):
 *   - loaded at 0x100000 (code32_start / QEMU prot_addr — the protocol's
 *     protected-mode payload address; M-B.1-verified load contract).
 *   - offset 0 = 32-bit entry ("32bit entry is 0 and it is ABI so
 *     immutable!" — baseline head_64.S:83-84; the baseline DECOMPRESSOR
 *     has the same ABI).
 *   - offset 0x200 = 64-bit entry (head_64.S:283-284).
 * Non-relocatable (linked at the fixed load address; the baseline
 * decompressor is PIE with the rva() convention — head_64.S:53-56/79 —
 * recorded deviation D1/D9 territory; our stub mirrors the payload
 * crate's proven absolute-address mechanics instead).
 *
 * Section order mirrors the baseline decompressor layout where it
 * matters: the piggy blob (.rodata..compressed, mkpiggy mirror) sits
 * IMMEDIATELY after the head sections (baseline: input_data == _ehead ==
 * 0x2c4 — zoffset.h), so `decomp_ehead` == `input_data` offset-wise.
 *
 * Symbols consumed by xtask (nm): entry32, entry64, input_data,
 * decomp_ehead, decomp_image_end, decomp_startup_32 — the INIT_SIZE
 * formula (header.S:496-522) and the payload_offset header field
 * (boot.rst:773-789) read them.
 */
ENTRY(entry32)

SECTIONS
{
	. = 0x100000;
	decomp_startup_32 = .;

	.entry32 : {
		*(.entry32)
	}

	/* 64-bit entry at stub offset 0x200 (protocol ABI) */
	. = 0x100200;
	.entry64 : {
		*(.entry64)
		. = ALIGN(16);
	}
	decomp_ehead = .;

	/* piggy blob (mkpiggy .incbin mirror; D9) — immediately after the
	 * head sections, baseline adjacency preserved. */
	.rodata..compressed : {
		*(.rodata..compressed)
	}

	.text : {
		*(.text .text.*)
		. = ALIGN(16);
	}

	.rodata : {
		*(.rodata .rodata.*)
		. = ALIGN(16);
	}

	.data : {
		*(.data .data.*)
		. = ALIGN(16);
	}

	/* early boot page tables (6 pages = 24 KiB, 4096-aligned;
	 * BOOT_INIT_PGT_SIZE mirror — head_64.S startup_32 pgtable build). */
	. = ALIGN(4096);
	.pgtable : {
		*(.pgtable)
		. = ALIGN(4096);
	}

	.bss (NOLOAD) : {
		*(.bss .bss.*)
		*(.boot_bss .boot_bss.*)
		*(COMMON)
		. = ALIGN(16);
	}
	decomp_image_end = .;

	/DISCARD/ : {
		*(.comment*)
		*(.note*)
	}
}
