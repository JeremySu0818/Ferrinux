	.section .note,"a",@note
	.align 4
	.long 4
	.long 4
	.long 18
	.asciz "Xen"
	.align 4
	.long _start
	.bss
	.align 4
	.globl g_irq1
g_irq1:	.space 4
	.globl g_irq12
g_irq12: .space 4
	.section .text
	.globl _start
_start:
	movl $stack_top, %esp
	call probe_main
	hlt
1:	hlt
	jmp 1b

	.globl stub_irq1
stub_irq1:
	incl g_irq1
	movb $0x20, %al
	outb %al, $0x20
	iret

	.globl stub_irq12
stub_irq12:
	incl g_irq12
	movb $0x20, %al
	outb %al, $0xA0
	outb %al, $0x20
	iret

	.bss
	.align 16
stack:	.space 65536
stack_top:
