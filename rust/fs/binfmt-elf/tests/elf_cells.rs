use fs_binfmt_elf::*;

fn make_elf(entry: u64, phdr_vaddr: u64) -> Vec<u8> {
    let mut b = vec![0u8; 0x200];
    b[0..4].copy_from_slice(b"\x7fELF");
    b[4] = 2; // ELFCLASS64
    b[5] = 1; // LSB
    b[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    b[18..20].copy_from_slice(&62u16.to_le_bytes()); // EM_X86_64
    b[24..32].copy_from_slice(&entry.to_le_bytes());
    b[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
    b[54..56].copy_from_slice(&56u16.to_le_bytes()); // phentsize
    b[56..58].copy_from_slice(&2u16.to_le_bytes()); // phnum
                                                    // phdr 0: PT_LOAD at file offset 0 -> vaddr phdr_vaddr
    b[64..68].copy_from_slice(&1u32.to_le_bytes());
    b[64 + 8..64 + 16].copy_from_slice(&0u64.to_le_bytes());
    b[64 + 16..64 + 24].copy_from_slice(&phdr_vaddr.to_le_bytes());
    b[64 + 32..64 + 40].copy_from_slice(&0x100u64.to_le_bytes());
    b[64 + 40..64 + 48].copy_from_slice(&0x200u64.to_le_bytes());
    // phdr 1: PT_PHDR
    b[120..124].copy_from_slice(&6u32.to_le_bytes());
    b[120 + 16..120 + 24].copy_from_slice(&(phdr_vaddr + 64).to_le_bytes());
    b
}

#[test]
fn parses_exec_and_phdr_addr() {
    let b = make_elf(0x2013b0, 0x200000);
    let plan = parse_elf(&b).unwrap();
    assert_eq!(plan.entry, 0x2013b0);
    assert_eq!(plan.phdr_addr, 0x200040);
    assert_eq!(plan.phnum, 2);
    assert_eq!(plan.n_segments, 1);
    let seg = plan.segments[0].unwrap();
    assert_eq!(seg.vaddr, 0x200000);
    assert_eq!(seg.mem_size, 0x200);
}

#[test]
fn rejects_bad_magic_and_dyn() {
    assert_eq!(parse_elf(&[0u8; 64]), Err(ENOEXEC));
    let mut b = make_elf(0x1000, 0x200000);
    b[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
    assert_eq!(parse_elf(&b), Err(ENOEXEC));
}

#[test]
fn initial_stack_layout() {
    let b = make_elf(0x2013b0, 0x200000);
    let plan = parse_elf(&b).unwrap();
    let top: u64 = 0x10000000;
    let mut stack = vec![0u8; 4096];
    let rsp = build_initial_stack(&mut stack, top, &plan, &[b"/init"]).unwrap();
    let off = (rsp - (top - 4096)) as usize;
    let rd = |o: usize| u64::from_le_bytes(stack[o..o + 8].try_into().unwrap());
    assert_eq!(rd(off), 1); // argc
    let argv_ptr = rd(off + 8);
    let envp_ptr = rd(off + 16);
    // argv array: argv[0] pointer, then NULL.
    let argv_off = (argv_ptr - (top - 4096)) as usize;
    let str_ptr = rd(argv_off);
    assert_eq!(rd(argv_off + 8), 0);
    let str_off = (str_ptr - (top - 4096)) as usize;
    assert_eq!(&stack[str_off..str_off + 6], b"/init\0");
    // envp: single NULL.
    assert_eq!(rd((envp_ptr - (top - 4096)) as usize), 0);
    // auxv sits below envp (10 pairs: 9 entries + AT_NULL).
    let aux_off = (envp_ptr - (top - 4096)) as usize - 10 * 16;
    assert_eq!(rd(aux_off), AT_PHDR);
    assert_eq!(rd(aux_off + 8), plan.phdr_addr);
    // last pair is AT_NULL.
    let last = rd(aux_off + 9 * 16);
    assert_eq!(last, AT_NULL);
}
