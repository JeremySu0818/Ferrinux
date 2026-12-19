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
	.globl g_ring1
g_ring1:	.space 256
	.globl g_ring12
g_ring12: .space 256
	.globl g_ring1_idx
g_ring1_idx: .space 4
	.globl g_ring12_idx
g_ring12_idx: .space 4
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
	pushl %eax
	pushl %edx
	incl g_irq1
	movl g_ring1_idx, %ecx
	leal g_ring1(%ecx), %edx
	inb $0x64, %al
	inb $0x60, %al
	movb %al, (%edx)
	incl g_ring1_idx
	andl $255, g_ring1_idx
	movb $0x20, %al
	outb %al, $0x20
	popl %edx
	popl %eax
	iret

	.globl stub_irq12
stub_irq12:
	pushl %eax
	pushl %edx
	incl g_irq12
	movl g_ring12_idx, %ecx
	leal g_ring12(%ecx), %edx
	inb $0x64, %al
	inb $0x60, %al
	movb %al, (%edx)
	incl g_ring12_idx
	andl $255, g_ring12_idx
	movb $0x20, %al
	outb %al, $0xA0
	outb %al, $0x20
	popl %edx
	popl %eax
	iret

	.bss
	.align 16
stack:	.space 65536
stack_top:
