/*
 * Ferrinux x86_64 setup block — real-mode + protected-mode handoff.
 *
 * EXCEPTION E-001 (docs/exceptions.md): assembly because stable rustc has no
 * 16-bit real-mode codegen and the BIOS/SeaBIOS-linuxboot path requires
 * real-mode entry. Every sequence mirrors a documented baseline behavior
 * contract; baseline source paths are cited per routine. No baseline object
 * code is linked or transpiled. All substantive logic lives in Rust at
 * 32/64-bit above the mode switch (arch/x86/kernel/kernel-x86-64/).
 *
 * Image layout (bzImage form; mirrors arch/x86/boot/setup.ld constraints):
 *   0x0000-0x01ee  sector-0 padding (disk-boot code is a later milestone;
 *                  the QEMU -kernel path never executes sector 0)
 *   0x01ef-0x01f0  sentinel 0xff 0xff          (baseline header.S:231)
 *   0x01f1-0x026b  struct setup_header (123 bytes; hdr MUST be at 0x1f1 —
 *                  baseline setup.ld ASSERT; field table: boot.rst)
 *   0x0200         _start: 2-byte jump to start_of_setup (loader enters at
 *                  block+0x200: CS=(base>>4)+0x20, IP=0 — boot.rst
 *                  "Running the Kernel")
 *   0x026c..       stub code (.entrytext)
 *   ...            .data: messages, version string, boot GDT, null IDT
 *   ...            .signature: setup_sig 0x5a5aaa55 (setup.ld:43-44),
 *                  setup_size = ALIGN(end,4096), setup_sects = size/512,
 *                  ASSERTs 5 <= setup_sects <= 64 (setup.ld:45-46)
 *   ...            .bss: zeropage (boot_params, 4096, align 16), e820 temp
 *                  buffer, state words; _end <= 0x8000 (setup.ld:63)
 *
 * Entry contract (verified: QEMU x86_load_linux in hw/i386/x86-common.c +
 * SeaBIOS linuxboot + baseline header.S start_of_setup):
 *   - block loaded at real_addr (QEMU "high recent": protocol >= 2.02 +
 *     LOADED_HIGH => real_addr=0x10000, cmdline_addr=0x20000, payload at
 *     0x100000)
 *   - CS=(real_addr>>4)+0x20, IP=0; DS=ES=FS=GS=SS=real_addr>>4; SP set by
 *     loader; interrupts disabled on entry
 *   - loader-patched in-memory fields at 0x1f1: type_of_loader=0xB0 (QEMU),
 *     loadflags |= CAN_USE_HEAP, heap_end_ptr, cmd_line_ptr, ramdisk_*,
 *     vid_mode (if vga=)
 */

/* ---- constants (values verified against baseline v7.3.9) ---- */
	.set STACK_SIZE,        1024		/* boot.h:17 */
	.set ROOT_RDONLY_VAL,   1		/* header.S:36 */
	.set SVGA_MODE_VAL,     0xffff		/* NORMAL_VGA (uapi/asm/boot.h:6) */
	.set LOADFLAGS_VAL,     0x01		/* LOADED_HIGH (header.S:275; loader adds CAN_USE_HEAP=0x80) */
	.set XLOADFLAGS_VAL,    0x0001		/* XLF_KERNEL_64 only. Tracked deviation: baseline defconfig also sets
						 * XLF_CAN_BE_LOADED_ABOVE_4G (relocatable), EFI handover bits,
						 * XLF_EFI_KEXEC, XLF_5LEVEL(_ENABLED) — none exist in M-B.1.
						 * Claiming them falsely would mislead loaders (e.g., initrd
						 * placement above 4G). */
	.set PROTOCOL_VAL,      0x020f		/* header.S:257 */
	.set CMDLINE_SIZE_VAL,  2047		/* COMMAND_LINE_SIZE-1: the x86 arch header defines 2048
						 * (arch/x86/include/asm/setup.h:7; consumed by header.S:384
						 * `.long COMMAND_LINE_SIZE-1`). NOT the uapi generic value
						 * (uapi/asm-generic/setup.h:5 = 512) — cross-checked against
						 * the built reference image's header field (2047). */
	.set MIN_ALIGNMENT_VAL, 21		/* MIN_KERNEL_ALIGN_LG2 = PMD_SHIFT for x86_64 (asm/boot.h:11) */
	.set KERNEL_ALIGNMENT_VAL, 0x200000	/* CONFIG_PHYSICAL_ALIGN (defconfig) */
	.set PREF_ADDRESS_VAL,  0x100000	/* where M-B.1 payload actually runs. Tracked deviation: baseline
						 * pref_address = LOAD_PHYSICAL_ADDR = 0x1000000
						 * (CONFIG_PHYSICAL_START=0x1000000, relocatable). */
	.set A20_TEST_ADDR,     0x200		/* a20.c:50 (4*0x80, int-0x80 vector region) */
	.set A20_TEST_ADDR_HI,  0x210		/* A20_TEST_ADDR+0x10 (a20.c:67) */
	.set A20_TEST_SHORT,    32		/* a20.c:51 */
	.set A20_TEST_LONG,     2097152		/* a20.c:52 (2^21) — exceeds u16; iterated via bss a20_iter */
	.set A20_ENABLE_LOOPS,  255		/* a20.c:126 */
	.set MAX_8042_LOOPS,    100000		/* a20.c:16 */
	.set MAX_8042_FF,       32		/* a20.c:17 */
	.set SMAP,              0x534d4150	/* memory.c:16 */
	.set E820_MAX_ENTRIES,  128		/* bootparam.h:108 */
	.set OLD_CL_MAGIC,      0xA33F		/* asm/setup.h:26 */
	.set OLD_CL_ADDRESS,    0x20		/* asm/setup.h:27 */
	.set ZP_HDR_OFF,        0x1f1		/* boot_params.hdr offset (bootparam.h:156) */
	.set ZP_CMD_LINE_PTR,   0x228		/* hdr.cmd_line_ptr: 0x1f1 + 0x37 */
	.set ZP_E820_TABLE,     0x2d0		/* bootparam.h:159 */
	.set ZP_E820_ENTRIES,   0x1e8		/* bootparam.h:137 */
	.set ZP_ALT_MEM_K,      0x1e0		/* bootparam.h:135 */
	.set ZP_KBD_STATUS,     0x1eb		/* bootparam.h:140 */
	.set ZP_IST_INFO,       0x060		/* bootparam.h:121 */
	.set ZP_SCREEN_INFO,    0x000		/* bootparam.h:117; ext_mem_k at +0x02 (uapi screen_info.h) */
	.set ZP_HDR_SIZE,       123		/* sizeof(struct setup_header), packed (bootparam.h:38-78) */

	.code16

/* Zero the six GPRs a BIOS call may read unexpectedly. The baseline's
 * intcall "glove box" + initregs() (regs.c/bioscall.S) run every BIOS call
 * with all register inputs zeroed except those explicitly set — mirrored
 * here because buggy-BIOS register clobbering is exactly what the glove
 * box exists to contain (bioscall.S:5-7 comment). */
.macro bios_zero
	xorl	%eax, %eax
	xorl	%ebx, %ebx
	xorl	%ecx, %ecx
	xorl	%edx, %edx
	xorl	%esi, %esi
	xorl	%edi, %edi
.endm

/* =====================================================================
 * Sector 0: padding (no disk-boot code in M-B.1 — tracked deviation;
 * the QEMU -kernel path enters at block+0x200, never executing sector 0)
 * ===================================================================== */
	.section .bstext, "a"
	.fill 495, 1, 0				/* 0x000..0x1ee (setup.ld: . = 495) */

/* =====================================================================
 * Header part 1 + sentinel (0x01ef..0x01ff)
 * ===================================================================== */
	.section .header, "a"
	.globl	sentinel
sentinel:	.byte 0xff, 0xff		/* 0x01ef (bootparam.h:143-153) */

	.globl	hdr
hdr:					/* 0x01f1 — MUST be 0x1f1 (setup.ld ASSERT) */
	.byte	setup_sects - 1		/* 0x1f1 setup_sects (linker symbol from .signature; header.S:235) */
root_flags:
	.word	ROOT_RDONLY_VAL		/* 0x1f2 */
syssize:
	.long	0				/* 0x1f4 size of 32-bit code in 16-byte paras — patched by xtask after payload build */
ram_size:
	.word	0				/* 0x1f8 obsolete (header.S:238) */
vid_mode:
	.word	SVGA_MODE_VAL		/* 0x1fa */
root_dev:
	.word	0				/* 0x1fc */
boot_flag:
	.word	0xAA55			/* 0x1fe */

/* =====================================================================
 * Offset 512: loader entry + header part 2 (0x0200..0x026b)
 * ===================================================================== */
	.globl	_start
_start:					/* 0x0200 */
	.byte	0xeb			/* short jump (header.S:250) */
	.byte	start_of_setup-1f		/* rel8 from 0x0202 (header.S:251 pattern) */
1:
	.ascii	"HdrS"			/* 0x0202 */
	.word	PROTOCOL_VAL		/* 0x0206 */
realmode_swtch:
	.word	0, 0			/* 0x0208 (header.S:260) */
start_sys_seg:
	.word	0x1000			/* 0x020c obsolete SYSSEG (header.S:261) */
	.word	kernel_version - 512		/* 0x020e (header.S:263, loadlin-1.5 compat) */
	.globl	type_of_loader
type_of_loader:
	.byte	0				/* 0x0210 (loader patches: QEMU=0xB0) */
	.globl	loadflags
loadflags:
	.byte	LOADFLAGS_VAL		/* 0x0211 */
setup_move_size:
	.word	0x8000			/* 0x0212 (header.S:277) */
	.globl	code32_start
code32_start:
	.long	0x100000			/* 0x0214 (header.S:286; loader may overwrite) */
ramdisk_image:
	.long	0				/* 0x0218 (loader-written) */
ramdisk_size:
	.long	0				/* 0x021c (loader-written) */
bootsect_kludge:
	.long	0				/* 0x0220 obsolete */
	.globl	heap_end_ptr
heap_end_ptr:
	.word	0				/* 0x0224 (loader-written when CAN_USE_HEAP) */
ext_loader_ver:
	.byte	0				/* 0x0226 */
ext_loader_type:
	.byte	0				/* 0x0227 */
	.globl	cmd_line_ptr
cmd_line_ptr:
	.long	0				/* 0x0228 (loader-written, protocol >= 2.02) */
	.globl	initrd_addr_max
initrd_addr_max:
	.long	0x7fffffff			/* 0x022c (header.S:324) */
	.globl	kernel_alignment
kernel_alignment:
	.long	KERNEL_ALIGNMENT_VAL		/* 0x0230 */
relocatable_kernel:
	.byte	0				/* 0x0234 M-B.1 non-relocatable (tracked deviation) */
min_alignment:
	.byte	MIN_ALIGNMENT_VAL		/* 0x0235 */
	.globl	xloadflags
xloadflags:
	.word	XLOADFLAGS_VAL		/* 0x0236 */
	.globl	cmdline_size
cmdline_size:
	.long	CMDLINE_SIZE_VAL		/* 0x0238 */
hardware_subarch:
	.long	0				/* 0x023c X86_SUBARCH_PC */
hardware_subarch_data:
	.quad	0				/* 0x0240 */
payload_offset:
	.long	0				/* 0x0248 M-B.1: uncompressed payload has no inner payload; baseline
						 * sets ZO_input_data/ZO_z_input_len for its compressed payload
						 * (header.S:390-391). Tracked deviation (M-B.4). */
payload_length:
	.long	0				/* 0x024c */
setup_data:
	.quad	0				/* 0x0250 */
pref_address:
	.quad	PREF_ADDRESS_VAL		/* 0x0258 */
	.globl	init_size
init_size:
	.long	0				/* 0x0260 linear memory needed during init — patched by xtask */
handover_offset:
	.long	0				/* 0x0264 no EFI stub in M-B.1 (tracked deviation) */
kernel_info_offset:
	.long	0				/* 0x0268 no kernel_info (LToP) in M-B.1; field present for
						 * protocol 2.15 loaders. Tracked deviation. */
	/* hdr ends at 0x026c */

/* =====================================================================
 * start_of_setup — real-mode entry (mirrors baseline header.S:546-600)
 * ===================================================================== */
	.section .entrytext, "ax"
	.globl	start_of_setup
start_of_setup:
	/* es = ds; cld (header.S:548-551) */
	movw	%ds, %ax
	movw	%ax, %es
	cld

	/* Stack validation (header.S:553-578): trust loader %sp when ss == ds;
	 * else recompute from (CAN_USE_HEAP ? heap_end_ptr : _end) + STACK_SIZE,
	 * dword-aligned, never zero. */
	movw	%ss, %dx
	cmpw	%ax, %dx
	movw	%sp, %dx
	je	2f
	movw	$_end, %dx
	testb	$0x80, loadflags		/* CAN_USE_HEAP (bootparam.h:17) */
	jz	1f
	movw	heap_end_ptr, %dx
1:	addw	$STACK_SIZE, %dx
	jnc	2f
	xorw	%dx, %dx			/* prevent wraparound (header.S:570) */
2:	andw	$~3, %dx			/* dword align (header.S:573) */
	jnz	3f
	movw	$0xfffc, %dx			/* never zero (header.S:575) */
3:	movw	%ax, %ss
	movzwl	%dx, %esp
	sti					/* working stack: interrupts on (header.S:578) */

	/* Normalize CS to ds (header.S:580-585): entry CS = ds+0x20 */
	pushw	%ds
	pushw	$6f
	lretw
6:

	/* Integrity check (header.S:587-589) */
	cmpl	$0x5a5aaa55, setup_sig
	jne	setup_bad

	/* Zero bss (header.S:591-597): __bss_start.._end+3 */
	movw	$__bss_start, %di
	movw	$_end+3, %cx
	xorl	%eax, %eax
	subw	%di, %cx
	shrw	$2, %cx
	rep stosl

/* ---- copy_boot_params (main.c:30-57) ----
 * zeropage is zeroed bss; copy hdr (123 bytes) from block+0x1f1 to
 * zeropage+0x1f1. es = ds holds from entry. */
	movw	$zp_boot_params + ZP_HDR_OFF, %di
	movw	$hdr, %si
	movw	$ZP_HDR_SIZE, %cx
	rep movsb

/* ---- old-style command line adjustment (main.c:41-56) ----
 * if zeropage hdr.cmd_line_ptr == 0 and [OLD_CL_ADDRESS] magic == OLD_CL_MAGIC:
 *   cmdline_seg = (cl_offset < setup_move_size) ? ds : 0x9000
 *   cmd_line_ptr = (cmdline_seg << 4) + cl_offset   (stored into zeropage hdr)
 * Baseline patches boot_params.hdr only; the block copy stays as loaded. */
	cmpl	$0, zp_boot_params + ZP_CMD_LINE_PTR
	jne	.Lold_cl_done
	movw	$OLD_CL_ADDRESS, %si
	movw	$OLD_CL_MAGIC, %ax
	cmpw	%ax, (%si)
	jne	.Lold_cl_done
	movw	2(%si), %ax			/* cl_offset */
	cmpw	setup_move_size, %ax
	jb	.Lold_cl_seg_ds
	movw	$0x9000, %ax
	jmp	.Lold_cl_seg_set
.Lold_cl_seg_ds:
	movw	%ds, %ax
.Lold_cl_seg_set:
	movzwl	%ax, %eax			/* cmdline_seg */
	shll	$4, %eax
	movw	2(%si), %dx			/* + cl_offset */
	addl	%edx, %eax
	movw	$zp_boot_params + ZP_CMD_LINE_PTR, %di
	movl	%eax, (%di)
.Lold_cl_done:

/* ---- init_heap bookkeeping (main.c:118-131) ----
 * heap_end = CAN_USE_HEAP ? min(heap_end_ptr + 0x200, sp_at_call - STACK_SIZE)
 *                          : _end.  M-B.1 does not allocate from the heap;
 * the value is stored for parity. */
	testb	$0x80, loadflags
	jz	.Lheap_no
	movw	heap_end_ptr, %ax
	addw	$0x200, %ax
	jc	.Lheap_cap
	movw	%sp, %dx
	subw	$STACK_SIZE, %dx
	cmpw	%ax, %dx
	jae	.Lheap_set
	movw	%ax, %dx
	jmp	.Lheap_set
.Lheap_cap:
	movw	%sp, %dx
	subw	$STACK_SIZE, %dx
.Lheap_set:
	movw	%dx, heap_end_sym
	jmp	.Lheap_done
.Lheap_no:
	movw	$_end, %dx
	movw	%dx, heap_end_sym
.Lheap_done:

/* ---- set_bios_mode (main.c:106-116): int 15h ax=0xec00 bx=2 ---- */
	bios_zero
	movw	$0xec00, %ax
	movw	$2, %bx
	int	$0x15

/* ---- detect_memory (memory.c:116-123) ---- */
	call	detect_memory_e820
	call	detect_memory_e801
	call	detect_memory_88

/* ---- keyboard_init (main.c:64-76) ---- */
	bios_zero
	movb	$0x02, %ah
	int	$0x16
	movw	$zp_boot_params + ZP_KBD_STATUS, %di
	movb	%al, (%di)
	bios_zero
	movw	$0x0305, %ax
	int	$0x16

/* ---- query_ist (main.c:81-101): cpu.level >= 6 gate, then int 15h ---- */
	xorl	%eax, %eax
	cpuid					/* eax = max basic leaf */
	cmpl	$6, %eax
	jb	.List_done
	bios_zero
	movl	$0xe980, %eax
	movl	$0x47534943, %edx		/* request value (main.c:94) */
	int	$0x15
	movw	$zp_boot_params + ZP_IST_INFO, %di
	movl	%eax, 0(%di)			/* signature */
	movl	%ebx, 4(%di)			/* command */
	movl	%ecx, 8(%di)			/* event */
	movl	%edx, 12(%di)			/* perf_level */
.List_done:

/* ---- Skipped-in-M-B.1 baseline steps (tracked deviations, design doc):
 *   console_init/debug puts  -> M-B.3 early console
 *   validate_cpu (cpucheck)  -> payload LM check covers the x86-64
 *                               requirement; full cpucheck parity arrives
 *                               with the CPUID slice
 *   query_apm_bios/query_edd -> not enabled in baseline defconfig
 *                               (CONFIG_X86_APM_BOOT/CONFIG_EDD unset)
 * ===================================================================== */

/* ---- set_video (main.c:174-175; video.c:317-342) — the vid_mode ==
 * NORMAL_VGA (0xffff, header.S:6 SVGA_MODE_VAL) path. THIS is where the
 * baseline's zeropage screen_info orig_video_* fields come from on the
 * QEMU -kernel boot (NOT the loader: QEMU's fw_cfg boot_params blob
 * leaves them zero; the zeropage we hand the payload is the setup bss
 * copy per pm.c:88 — exactly the baseline's &boot_params + ds<<4).
 * Sequence (baseline order):
 *   store_mode_params() call #1 — video.c:61-96 (adapter global is 0 ==
 *     ADAPTER_CGA at this point, so the lines leg takes the `? 25 :`
 *     arm — C video.c:87, reproduced via video_adapter, not hardcoded);
 *   save_screen() — video.c:109-121: VRAM snapshot into the setup heap
 *     (heap machinery, M-B.1 deviation: no heap consumers; the saved
 *     bytes are only written back by restore_screen, whose leg is
 *     inert here — see the note after call #2);
 *   probe_cards(0) — video-mode.c:31-48: the only safe card is video_vga
 *     (video-bios.c:123 unsafe=1; the VESA card's probe enumerates mode
 *     lists into the heap and writes no console-relevant screen_info
 *     field — M-B.1 deviation, noted below);
 *   set_mode(0xffff) — video-mode.c:145-173: NORMAL_VGA -> VIDEO_80x25
 *     (video.h:40 0x0f00), raw_set_mode matches video_vga mode list entry
 *     {VIDEO_80x25, 80, 25} (video-vga.c:18) -> vga_set_mode
 *     (video-vga.c:189-204): vga_set_basic_mode() + force_x=80/force_y=25;
 *     then hdr.vid_mode = real_mode (0x0f00), and back in set_video
 *     hdr.vid_mode = mode (0xffff — the post-loop store, reproduced both
 *     for zeropage-byte fidelity);
 *   vesa_store_edid() — M-B.1 deviation (EDID block leg; the VESA card is
 *     never chosen for vid_mode=NORMAL_VGA);
 *   store_mode_params() call #2 — video.c:340 (adapter==ADAPTER_VGA leg:
 *     lines = BIOS 0x484+1; force_x/force_y override both);
 *   do_restore=1 -> restore_screen() — video.c:236+: early-returns on
 *     !saved.data (the heap snapshot was not taken) — inert on this path.
 */
	call	store_mode_params
	call	vga_probe
	call	set_basic_mode
	movw	$80, video_force_x		/* vga_set_mode: mode->x */
	movw	$25, video_force_y		/* vga_set_mode: mode->y */
	movw	$0x0f00, zp_boot_params + ZP_HDR_OFF + 0x09 /* set_mode:
						 * hdr.vid_mode = real_mode
						 * (VIDEO_80x25, video.h:40;
						 * vid_mode = hdr+0x09) */
	movw	$0xffff, zp_boot_params + ZP_HDR_OFF + 0x09 /* set_video
						 * post-loop store */
	call	store_mode_params

/* ---- go_to_protected_mode (pm.c:88-118) ---- */

	/* realmode_switch_hook default path (pm.c:22-35): no hook set ->
	 * cli + disable NMI (port 0x70 = 0x80) + io_delay (port 0x80). */
	cli
	movb	$0x80, %al
	outb	%al, $0x70
	xorl	%eax, %eax
	outb	%al, $0x80

	/* enable_a20 (pm.c:38-41): failure -> fatal message + die. */
	call	enable_a20
	testl	%eax, %eax
	jnz	.La20_failed

	/* reset_coprocessor (pm.c:47-51): IGNNE reset via 0xf0/0xf1. */
	xorl	%eax, %eax
	outb	%al, $0xf0
	xorl	%eax, %eax
	outb	%al, $0x80
	outb	%al, $0xf1
	xorl	%eax, %eax
	outb	%al, $0x80

	/* mask_all_interrupts (pm.c:56-60): secondary 0xa1=0xff, primary
	 * 0x21=0xfb (mask all but cascade), io_delay between. */
	movb	$0xff, %al
	outb	%al, $0xa1
	xorl	%eax, %eax
	outb	%al, $0x80
	movb	$0xfb, %al
	outb	%al, $0x21
	xorl	%eax, %eax
	outb	%al, $0x80

	/* setup_idt (pm.c:67-70): null IDT. NB: `lidtl` (32-bit operand form)
	 * is required — in 16-bit mode a plain `lidt` would read a 4-byte
	 * pseudo-descriptor; the baseline uses lidtl (pm.c:70). */
	lidtl	idt_desc_null

	/* setup_gdt (pm.c:77-86): boot GDT. Ground-truth descriptor bytes
	 * verified from built baseline setup.elf .rodata @ 0x4430:
	 *   [2] 0x00cf9b000000ffff  BOOT_CS  (selector 0x10)
	 *   [3] 0x00cf93000000ffff  BOOT_DS  (selector 0x18)
	 *   [4] 0x0000890010000067  BOOT_TSS (selector 0x20; base 0x1000,
	 *       limit 103 — "to keep Intel VT happy", never used, pm.c:73-75)
	 * The GDTR base must be runtime-relocated (pm.c:84: &boot_gdt +
	 * ds<<4) — stored into bss gdt_ptr_base before lgdt. */
	movw	%ds, %ax
	movzwl	%ax, %eax
	shll	$4, %eax
	addl	$gdt, %eax
	movl	%eax, gdt_ptr+2		/* relocated base into the LGDT operand */
	/* lgdtl (32-bit operand form; baseline pm.c:85 uses "lgdtl %0") */
	lgdtl	gdt_ptr

	/* protected_mode_jump (pm.c:117-118, pmjump.S):
	 * %esi = zeropage physical; CR0.PE; ljmp to 32-bit landing;
	 * segments/regs per 32-bit boot protocol (boot.rst:1350-1360). */
	movw	%ds, %ax
	movzwl	%ax, %eax
	shll	$4, %eax
	addl	$zp_boot_params, %eax
	movl	%eax, %esi			/* zeropage physical address */
	xorl	%ebx, %ebx
	movw	%cs, %bx
	shll	$4, %ebx
	addl	%ebx, 2f			/* relocation-adjusted ljmp target (pmjump.S:31-34) */
	jmp	1f				/* serialize (pmjump.S:35) */
1:	movw	$0x18, %cx			/* __BOOT_DS */
	movw	$0x20, %di			/* __BOOT_TSS */
	movl	%cr0, %edx
	orb	$1, %dl			/* X86_CR0_PE */
	movl	%edx, %cr0
	.byte	0x66, 0xea			/* ljmpl data32+far (pmjump.S:41) */
2:	.long	.Lin_pm32
	.word	0x10				/* __BOOT_CS */

/* ---- 32-bit landing (pmjump.S .Lin_pm32, lines 47-70) ----
 * Flat segments, stack relocation, TSS load, register clearing, then jump
 * to code32_start (payload entry at 0x100000).
 * NOTE: %ebx (= cs<<4 = real_addr, captured before the mode switch) is
 * used to read the loader-patched code32_start from the in-memory header
 * BEFORE the protocol-mandated register clearing. */
	.code32
.Lin_pm32:
	movl	%ecx, %ds
	movl	%ecx, %es
	movl	%ecx, %fs
	movl	%ecx, %gs
	movl	%ecx, %ss
	addl	%ebx, %esp			/* relocate stack pointer (pmjump.S:56) */
	ltr	%di				/* TSS for Intel VT (pmjump.S:58) */
	movl	code32_start(%ebx), %eax	/* loader-patched payload entry (block+0x214) */
	xorl	%ecx, %ecx
	xorl	%edx, %edx
	xorl	%ebx, %ebx
	xorl	%ebp, %ebp
	xorl	%edi, %edi
	lldt	%cx
	jmp	*%eax

/* ---- fatal paths ---- */
	.code16
.La20_failed:
	/* pm.c:39-40: "A20 gate not responding, unable to boot..." + die().
	 * M-B.1 stopgap output: BIOS teletype (invisible on headless serial;
	 * visible-console parity arrives with M-B.3 early console). */
	movw	$msg_a20_failed, %si
	call	puts_teletype
	jmp	die

setup_bad:
	/* header.S:602-606 */
	movw	$msg_setup_corrupt, %si
	call	puts_teletype
	/* fall through */

	.globl	die
die:	hlt				/* header.S:608-612 */
	jmp	die

/* =====================================================================
 * puts_teletype — M-B.1 stopgap (baseline puts() uses console_init/tty;
 * M-B.3 replaces this with the early console). %ds:%si = NUL-terminated.
 * BIOS teletype: int 10h ah=0eh, al=char (page 0, color 0).
 * ===================================================================== */
puts_teletype:
	pushw	%ax
	pushw	%bx
.Lpt_loop:
	movb	(%si), %al
	testb	%al, %al
	jz	.Lpt_done
	movw	$0, %bx
	movb	$0x0e, %ah
	int	$0x10
	incw	%si
	jmp	.Lpt_loop
.Lpt_done:
	popw	%bx
	popw	%ax
	ret

/* =====================================================================
 * detect_memory_e820 (memory.c:18-70)
 * int 15h eax=e820 ecx=20 edx=SMAP es:di=tempbuf; continuation in ebx;
 * stop on CF or eax != SMAP (the latter => count = 0); copy each 20-byte
 * entry to zeropage e820_table; store count at zp+0x1e8.
 * Descriptor size = sizeof(struct boot_e820_entry) = 20 (memory.c:22
 * `ireg.cx = sizeof(buf)`; packed uapi ABI: bootparam.h:159 table region
 * 0x2d0..0xcd0 = 128 * 20 bytes; e820.c BUILD_BUG_ON(sizeof != 20)).
 * Temp buffer mirrors memory.c:26-37 (static, zero-initialized; some
 * BIOSes assume the same buffer across calls).
 * M-B.2 ABI fix: M-B.1 passed cx=24 and copied with a 24-byte stride —
 * self-consistent for our own reader but WRONG for the kernel's uapi
 * view (20-byte packed entries): a baseline kernel consuming this
 * zeropage would read garbage from entry 1 on. Fixed to the baseline
 * stride/width (2026-12-17 differential analysis, PROGRESS.md).
 * ===================================================================== */
detect_memory_e820:
	pushw	%bx
	pushw	%cx
	pushw	%dx
	pushw	%di
	pushw	%si
	movw	$0, e820_count
	xorl	%ebx, %ebx
.Le820_loop:
	/* es = ds via %ax (gas rejects direct seg-seg mov; baseline
	 * header.S:549-550 uses the same two-instruction pattern).
	 * Done before the int inputs are loaded (%ax is not an input). */
	movw	%ds, %ax
	movw	%ax, %es
	movw	$e820_tempbuf, %di
	xorl	%esi, %esi
	movl	$0xe820, %eax
	movl	$20, %ecx			/* sizeof(struct boot_e820_entry), memory.c:22 */
	movl	$SMAP, %edx
	int	$0x15
	/* CF set => chain end (memory.c:49-53) */
	jc	.Le820_done
	/* eax != SMAP => broken map, count = 0 (memory.c:55-63) */
	cmpl	$SMAP, %eax
	jne	.Le820_fail
	/* copy tempbuf -> e820_table[count] (20 bytes, packed uapi stride —
	 * memory.c:28 `*desc++ = buf`); the BIOS may have clobbered es, so
	 * re-establish es = ds first. */
	movw	%ds, %ax
	movw	%ax, %es
	movw	$e820_tempbuf, %si
	movw	e820_count, %ax
	imulw	$20, %ax
	movw	$zp_boot_params + ZP_E820_TABLE, %di
	addw	%ax, %di
	movw	$10, %cx			/* 20 bytes = 10 words */
	rep movsw
	incw	e820_count
	/* loop while ebx (continuation) and count < 128 (memory.c:67) */
	testl	%ebx, %ebx
	jz	.Le820_done
	cmpw	$E820_MAX_ENTRIES, e820_count
	jb	.Le820_loop
.Le820_done:
	movw	$zp_boot_params + ZP_E820_ENTRIES, %di
	movb	e820_count, %al
	movb	%al, (%di)
	popw	%si
	popw	%di
	popw	%dx
	popw	%cx
	popw	%bx
	ret
.Le820_fail:
	movw	$0, e820_count
	jmp	.Le820_done

/* =====================================================================
 * detect_memory_e801 (memory.c:72-103) — legacy fallback; SeaBIOS/QEMU
 * always provides e820, so this path is rarely exercised. 32-bit ops where
 * baseline uses int/u32; upper register halves from real-mode BIOS depend
 * on the BIOS leaving them clean (same exposure as the baseline glovebox).
 * ===================================================================== */
detect_memory_e801:
	pushw	%bx
	pushw	%cx
	pushw	%dx
	bios_zero
	movw	$0xe801, %ax
	int	$0x15
	jc	.Le801_done			/* memory.c:80-81 */
	testw	%cx, %cx
	jne	.Le801_swap
	testw	%dx, %dx
	je	.Le801_check
.Le801_swap:
	movw	%cx, %ax
	movw	%dx, %bx
.Le801_check:
	cmpl	$15360, %eax			/* 15*1024 (memory.c:89) */
	ja	.Le801_done			/* bogus */
	je	.Le801_is15m
	jmp	.Le801_store
.Le801_is15m:
	shll	$6, %ebx
	addl	%eax, %ebx
	movl	%ebx, %eax
.Le801_store:
	movw	$zp_boot_params + ZP_ALT_MEM_K, %di
	movl	%eax, (%di)
.Le801_done:
	popw	%dx
	popw	%cx
	popw	%bx
	ret

/* =====================================================================
 * detect_memory_88 (memory.c:105-114): int 15h ah=88h -> screen_info
 * .ext_mem_k (zeropage+0x002, u16).
 * ===================================================================== */
detect_memory_88:
	bios_zero
	movb	$0x88, %ah
	int	$0x15
	movw	$zp_boot_params + ZP_SCREEN_INFO + 2, %di
	movw	%ax, (%di)
	ret

/* =====================================================================
 * store_mode_params (video.c:61-96) — text-mode leg (graphic_mode == 0;
 * the VESA graphics path is unreachable for vid_mode=NORMAL_VGA). All
 * BIOS-data-area reads are absolute segment 0 per set_fs(0) (video.c:82).
 * The three INT 10h queries follow the initregs glovebox discipline
 * (regs.c:1-24 + bioscall.S: segments re-established after each call —
 * the baseline bioscall saves/restores DS..GS around every INT).
 * ===================================================================== */
store_mode_params:
	pushw	%bx
	pushw	%cx
	pushw	%dx

	/* store_cursor_position (video.c:22-38): ah=03, page bh=0 */
	bios_zero
	movb	$0x03, %ah
	pushw	%ds
	pushw	%es
	int	$0x10
	popw	%es
	popw	%ds
	movb	%dl, zp_boot_params + ZP_SCREEN_INFO + 0x00	/* orig_x */
	movb	%dh, zp_boot_params + ZP_SCREEN_INFO + 0x01	/* orig_y */
	/* NOCURSOR flag: (ch & 0x20) || ((ch & 0x1f) > (cl & 0x1f)) */
	testb	$0x20, %ch
	jnz	.Lsmp_nocursor
	movzbl	%ch, %eax
	andl	$0x1f, %eax
	movzbl	%cl, %ecx
	andl	$0x1f, %ecx
	cmpl	%ecx, %eax
	jbe	.Lsmp_cursor_done
.Lsmp_nocursor:
	orb	$0x01, zp_boot_params + ZP_SCREEN_INFO + 0x08 /* VIDEO_
						 * FLAGS_NOCURSOR :71 */
.Lsmp_cursor_done:

	/* store_video_mode (video.c:40-53): ah=0f; "not all BIOSes are
	 * clean with respect to the top bit" (:50 comment) */
	bios_zero
	movb	$0x0f, %ah
	pushw	%ds
	pushw	%es
	int	$0x10
	popw	%es
	popw	%ds
	andb	$0x7f, %al
	movb	%al, zp_boot_params + ZP_SCREEN_INFO + 0x06 /* orig_video_mode */
	movzbl	%bh, %eax
	movw	%ax, zp_boot_params + ZP_SCREEN_INFO + 0x04 /* orig_video_page */

	/* set_fs(0) + font size (video.c:82-84): rdfs16(0x485) */
	xorw	%ax, %ax
	movw	%ax, %fs
	movw	%fs:0x485, %ax
	movw	%ax, zp_boot_params + ZP_SCREEN_INFO + 0x10 /* orig_video_points */

	/* cols (video.c:86,89-90,94): x = rdfs16(0x44a); force_x override;
	 * u8 truncation on store (screen_info.h:17) */
	movzwl	%fs:0x44a, %eax
	movzwl	video_force_x, %ecx
	testl	%ecx, %ecx
	jz	.Lsmp_cols
	movl	%ecx, %eax
.Lsmp_cols:
	movb	%al, zp_boot_params + ZP_SCREEN_INFO + 0x07 /* orig_video_cols */

	/* lines (video.c:87,91-92,95): y = (adapter == ADAPTER_CGA) ? 25 :
	 * rdfs8(0x484)+1 (BIOS stores rows-1); force_y override */
	cmpb	$0, video_adapter		/* ADAPTER_CGA (video.h:87) */
	jne	.Lsmp_lines_bios
	movl	$25, %eax
	jmp	.Lsmp_lines_force
.Lsmp_lines_bios:
	movzbl	%fs:0x484, %eax
	incl	%eax
.Lsmp_lines_force:
	movzwl	video_force_y, %ecx
	testl	%ecx, %ecx
	jz	.Lsmp_lines
	movl	%ecx, %eax
.Lsmp_lines:
	movb	%al, zp_boot_params + ZP_SCREEN_INFO + 0x0e /* orig_video_lines */

	popw	%dx
	popw	%cx
	popw	%bx
	ret

/* =====================================================================
 * vga_probe (video-vga.c:232-279) — the safe-card half of probe_cards(0)
 * (video-mode.c:31-48). INT 10h AX=1200 BL=10 (EGA/VGA check): the
 * returned BX is stored verbatim as orig_video_ega_bx (:256); BL
 * unchanged (0x10) => MDA/CGA/HGC (adapter=CGA). Else INT 10h AX=1A00
 * (VGA check): AL==0x1a => adapter=VGA + orig_video_isVGA=1 (:261-268);
 * else adapter=EGA. The heap mode-list legs (video_vga.modes/card_name,
 * :277-278) are mode-menu scratch with no zeropage effect — M-B.1
 * deviation, noted at the call site.
 * ===================================================================== */
vga_probe:
	pushw	%bx

	bios_zero
	movw	$0x1200, %ax
	movb	$0x10, %bl
	pushw	%ds
	pushw	%es
	int	$0x10
	popw	%es
	popw	%ds
	movw	%bx, zp_boot_params + ZP_SCREEN_INFO + 0x0a /* orig_video_ega_bx */
	cmpb	$0x10, %bl
	je	.Lvp_cga

	bios_zero
	movw	$0x1a00, %ax
	pushw	%ds
	pushw	%es
	int	$0x10
	popw	%es
	popw	%ds
	cmpb	$0x1a, %al
	jne	.Lvp_ega
	movb	$2, video_adapter		/* ADAPTER_VGA (video.h:89) */
	movb	$1, zp_boot_params + ZP_SCREEN_INFO + 0x0f /* isVGA=1 (NOT
						 * VIDEO_TYPE_* — the bare
						 * 1 of the real-mode ABI) */
	jmp	.Lvp_out
.Lvp_ega:
	movb	$1, video_adapter		/* ADAPTER_EGA */
	jmp	.Lvp_out
.Lvp_cga:
	movb	$0, video_adapter		/* ADAPTER_CGA */
.Lvp_out:
	popw	%bx
	ret

/* =====================================================================
 * set_basic_mode (video-vga.c:39-58) — vga_set_mode's first leg for the
 * VIDEO_80x25 entry (video-vga.c:199-201: `case VIDEO_80x25: break`, the
 * only executed arm for vid_mode=NORMAL_VGA). Query the current mode
 * (AX=0F00); anything but text 3/7 is forced to 3; set it (AH=00). The
 * returned mode is unused on this path (vga_set_mode discards it;
 * real_mode comes from the mode-list entry). do_restore=1 (:56) only
 * arms restore_screen, which early-returns on !saved.data (the heap
 * snapshot leg — deviation note at the call site).
 * ===================================================================== */
set_basic_mode:
	pushw	%bx
	pushw	%dx

	bios_zero
	movw	$0x0f00, %ax
	pushw	%ds
	pushw	%es
	int	$0x10
	popw	%es
	popw	%ds
	movb	%al, %dl
	cmpb	$3, %dl
	je	.Lsbm_set
	cmpb	$7, %dl
	je	.Lsbm_set
	movb	$3, %dl
.Lsbm_set:
	bios_zero
	movb	%dl, %al
	pushw	%ds
	pushw	%es
	int	$0x10
	popw	%es
	popw	%ds

	popw	%dx
	popw	%bx
	ret

/* =====================================================================
 * enable_a20 (a20.c:128-163): returns %eax = 0 ok / nonzero failure.
 * Cascade per loop (up to A20_ENABLE_LOOPS):
 *   1. a20_test_short — already enabled?
 *   2. BIOS int 15h ax=0x2401, then test_short
 *   3. empty_8042, then test_short (BIOS delayed reaction)
 *   4. if KBC healthy: enable_a20_kbc, then test_long
 *   5. enable_a20_fast (port 0x92), then test_long
 * ===================================================================== */
enable_a20:
	pushw	%bx
	pushw	%si
	pushw	%di
	movw	$A20_ENABLE_LOOPS, a20_loops
.La20_outer:
	call	a20_test_short
	testl	%eax, %eax
	jnz	.La20_ok
	bios_zero
	movw	$0x2401, %ax
	int	$0x15
	call	a20_test_short
	testl	%eax, %eax
	jnz	.La20_ok
	call	empty_8042
	movw	%ax, kbc_err
	call	a20_test_short
	testl	%eax, %eax
	jnz	.La20_ok
	cmpw	$0, kbc_err
	jne	.La20_skip_kbc
	call	enable_a20_kbc
	call	a20_test_long
	testl	%eax, %eax
	jnz	.La20_ok
.La20_skip_kbc:
	call	enable_a20_fast
	call	a20_test_long
	testl	%eax, %eax
	jnz	.La20_ok
	decw	a20_loops
	jnz	.La20_outer
	movl	$1, %eax
	jmp	.La20_out
.La20_ok:
	xorl	%eax, %eax
.La20_out:
	popw	%di
	popw	%si
	popw	%bx
	ret

/* ---- a20_test (a20.c:54-74): iteration count in bss a20_iter; returns
 * %eax = ok. Writes ++ctr through fs:A20_TEST_ADDR (fs=0 => linear 0x200),
 * compares read of gs:A20_TEST_ADDR_HI (gs=0xffff => linear 0x100200 when
 * A20 is on: 0xffff0+0x210; aliases the fs:0x200 cell at linear 0x200 when
 * A20 is off — baseline a20.c:59-73 semantics). fs/gs are left modified
 * (baseline does not restore; the PM landing reloads all segments). ---- */
a20_test_short:
	movl	$A20_TEST_SHORT, a20_iter
	jmp	a20_test
a20_test_long:
	movl	$A20_TEST_LONG, a20_iter
	jmp	a20_test
a20_test:
	pushw	%bx
	pushw	%si
	pushw	%di
	/* set_fs(0), set_gs(0xffff) (a20.c:59-60) */
	xorw	%ax, %ax
	movw	%ax, %fs
	movw	$0xffff, %ax
	movw	%ax, %gs
	/* saved = ctr = rdfs32(fs:A20_TEST_ADDR) (a20.c:62) */
	movl	%fs:A20_TEST_ADDR, %eax
	movl	%eax, a20_saved
	movl	%eax, %esi			/* ctr */
.La20t_loop:
	incl	%esi
	movl	%esi, %fs:A20_TEST_ADDR
	/* io_delay (a20.c:67) */
	xorl	%eax, %eax
	outb	%al, $0x80
	/* ok = rdgs32(gs:A20_TEST_ADDR_HI) ^ ctr (a20.c:68) */
	movl	%gs:A20_TEST_ADDR_HI, %eax
	xorl	%esi, %eax
	testl	%eax, %eax
	jnz	.La20t_out
	decl	a20_iter
	jnz	.La20t_loop
.La20t_out:
	/* wrfs32(saved, fs:A20_TEST_ADDR) (a20.c:72) */
	movl	a20_saved, %eax
	movl	%eax, %fs:A20_TEST_ADDR
	popw	%di
	popw	%si
	popw	%bx
	ret

/* ---- empty_8042 (a20.c:19-45): returns %eax 0 ok / nonzero error.
 * NOTE: baseline `while (loops--)` runs the body exactly MAX_8042_LOOPS
 * times; this decl-then-test form runs it one fewer time before giving
 * up — an unobservable off-by-one in a bounded retry budget. ---- */
empty_8042:
	pushw	%bx
	movl	$MAX_8042_LOOPS, loops_8042
	movw	$MAX_8042_FF, ffs_count
.Lempty_loop:
	decl	loops_8042
	jz	.Lempty_err
	/* io_delay */
	xorl	%eax, %eax
	outb	%al, $0x80
	inb	$0x64, %al			/* status */
	cmpb	$0xff, %al
	jne	.Lempty_notff
	decl	ffs_count
	jnz	.Lempty_notff
	movl	$1, %eax			/* assume no KBC present (a20.c:31-33) */
	jmp	.Lempty_out
.Lempty_notff:
	testb	$1, %al
	jz	.Lempty_check_in
	/* input buffer: read and discard (a20.c:35-37) */
	xorl	%eax, %eax
	outb	%al, $0x80
	inb	$0x60, %al
	jmp	.Lempty_loop
.Lempty_check_in:
	testb	$2, %al
	jnz	.Lempty_loop
	/* buffers empty: finished (a20.c:38-40) */
	xorl	%eax, %eax
.Lempty_out:
	popw	%bx
	ret
.Lempty_err:
	movl	$1, %eax
	jmp	.Lempty_out

/* ---- enable_a20_kbc (a20.c:98-110) ---- */
enable_a20_kbc:
	pushw	%ax
	call	empty_8042
	movb	$0xd1, %al			/* command write */
	outb	%al, $0x64
	call	empty_8042
	movb	$0xdf, %al			/* A20 on */
	outb	%al, $0x60
	call	empty_8042
	movb	$0xff, %al			/* null command (UHCI wants it) */
	outb	%al, $0x64
	call	empty_8042
	popw	%ax
	ret

/* ---- enable_a20_fast (a20.c:112-120) ---- */
enable_a20_fast:
	pushw	%ax
	inb	$0x92, %al
	orb	$0x02, %al			/* enable A20 */
	andb	$0xfe, %al			/* do not reset */
	outb	%al, $0x92
	popw	%ax
	ret

/* =====================================================================
 * Data
 * ===================================================================== */
	.section .data, "a"

/* messages (exact baseline strings) */
msg_a20_failed:
	.asciz	"A20 gate not responding, unable to boot...\n"	/* pm.c:40 */
msg_setup_corrupt:
	.asciz	"No setup signature found...\n"			/* header.S:618-619 */

/* kernel version string (format mirrors version.c: UTS_RELEASE " (" BY "@"
 * HOST ") " UTS_VERSION; consumed only by ancient loadlin-1.5 via the
 * kernel_version header field). Version identity: baseline 7.3.9 per the
 * recorded version-string decision (design doc). */
kernel_version:
	.asciz	"7.3.9 (ferrinux@ferrinux) #1 SMP PREEMPT_DYNAMIC"

/* Boot GDT (5 entries; bytes = ground truth from baseline setup.elf).
 * Index 1 intentionally empty (baseline leaves it zero). */
	.balign	16
gdt:	.quad	0x0000000000000000			/* [0] null */
	.quad	0x0000000000000000			/* [1] unused */
	.quad	0x00cf9b000000ffff			/* [2] BOOT_CS  sel 0x10 */
	.quad	0x00cf93000000ffff			/* [3] BOOT_DS  sel 0x18 */
	.quad	0x0000890010000067			/* [4] BOOT_TSS sel 0x20 */
	.set	gdt_limit, (. - gdt) - 1		/* 39 = 0x27 (limit = size-1) */

/* GDTR for lgdt (32-bit operand form: u16 limit + u32 base; the base field
 * is runtime-patched with the relocated GDT address (ds<<4 + gdt) before
 * lgdtl — pm.c:80-84 keeps the descriptor in memory for Xen HVM compat). */
	.balign	4
gdt_ptr:
	.word	gdt_limit
	.long	0					/* patched at runtime: gdt_ptr base */

/* Null IDT descriptor for lidtl (pm.c:67-70: static {0, 0}). */
	.balign	4
idt_desc_null:
	.word	0
	.long	0

/* =====================================================================
 * Signature section (symbol definitions setup_size/setup_sects and the
 * sector-count ASSERTs live in setup.ld at link time, mirroring baseline
 * setup.ld:42-47; setup_sig symbol is defined here at the data itself)
 * ===================================================================== */
	.section .signature, "a"
	.globl	setup_sig
setup_sig:
	.long	0x5a5aaa55

/* =====================================================================
 * BSS (zeroed by start_of_setup before use)
 * ===================================================================== */
	.section .bss, "aw", @nobits
	.balign	16
	.globl	zp_boot_params
zp_boot_params:
	.fill	4096, 1, 0			/* struct boot_params (zeropage) */
	.balign	16
e820_tempbuf:
	.fill	20, 1, 0			/* struct boot_e820_entry (20B, memory.c:26) */
	.balign	4
a20_saved:
	.fill	4, 1, 0
	.balign	4
loops_8042:
	.fill	4, 1, 0
a20_iter:
	.fill	4, 1, 0
	.balign	2
a20_loops:
	.fill	2, 1, 0
ffs_count:
	.fill	2, 1, 0
kbc_err:
	.fill	2, 1, 0
e820_count:
	.fill	2, 1, 0
heap_end_sym:
	.fill	2, 1, 0
	.balign	2
video_adapter:
	.fill	1, 1, 0			/* video-mode.c:25 int adapter (0 =
					 * ADAPTER_CGA initial value) */
video_force_x:
	.fill	2, 1, 0			/* video-mode.c:26 (vga_set_mode
					 * sets 80 before store call #2) */
video_force_y:
	.fill	2, 1, 0
/* __bss_start / __bss_end / _end are provided by the linker script
 * (arch/x86/boot/setup.ld), mirroring baseline setup.ld:56-61. */