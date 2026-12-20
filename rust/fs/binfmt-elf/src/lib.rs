//! `fs/binfmt_elf.c` `load_elf_binary` subset (pinned
//! v7.3.9), ELF64 only: header validation, program-header
//! walk, `PT_LOAD` segment collection, and the initial
//! user-stack layout (`create_elf_tables` shape: argv,
//! envp, auxv with AT_PHDR/AT_PHENT/AT_PHNUM/AT_ENTRY).
//!
//! `ET_DYN` (PIE) relocation is not modeled — the fixture
//! `/init` is `ET_EXEC`. `PT_INTERP` is rejected (no
//! dynamic loader yet). Segment copying is left to the
//! caller (the payload copies into the identity-mapped
//! user address space); this crate produces the plan.

#![no_std]

pub const EINVAL: i32 = 22;
pub const ENOEXEC: i32 = 8;
pub const ENOMEM: i32 = 12;

pub const ELFCLASS64: u8 = 2;
pub const ELFDATA2LSB: u8 = 1;
pub const ET_EXEC: u16 = 2;
pub const EM_X86_64: u16 = 62;
pub const PT_LOAD: u32 = 1;
pub const PT_INTERP: u32 = 3;
pub const PT_PHDR: u32 = 6;

pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;
pub const PF_R: u32 = 4;

pub const AT_NULL: u64 = 0;
pub const AT_PHDR: u64 = 3;
pub const AT_PHENT: u64 = 4;
pub const AT_PHNUM: u64 = 5;
pub const AT_PAGESZ: u64 = 6;
pub const AT_ENTRY: u64 = 9;
pub const AT_UID: u64 = 11;
pub const AT_EUID: u64 = 12;
pub const AT_GID: u64 = 13;
pub const AT_EGID: u64 = 14;
pub const AT_HWCAP: u64 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadSegment {
    pub vaddr: u64,
    pub file_offset: u64,
    pub file_size: u64,
    pub mem_size: u64,
    pub flags: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfPlan {
    pub entry: u64,
    pub phdr_addr: u64,
    pub phentsize: u64,
    pub phnum: u64,
    pub segments: [Option<LoadSegment>; 8],
    pub n_segments: usize,
}

fn rd16(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(off..off + 2)?.try_into().ok()?))
}
fn rd32(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}
fn rd64(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(off..off + 8)?.try_into().ok()?))
}

/// `load_elf_binary` header + program-header walk.
pub fn parse_elf(bytes: &[u8]) -> Result<ElfPlan, i32> {
    if bytes.len() < 64 || &bytes[0..4] != b"\x7fELF" {
        return Err(ENOEXEC);
    }
    if bytes[4] != ELFCLASS64 || bytes[5] != ELFDATA2LSB {
        return Err(ENOEXEC);
    }
    let etype = rd16(bytes, 16).ok_or(ENOEXEC)?;
    let machine = rd16(bytes, 18).ok_or(ENOEXEC)?;
    if etype != ET_EXEC || machine != EM_X86_64 {
        return Err(ENOEXEC);
    }
    let entry = rd64(bytes, 24).ok_or(ENOEXEC)?;
    let phoff = rd64(bytes, 32).ok_or(ENOEXEC)?;
    let phentsize = rd16(bytes, 54).ok_or(ENOEXEC)? as u64;
    let phnum = rd16(bytes, 56).ok_or(ENOEXEC)? as u64;
    if phentsize < 56 || phnum == 0 || phnum > 64 {
        return Err(ENOEXEC);
    }
    let mut plan = ElfPlan {
        entry,
        phdr_addr: 0,
        phentsize,
        phnum,
        segments: [const { None }; 8],
        n_segments: 0,
    };
    // AT_PHDR: the phdr table's runtime address — the
    // vaddr of the PT_LOAD containing e_phoff, plus the
    // offset within that segment.
    let mut load_base: Option<(u64, u64)> = None; // (vaddr, file_offset)
    for i in 0..phnum as usize {
        let off = (phoff as usize)
            .checked_add(i * phentsize as usize)
            .ok_or(ENOEXEC)?;
        let p_type = rd32(bytes, off).ok_or(ENOEXEC)?;
        if p_type == PT_INTERP {
            return Err(ENOEXEC); // no dynamic loader yet
        }
        if p_type != PT_LOAD {
            continue;
        }
        let p_offset = rd64(bytes, off + 8).ok_or(ENOEXEC)?;
        let p_vaddr = rd64(bytes, off + 16).ok_or(ENOEXEC)?;
        let p_filesz = rd64(bytes, off + 32).ok_or(ENOEXEC)?;
        let p_memsz = rd64(bytes, off + 40).ok_or(ENOEXEC)?;
        let p_flags = rd32(bytes, off + 4).ok_or(ENOEXEC)?;
        if p_memsz < p_filesz
            || p_offset
                .checked_add(p_filesz)
                .is_none_or(|e| e > bytes.len() as u64)
        {
            return Err(ENOEXEC);
        }
        if load_base.is_none() && p_offset <= phoff && phoff < p_offset + p_filesz {
            load_base = Some((p_vaddr, p_offset));
        }
        if plan.n_segments >= plan.segments.len() {
            return Err(ENOEXEC);
        }
        plan.segments[plan.n_segments] = Some(LoadSegment {
            vaddr: p_vaddr,
            file_offset: p_offset,
            file_size: p_filesz,
            mem_size: p_memsz,
            flags: p_flags,
        });
        plan.n_segments += 1;
    }
    if plan.n_segments == 0 {
        return Err(ENOEXEC);
    }
    let (base_vaddr, base_off) = load_base.ok_or(ENOEXEC)?;
    plan.phdr_addr = base_vaddr + (phoff - base_off);
    Ok(plan)
}

/// Build the initial user stack in `stack` (the region
/// `[stack_base, stack_top)`), growing downward from
/// `stack_top`. Layout (binfmt_elf create_elf_tables):
/// strings, then (argv, envp, auxv) pointers, argc at the
/// final rsp. Returns the new rsp (absolute address).
/// `stack_top` is the absolute address of `stack`'s end.
pub fn build_initial_stack(
    stack: &mut [u8],
    stack_top: u64,
    plan: &ElfPlan,
    argv: &[&[u8]],
) -> Result<u64, i32> {
    let mut sp = stack.len();
    fn push_bytes(
        stack: &mut [u8],
        sp: &mut usize,
        stack_top: u64,
        data: &[u8],
    ) -> Result<u64, i32> {
        if data.len() > *sp {
            return Err(ENOMEM);
        }
        *sp -= data.len();
        stack[*sp..*sp + data.len()].copy_from_slice(data);
        Ok(stack_top - (stack.len() as u64) + (*sp as u64))
    }
    fn push_u64(stack: &mut [u8], sp: &mut usize, v: u64) -> Result<(), i32> {
        if 8 > *sp {
            return Err(ENOMEM);
        }
        *sp -= 8;
        stack[*sp..*sp + 8].copy_from_slice(&v.to_le_bytes());
        Ok(())
    }
    // Strings (argv, in reverse so argv[0] ends lowest).
    let mut argv_ptrs = [0u64; 8];
    for (i, arg) in argv.iter().enumerate().rev() {
        if i >= 8 {
            return Err(ENOMEM);
        }
        let mut s = [0u8; 128];
        if arg.len() >= s.len() {
            return Err(ENOMEM);
        }
        s[..arg.len()].copy_from_slice(arg);
        argv_ptrs[i] = push_bytes(stack, &mut sp, stack_top, &s[..=arg.len()])?;
    }
    // argv array (NULL-terminated): push NULL first
    // (highest), then argv[n-1] .. argv[0] so argv[0]
    // sits at the lowest array address.
    push_u64(stack, &mut sp, 0)?;
    for ptr in argv_ptrs[..argv.len()].iter().rev() {
        push_u64(stack, &mut sp, *ptr)?;
    }
    let argv_array_addr = stack_top - (stack.len() as u64) + (sp as u64);
    // envp: single NULL.
    push_u64(stack, &mut sp, 0)?;
    let envp_addr = stack_top - (stack.len() as u64) + (sp as u64);
    // auxv pairs, pushed in reverse so AT_NULL is first.
    let auxv: [(u64, u64); 9] = [
        (AT_PHDR, plan.phdr_addr),
        (AT_PHENT, plan.phentsize),
        (AT_PHNUM, plan.phnum),
        (AT_PAGESZ, 4096),
        (AT_ENTRY, plan.entry),
        (AT_UID, 0),
        (AT_EUID, 0),
        (AT_GID, 0),
        (AT_EGID, 0),
    ];
    // auxv: push the terminator first (highest), then the
    // pairs in reverse so AT_PHDR is pushed last and sits
    // at the lowest pair.
    push_u64(stack, &mut sp, 0)?;
    push_u64(stack, &mut sp, AT_NULL)?;
    for (k, v) in auxv.iter().rev() {
        push_u64(stack, &mut sp, *v)?;
        push_u64(stack, &mut sp, *k)?;
    }
    // rsp layout from the top: argc, argv_ptr, envp_ptr,
    // then the argv array, envp array, auxv array (already
    // pushed above, in that order from high to low).
    push_u64(stack, &mut sp, envp_addr)?;
    push_u64(stack, &mut sp, argv_array_addr)?;
    push_u64(stack, &mut sp, argv.len() as u64)?;
    Ok(stack_top - (stack.len() as u64) + (sp as u64))
}
