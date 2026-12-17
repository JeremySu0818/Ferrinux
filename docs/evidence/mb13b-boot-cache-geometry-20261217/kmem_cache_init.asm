# kmem_cache_init disassembly — the create_boot_cache call sites
# Reference build: defconfig-20261217T021654Z, vmlinux.unstripped (no BTF/DWARF;
# the sizes/flags are the compiled immediates at the call sites).
# Source: mm/slub.c:8741-8803 (kmem_cache_init).


vmlinux.unstripped:     file format elf64-x86-64


Disassembly of section .init.text:

ffffffff8360cc80 <kmem_cache_init>:
ffffffff8360cc80:	f3 0f 1e fa          	endbr64
ffffffff8360cc84:	41 57                	push   %r15
ffffffff8360cc86:	41 56                	push   %r14
ffffffff8360cc88:	41 55                	push   %r13
ffffffff8360cc8a:	41 54                	push   %r12
ffffffff8360cc8c:	55                   	push   %rbp
ffffffff8360cc8d:	53                   	push   %rbx
ffffffff8360cc8e:	48 83 ec 40          	sub    $0x40,%rsp
ffffffff8360cc92:	65 48 8b 05 6e 43 28 	mov    %gs:0x28436e(%rip),%rax        # ffffffff83891008 <__stack_chk_guard>
ffffffff8360cc99:	00 
ffffffff8360cc9a:	48 89 44 24 38       	mov    %rax,0x38(%rsp)
ffffffff8360cc9f:	31 c0                	xor    %eax,%eax
ffffffff8360cca1:	66 90                	xchg   %ax,%ax
ffffffff8360cca3:	31 ff                	xor    %edi,%edi
ffffffff8360cca5:	eb 05                	jmp    ffffffff8360ccac <kmem_cache_init+0x2c>
ffffffff8360cca7:	bf 01 00 00 00       	mov    $0x1,%edi
ffffffff8360ccac:	e8 3f a9 03 00       	call   ffffffff836475f0 <hash_pointers_finalize>
ffffffff8360ccb1:	48 8b 05 40 7b ad ff 	mov    -0x5284c0(%rip),%rax        # ffffffff830e47f8 <node_states+0x18>
ffffffff8360ccb8:	48 c7 05 f5 25 30 00 	movq   $0xffffffff836b2040,0x3025f5(%rip)        # ffffffff8390f2b8 <kmem_cache_node>
ffffffff8360ccbf:	40 20 6b 83 
ffffffff8360ccc3:	48 c7 05 d2 07 30 00 	movq   $0xffffffff836b2500,0x3007d2(%rip)        # ffffffff8390d4a0 <kmem_cache>
ffffffff8360ccca:	00 25 6b 83 
ffffffff8360ccce:	48 85 c0             	test   %rax,%rax
ffffffff8360ccd1:	74 5b                	je     ffffffff8360cd2e <kmem_cache_init+0xae>
ffffffff8360ccd3:	f3 48 0f bc c0       	tzcnt  %rax,%rax
ffffffff8360ccd8:	48 83 f8 3f          	cmp    $0x3f,%rax
ffffffff8360ccdc:	77 50                	ja     ffffffff8360cd2e <kmem_cache_init+0xae>
ffffffff8360ccde:	ba 40 00 00 00       	mov    $0x40,%edx
ffffffff8360cce3:	48 39 d0             	cmp    %rdx,%rax
ffffffff8360cce6:	48 0f 47 c2          	cmova  %rdx,%rax
ffffffff8360ccea:	89 c2                	mov    %eax,%edx
ffffffff8360ccec:	f0 48 0f ab 15 13 36 	lock bts %rdx,0x303613(%rip)        # ffffffff83910308 <slab_nodes>
ffffffff8360ccf3:	30 00 
ffffffff8360ccf5:	8d 48 01             	lea    0x1(%rax),%ecx
ffffffff8360ccf8:	83 f8 3f             	cmp    $0x3f,%eax
ffffffff8360ccfb:	74 13                	je     ffffffff8360cd10 <kmem_cache_init+0x90>
ffffffff8360ccfd:	48 c7 c2 ff ff ff ff 	mov    $0xffffffffffffffff,%rdx
ffffffff8360cd04:	48 d3 e2             	shl    %cl,%rdx
ffffffff8360cd07:	48 23 15 ea 7a ad ff 	and    -0x528516(%rip),%rdx        # ffffffff830e47f8 <node_states+0x18>
ffffffff8360cd0e:	75 07                	jne    ffffffff8360cd17 <kmem_cache_init+0x97>
ffffffff8360cd10:	ba 40 00 00 00       	mov    $0x40,%edx
ffffffff8360cd15:	eb 05                	jmp    ffffffff8360cd1c <kmem_cache_init+0x9c>
ffffffff8360cd17:	f3 48 0f bc d2       	tzcnt  %rdx,%rdx
ffffffff8360cd1c:	b8 40 00 00 00       	mov    $0x40,%eax
ffffffff8360cd21:	48 39 c2             	cmp    %rax,%rdx
ffffffff8360cd24:	48 0f 46 c2          	cmovbe %rdx,%rax
ffffffff8360cd28:	48 83 fa 3f          	cmp    $0x3f,%rdx
ffffffff8360cd2c:	76 bc                	jbe    ffffffff8360ccea <kmem_cache_init+0x6a>
ffffffff8360cd2e:	48 8b 05 b3 7a ad ff 	mov    -0x52854d(%rip),%rax        # ffffffff830e47e8 <node_states+0x8>
ffffffff8360cd35:	48 85 c0             	test   %rax,%rax
ffffffff8360cd38:	74 5b                	je     ffffffff8360cd95 <kmem_cache_init+0x115>
ffffffff8360cd3a:	f3 48 0f bc c0       	tzcnt  %rax,%rax
ffffffff8360cd3f:	48 83 f8 3f          	cmp    $0x3f,%rax
ffffffff8360cd43:	77 50                	ja     ffffffff8360cd95 <kmem_cache_init+0x115>
ffffffff8360cd45:	ba 40 00 00 00       	mov    $0x40,%edx
ffffffff8360cd4a:	48 39 d0             	cmp    %rdx,%rax
ffffffff8360cd4d:	48 0f 47 c2          	cmova  %rdx,%rax
ffffffff8360cd51:	89 c2                	mov    %eax,%edx
ffffffff8360cd53:	f0 48 0f ab 15 a4 35 	lock bts %rdx,0x3035a4(%rip)        # ffffffff83910300 <slab_barn_nodes>
ffffffff8360cd5a:	30 00 
ffffffff8360cd5c:	8d 48 01             	lea    0x1(%rax),%ecx
ffffffff8360cd5f:	83 f8 3f             	cmp    $0x3f,%eax
ffffffff8360cd62:	74 13                	je     ffffffff8360cd77 <kmem_cache_init+0xf7>
ffffffff8360cd64:	48 c7 c2 ff ff ff ff 	mov    $0xffffffffffffffff,%rdx
ffffffff8360cd6b:	48 d3 e2             	shl    %cl,%rdx
ffffffff8360cd6e:	48 23 15 73 7a ad ff 	and    -0x52858d(%rip),%rdx        # ffffffff830e47e8 <node_states+0x8>
ffffffff8360cd75:	75 07                	jne    ffffffff8360cd7e <kmem_cache_init+0xfe>
ffffffff8360cd77:	ba 40 00 00 00       	mov    $0x40,%edx
ffffffff8360cd7c:	eb 05                	jmp    ffffffff8360cd83 <kmem_cache_init+0x103>
ffffffff8360cd7e:	f3 48 0f bc d2       	tzcnt  %rdx,%rdx
ffffffff8360cd83:	b8 40 00 00 00       	mov    $0x40,%eax
ffffffff8360cd88:	48 39 c2             	cmp    %rax,%rdx
ffffffff8360cd8b:	48 0f 46 c2          	cmovbe %rdx,%rax
ffffffff8360cd8f:	48 83 fa 3f          	cmp    $0x3f,%rdx
ffffffff8360cd93:	76 bc                	jbe    ffffffff8360cd51 <kmem_cache_init+0xd1>
ffffffff8360cd95:	48 8b 3d 1c 25 30 00 	mov    0x30251c(%rip),%rdi        # ffffffff8390f2b8 <kmem_cache_node>
ffffffff8360cd9c:	45 31 c9             	xor    %r9d,%r9d
ffffffff8360cd9f:	45 31 c0             	xor    %r8d,%r8d
ffffffff8360cda2:	31 ed                	xor    %ebp,%ebp
ffffffff8360cda4:	b9 10 00 02 00       	mov    $0x20010,%ecx
ffffffff8360cda9:	ba 40 00 00 00       	mov    $0x40,%edx
ffffffff8360cdae:	48 c7 c6 1d f8 cb 82 	mov    $0xffffffff82cbf81d,%rsi
ffffffff8360cdb5:	e8 36 be ff ff       	call   ffffffff83608bf0 <create_boot_cache>
ffffffff8360cdba:	45 31 c9             	xor    %r9d,%r9d
ffffffff8360cdbd:	45 31 c0             	xor    %r8d,%r8d
ffffffff8360cdc0:	b9 10 00 02 00       	mov    $0x20010,%ecx
ffffffff8360cdc5:	8b 15 fd 79 ad ff    	mov    -0x528603(%rip),%edx        # ffffffff830e47c8 <nr_node_ids>
ffffffff8360cdcb:	48 8b 3d ce 06 30 00 	mov    0x3006ce(%rip),%rdi        # ffffffff8390d4a0 <kmem_cache>
ffffffff8360cdd2:	48 c7 c6 2d f8 cb 82 	mov    $0xffffffff82cbf82d,%rsi
ffffffff8360cdd9:	c7 05 e5 06 30 00 01 	movl   $0x1,0x3006e5(%rip)        # ffffffff8390d4c8 <slab_state>
ffffffff8360cde0:	00 00 00 
ffffffff8360cde3:	c1 e2 04             	shl    $0x4,%edx
ffffffff8360cde6:	81 c2 b8 00 00 00    	add    $0xb8,%edx
ffffffff8360cdec:	e8 ff bd ff ff       	call   ffffffff83608bf0 <create_boot_cache>
ffffffff8360cdf1:	48 c7 c7 00 25 6b 83 	mov    $0xffffffff836b2500,%rdi
ffffffff8360cdf8:	e8 b3 fd ff ff       	call   ffffffff8360cbb0 <bootstrap>
ffffffff8360cdfd:	48 c7 c7 40 20 6b 83 	mov    $0xffffffff836b2040,%rdi
ffffffff8360ce04:	48 89 05 95 06 30 00 	mov    %rax,0x300695(%rip)        # ffffffff8390d4a0 <kmem_cache>
ffffffff8360ce0b:	e8 a0 fd ff ff       	call   ffffffff8360cbb0 <bootstrap>
ffffffff8360ce10:	48 89 05 a1 24 30 00 	mov    %rax,0x3024a1(%rip)        # ffffffff8390f2b8 <kmem_cache_node>
ffffffff8360ce17:	e8 a4 bf ff ff       	call   ffffffff83608dc0 <setup_kmalloc_cache_index_table>
ffffffff8360ce1c:	e8 bf bf ff ff       	call   ffffffff83608de0 <create_kmalloc_caches>
ffffffff8360ce21:	45 31 e4             	xor    %r12d,%r12d
ffffffff8360ce24:	4e 8b b4 e5 00 a8 d2 	mov    -0x7d2d5800(%rbp,%r12,8),%r14
ffffffff8360ce2b:	82 
ffffffff8360ce2c:	4d 85 f6             	test   %r14,%r14
ffffffff8360ce2f:	0f 84 87 01 00 00    	je     ffffffff8360cfbc <kmem_cache_init+0x33c>
ffffffff8360ce35:	41 83 7e 2c 00       	cmpl   $0x0,0x2c(%r14)
ffffffff8360ce3a:	0f 85 7c 01 00 00    	jne    ffffffff8360cfbc <kmem_cache_init+0x33c>
ffffffff8360ce40:	48 8d 7c 24 10       	lea    0x10(%rsp),%rdi
ffffffff8360ce45:	31 c0                	xor    %eax,%eax
ffffffff8360ce47:	b9 0a 00 00 00       	mov    $0xa,%ecx
ffffffff8360ce4c:	f3 ab                	rep stos %eax,(%rdi)
ffffffff8360ce4e:	48 8d 74 24 10       	lea    0x10(%rsp),%rsi
ffffffff8360ce53:	4c 89 f7             	mov    %r14,%rdi
ffffffff8360ce56:	e8 15 4c f4 fd       	call   ffffffff81551a70 <calculate_sheaf_capacity>
ffffffff8360ce5b:	41 89 c5             	mov    %eax,%r13d
ffffffff8360ce5e:	85 c0                	test   %eax,%eax
ffffffff8360ce60:	0f 84 56 01 00 00    	je     ffffffff8360cfbc <kmem_cache_init+0x33c>
ffffffff8360ce66:	48 8b 1d 93 34 30 00 	mov    0x303493(%rip),%rbx        # ffffffff83910300 <slab_barn_nodes>
ffffffff8360ce6d:	48 85 db             	test   %rbx,%rbx
ffffffff8360ce70:	0f 84 ad 00 00 00    	je     ffffffff8360cf23 <kmem_cache_init+0x2a3>
ffffffff8360ce76:	f3 48 0f bc db       	tzcnt  %rbx,%rbx
ffffffff8360ce7b:	48 83 fb 3f          	cmp    $0x3f,%rbx
ffffffff8360ce7f:	0f 87 9e 00 00 00    	ja     ffffffff8360cf23 <kmem_cache_init+0x2a3>
ffffffff8360ce85:	b8 40 00 00 00       	mov    $0x40,%eax
ffffffff8360ce8a:	48 39 c3             	cmp    %rax,%rbx
ffffffff8360ce8d:	48 0f 47 d8          	cmova  %rax,%rbx
ffffffff8360ce91:	48 8b 3d 98 d9 71 ff 	mov    -0x8e2668(%rip),%rdi        # ffffffff82d2a830 <kmalloc_caches+0x30>
ffffffff8360ce98:	b9 38 00 00 00       	mov    $0x38,%ecx
ffffffff8360ce9d:	89 da                	mov    %ebx,%edx
ffffffff8360ce9f:	be c0 0c 00 00       	mov    $0xcc0,%esi
ffffffff8360cea4:	e8 67 fc f4 fd       	call   ffffffff8155cb10 <__kmalloc_cache_node_noprof>
ffffffff8360cea9:	48 85 c0             	test   %rax,%rax
ffffffff8360ceac:	0f 84 fa 00 00 00    	je     ffffffff8360cfac <kmem_cache_init+0x32c>
ffffffff8360ceb2:	31 d2                	xor    %edx,%edx
ffffffff8360ceb4:	31 c9                	xor    %ecx,%ecx
ffffffff8360ceb6:	89 10                	mov    %edx,(%rax)
ffffffff8360ceb8:	48 8d 50 08          	lea    0x8(%rax),%rdx
ffffffff8360cebc:	48 89 50 08          	mov    %rdx,0x8(%rax)
ffffffff8360cec0:	48 89 50 10          	mov    %rdx,0x10(%rax)
ffffffff8360cec4:	48 8d 50 18          	lea    0x18(%rax),%rdx
ffffffff8360cec8:	48 89 50 18          	mov    %rdx,0x18(%rax)
ffffffff8360cecc:	48 89 50 20          	mov    %rdx,0x20(%rax)
ffffffff8360ced0:	89 da                	mov    %ebx,%edx
ffffffff8360ced2:	48 c1 e2 04          	shl    $0x4,%rdx
ffffffff8360ced6:	48 89 48 28          	mov    %rcx,0x28(%rax)
ffffffff8360ceda:	48 89 48 30          	mov    %rcx,0x30(%rax)
ffffffff8360cede:	8d                   	.byte 0x8d
ffffffff8360cedf:	4b                   	rex.WXB

# --- name strings (.rodata) ---
Contents of section .rodata:
 ffffffff82cbf81d 6b6d65 6d5f6361 6368655f 6e6f6465 00 kmem_cache_node.
 ffffffff82cbf82d 6b6d65 6d5f6361 63686500 736c7562 3a kmem_cache.slub:
 ffffffff82cbf83d 646561                               dea             
