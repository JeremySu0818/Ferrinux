#!/usr/bin/env python3
"""F.16d-1 pre-implementation derivation model (run 2026-12-20, ALL
MATCH on all four fixture geometries).

Independent host-side translation of the pinned C chain:

  raw golden BIOS-e820 table
    -> trim_bios_range (setup.c:753-775: e820__range_update(0,
       PAGE_SIZE, RAM->RESERVED) + e820__range_remove(BIOS_BEGIN=
       0xa0000, 0x60000, RAM) — constants per payload
       rust/arch/x86/kernel/e820/src/trim.rs:34-35)
    -> e820__register_nosave_regions (e820.c:784-801) +
       register_nosave_region print (snapshot.c:996-1021,
       limit_pfn = max_pfn = e820__end_of_ram_pfn)
    -> e820__setup_pci_gap (e820.c:680-714, e820_search_gap
       :629-678, MAX_GAP_END=SZ_4G, seed SZ_4M, >= ties take last)

compared byte-exactly (after timestamp strip) against the golden
`PM: hibernation: Registered nosave memory:` lines and the
`[gap …] available for PCI devices` line of each
tests/golden/reference-<geom>-boot.log.

Key fixture-shape findings this model established BEFORE coding:
- the PCI-gap line is PER-GEOMETRY, not constant:
    m256     [gap 0x10000000-0xafffffff]
    m512     [gap 0x20000000-0xafffffff]
    m2048    [gap 0xc0000000-0xfed1bfff]
    m4096    [gap 0xc0000000-0xfed1bfff]
  (QEMU extends the device-reserved entry above RAM to the
  configured memory ceiling, so the largest [0,4G) gap starts at
  the ceiling until RAM exceeds 0xc0000000-worth of layout; from
  there the c0000000-fed1bfff hole wins).
- nosave line counts: m256/m512/m2048 = 2, m4096 = 3 (the extra
  low-RAM->high-RAM gap line).
- the final register_nosave_region(PFN_DOWN(last_addr), max_pfn)
  call is start == end == max_pfn on EVERY geometry (max_pfn
  values 0xffdf/0x1ffdf/0x7ffdf/0x180000) => SILENT.
- the beyond-last-entry search leg is inert on every geometry
  (last entry [0xfd00000000-0xffffffffff] ends above SZ_4G).
"""
import re

PAGE = 0x1000


def pfn_down(x):
    return x >> 12


def pfn_up(x):
    return (x + PAGE - 1) >> 12


def fmt(v):
    return "%#010x" % v  # C %#010llx (width-10 TOTAL, prefix incl.)


def entries_of(path):
    out = []
    for l in open(path, "rb").read().decode("latin1").splitlines():
        m = re.search(r"BIOS-e820: \[mem (0x[0-9a-f]+)-(0x[0-9a-f]+)\]\s+(.*)", l)
        if m:
            a = int(m.group(1), 16)
            b = int(m.group(2), 16)
            t = m.group(3).strip()
            ty = 1 if t == "System RAM" else (2 if "reserved" in t else 3)
            out.append([a, b - a + 1, ty])
    return out


def trim(entries):
    res = []
    for a, s, t in entries:
        if t == 1 and a < PAGE < a + s:
            res.append([a, PAGE - a, 2])
            res.append([PAGE, a + s - PAGE, 1])
        elif t == 1 and a < PAGE and a + s <= PAGE:
            res.append([a, s, 2])
        else:
            res.append([a, s, t])
    BS, BE = 0xA0000, 0x100000  # BIOS_BEGIN / BIOS_END
    out = []
    for a, s, t in res:
        if t == 1:
            e = a + s
            if a < BE and e > BS:
                if a < BS:
                    out.append([a, BS - a, 1])
                if e > BE:
                    out.append([BE, e - BE, 1])
            else:
                out.append([a, s, t])
        else:
            out.append([a, s, t])
    return out


def nosave(entries, limit_pfn):
    lines = []
    last = 0

    def reg(sp, ep):
        if sp >= ep:
            return
        lines.append(
            "PM: hibernation: Registered nosave memory: [mem %s-%s]"
            % (fmt(sp << 12), fmt((ep << 12) - 1))
        )

    for a, s, t in entries:
        if t != 1:
            continue
        if last < a:
            reg(pfn_down(last), pfn_up(a))
        last = a + s
    reg(pfn_down(last), limit_pfn)
    return lines


def gap(entries, max_pfn):
    MG = 4 * 1024 ** 3
    gs, gsize, found = 0, 4 * 1024 * 1024, False
    prev = 0
    for a, s, t in entries:
        rs = a
        if rs > prev and prev < MG:
            sz = min(rs, MG) - prev
            if sz >= gsize:
                gs, gsize, found = prev, sz, True
        prev = a + s
    la, ls, _ = entries[-1]
    if la + ls < MG and MG - (la + ls) >= gsize:
        gs, gsize = la + ls, MG - (la + ls)
    if not found:
        gs = (max_pfn << 12) + 0x100000
    return "[gap %s-%s] available for PCI devices" % (fmt(gs), fmt(gs + gsize - 1))


def main():
    allok = True
    for g in ["m256", "m512", "defconfig", "m4096"]:
        path = f"tests/golden/reference-{g}-boot.log"
        tt = trim(entries_of(path))
        ramend = max(a + s for a, s, t in tt if t == 1)
        max_pfn = ramend >> 12
        got = nosave(tt, max_pfn) + [gap(tt, max_pfn)]
        want = [
            re.sub(r"^\[[ 0-9.]*\] ", "", l)
            for l in open(path, "rb").read().decode("latin1").splitlines()
            if "Registered nosave" in l or "available for PCI" in l
        ]
        ok = got == want
        allok &= ok
        print(g, "max_pfn=%#x" % max_pfn, "MATCH" if ok else "MISMATCH")
        if not ok:
            for x in got:
                print("  G|", x)
            for x in want:
                print("  W|", x)
    print("ALL", "MATCH" if allok else "MISMATCH")


if __name__ == "__main__":
    main()
