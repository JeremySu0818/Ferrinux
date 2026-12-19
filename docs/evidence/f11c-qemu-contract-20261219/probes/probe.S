	.section .note,"a",@note
	.align 4
	.long 4			/* namesz */
	.long 4			/* descsz */
	.long 18		/* XEN_ELFNOTE_PHYS32_ENTRY */
	.asciz "Xen"
	.align 4
	.long _start
	.section .text
	.globl _start
_start:
	movl $stack_top, %esp
	call probe_main
	hlt
1:	hlt
	jmp 1b
	.bss
	.align 16
stack:	.space 65536
stack_top:
