#!/usr/bin/env python3
# Independent decoder for the pinned acpi_dev_resources rules (drivers/acpi/resource.c).
import struct, sys

FIX = "/home/jeremy/ferrinux/tests/fixtures/acpi"
import subprocess

def crs_bytes(mib, want):
    # reuse the probe test output
    return None

# Instead: read the DSDT fixture and locate _CRS buffers via the same
# static parse would be heavy; simpler: grab the probe prints.
import re, os
out = subprocess.run(["bash","-lc",
  "cd /home/jeremy/ferrinux/rust && cargo test -q -p acpi-parse --test devices_scan probe_fixture_crs_bytes -- --nocapture 2>/dev/null"],
  capture_output=True, text=True).stdout

IO, MEM, BUS = 0x0100, 0x0200, 0x1000
PREF, WRIT = 0x2000, 0x1
WINDOW, IRQ = 0x100000, 0x0400
IO16, SPARSE = 0x1, 0x4
HIGHEDGE, SHARE, WAKE = 0x1, 0x10, 0x40

def res_len_valid(start,end,length):
    return length != 0 and (end-start+1) & 0xffffffffffffffff != 0 and start <= end

def io_flags(start,end,length,iodec,sparse):
    f = IO
    if not res_len_valid(start,end,length) or end >= 0x10003:
        f |= 0x10000000|0x20000000
    if iodec == 1: f |= IO16
    if sparse: f |= SPARSE
    return f

def mem_flags(start,end,length,wp):
    f = MEM
    if not res_len_valid(start,end,length):
        f |= 0x10000000|0x20000000
    if wp == 1: f |= WRIT
    return f

def decode(data):
    i, res = 0, []
    while True:
        b0 = data[i]
        if b0 & 0x80 == 0:
            t = b0 >> 3; dl = b0 & 7
            if t == 0x0F:
                return res
            if t in (4,5):
                mask = struct.unpack_from("<H", data, i+1)[0]
                fl = data[i+3] if dl >= 3 else None
                trig, pol, sh, wake = (fl & 1, (fl>>3)&1, (fl>>4)&1, (fl>>5)&1) if dl>=3 else (1,0,0,0)
                for bit in range(16):
                    if mask & (1<<bit):
                        f = (LOWLEVEL if (trig==0 and pol==1) else HIGHLEVEL if trig==0 else LOWEDGE if pol else HIGHEDGE)
                        fg = IRQ | f
                        if sh: fg |= SHARE
                        if wake: fg |= WAKE
                        res.append((bit, bit, "IRQ", fg, 0))
            elif t == 8:
                dec = data[i+1]&1; mn = struct.unpack_from("<H",data,i+2)[0]; ln = data[i+7]
                end = mn+ln-1
                res.append((mn,end,"IO",io_flags(mn,end,ln,dec,0),0))
            elif t == 0xA:
                ad = struct.unpack_from("<H",data,i+1)[0]; ln = data[i+3]; end = ad+ln-1
                res.append((ad,end,"IO",io_flags(ad,end,ln,0,0),0))
            i += 1 + dl
        else:
            dl = struct.unpack_from("<H",data,i+1)[0]
            if b0 == 0x86:
                wp = data[i+3]&1; base = struct.unpack_from("<I",data,i+4)[0]; ln = struct.unpack_from("<I",data,i+8)[0]
                end = base+ln-1
                f = mem_flags(base,end,ln,wp)
                if not f & 0x10000000: res.append((base,end,"MEM",f,0))
            elif b0 in (0x87,0x88,0x8A):
                w = {0x88:2,0x87:4,0x8A:8}[b0]
                rd = lambda off: struct.unpack_from({2:"<H",4:"<I",8:"<Q"}[w], data, off)[0]
                rt, flags, spec = data[i+3], data[i+4], data[i+5]
                gran = rd(i+6); mn0 = rd(i+6+w); mx0 = rd(i+6+2*w); tr = rd(i+6+3*w); ln = rd(i+6+4*w)
                prod = (flags & 1) == 0
                off = tr if prod else 0
                st, en = mn0+off, mx0+off
                if rt == 0:
                    f = mem_flags(st,en,ln,spec&1)
                    if (spec>>1)&3 == 3: f |= PREF
                    kind="MEM"
                elif rt == 1:
                    iodec = 0 if gran == 0xfff else 1
                    f = io_flags(st,en,ln,iodec,(spec>>5)&1); kind="IO"
                elif rt == 2:
                    f, kind = BUS, "BUS"
                else:
                    f, kind = None, "?"
                if f is not None:
                    if prod: f |= WINDOW
                    if not f & 0x10000000: res.append((st,en,kind,f,0))
            elif b0 == 0x82 and dl == 0:
                return res
            else:
                raise SystemExit(f"unhandled 0x{b0:02x}")
            i += 3 + dl

LOWLEVEL, HIGHLEVEL, LOWEDGE, HIGHEDGE = 8, 4, 2, 1

rows = {}
for line in out.splitlines():
    m = re.match(r"mib=(\d+) (\S+) CRS len=(\d+) bytes=(.*)", line)
    if m:
        mib, dev, ln, bs = int(m.group(1)), m.group(2), int(m.group(3)), bytes(int(x,16) for x in m.group(4).split())
        assert len(bs) == ln
        rows[(mib,dev)] = decode(bs)

for (mib,dev),res in sorted(rows.items()):
    print(f"--- mib={mib} {dev} nres={len(res)}")
    for (s,e,k,f,_) in res:
        print(f"    [{s:#x}-{e:#x}] {k} flags={f:#x}")
