/*
 * setup.ld — Ferrinux x86_64 setup block linker script.
 *
 * Mirrors the baseline constraints of arch/x86/boot/setup.ld (v7.3.9):
 * exact header offset (hdr == 0x1f1), sector-count bounds
 * (5 <= setup_sects <= 64), setup_size = ALIGN(end_of_signature, 4096),
 * and _end <= 0x8000. The baseline's __end_init <= 5*512 assert applies
 * to its .inittext/.initdata sections, which the M-B.1 layout does not
 * have (tracked in docs/design/x86-boot-slice.md).
 */
OUTPUT_FORMAT("elf32-i386")
OUTPUT_ARCH(i386)
ENTRY(_start)

SECTIONS
{
	. = 0;

	.bstext	: {
		*(.bstext)
		. = 495;
	} =0xffffffff

	.header		: { *(.header) }
	.entrytext	: { *(.entrytext) }
	.text		: { *(.text .text.*) }

	. = ALIGN(16);
	.rodata		: { *(.rodata*) }

	. = ALIGN(16);
	.data		: { *(.data*) }

	.signature	: {
		*(.signature)

		setup_size = ALIGN(ABSOLUTE(.), 4096);
		setup_sects = ABSOLUTE(setup_size / 512);
		ASSERT(setup_sects >= 5, "The setup must be at least 5 sectors in size");
		ASSERT(setup_sects <= 64, "The setup must be at most 64 sectors in size");
	}

	. = ALIGN(16);
	.bss		:
	{
		__bss_start = .;
		*(.bss)
		*(COMMON)
		__bss_end = .;
	}
	. = ALIGN(16);
	_end = .;

	/DISCARD/	: {
		*(.note*)
		*(.comment*)
	}

	/* baseline setup.ld:62-67 asserts */
	. = ASSERT(_end <= 0x8000, "Setup too big!");
	. = ASSERT(hdr == 0x1f1, "The setup header has the wrong offset!");
}