#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.22e corpus: the hand scenarios + the seeded fuzz driving the
va-alloc differential (shared op language with oracle_main.c and
rust/mm/vmalloc/tests/va_alloc_oracle.rs).

Op language (tokens decimal/hex; LAST = 1048575, CLEAR = 1048574):
  I <init>            vmap_initialized
  L <nr> <zone>       node layer (nr <= 4)
  O <mask>            cpu_online_mask
  S <start> <end>     seed_free_area (zalloc shape; -> id, LAST)
  A <cpu> <size> <align> <vstart> <vend> <gfp> <va_flags>   alloc_vmap_area (ok: LAST)
  W <id> / w          free_vmap_area (explicit/LAST)      [guard: BUSY]
  Z <id> / z          free_vmap_area_noflush (explicit/LAST) [guard: dangling+empty list]
  u                   find_unlink_vmap_area(LAST's va_start) [guard: BUSY; hit: LAST]
  C                   fresh cache object, dangling (-> LAST)
  U <addr>            find_unlink_vmap_area (free-form)
  F <addr>            find_vmap_area
  T <cpu> <size> <align> <vs> <ve>   __alloc_vmap_area (global heap)
  E <full>            __purge_vmap_area_lazy(ULONG_MAX, 0, full)
  D                   the scripted drain_vmap_work step (partial)
  M <n> <full>        decay_va_pool_node
  X <n>               purge_vmap_node (direct)
  Y <cpu>             preload_this_cpu_lock
  B <n> <id|LAST>     node_pool_add_va         [guard: dangling]
  H <n> <size> <align> <vs> <ve>     node_pool_del_va (hit: LAST)
  K <n>               cache fail knob
  J <cpu> <id|LAST|CLEAR>            script ne_fit_preload [guard: dangling]
  P <freed>           script the notifier `freed`
  G <node_id>         encode_vn_id
  N <val>             decode_vn_id
  R                   full state reset

The lifecycle: BUSY --W--> FREE; BUSY --u--> dangling --z--> LAZY --
purge--> pool|FREE; dangling --B/J/C-->. The container guards make a
mis-ordered op a visible two-sided `= skip` (never a corrupt state).

Shared constants (run.sh / oracle_main.c / the Rust test): VMALLOC
0x10000000..0x20000000, PAGE 0x1000, CAP 64, NN 4, NC 4.
"""

import argparse
import random

START = 0x10000000
END = 0x20000000
P = 0x1000
LAST = 1048575
CLEAR = 1048574
ZONE = (END - START) // 4  # 0x4000000 (4-node layer)
GFP_KERNEL = 0xCC0
GFP_NOWAIT = 0x2800

L = []


def emit(*toks):
    L.append(" ".join(str(t) for t in toks))


def scen_base(nr=4, zone=ZONE, online=0xff):
    emit("R")
    emit("I", 1)
    emit("L", nr, zone)
    emit("O", online)


def s1_validation():
    emit("# S1: validation + init gate + empty-heap overflow")
    emit("R")
    emit("I", 0)
    emit("A", 0, P, P, START, END, GFP_KERNEL, 0)             # EBUSY
    emit("I", 1)
    emit("A", 0, 0, P, START, END, GFP_KERNEL, 0)             # EINVAL
    emit("A", 0, P, 0, START, END, GFP_KERNEL, 0)             # EINVAL
    emit("A", 0, 0x1001, P, START, END, GFP_KERNEL, 0)        # EINVAL
    emit("A", 0, 0x3000, 0x3000, START, END, GFP_KERNEL, 0)   # EINVAL (align)
    emit("A", 0, P, P, START, END, GFP_KERNEL, 0)   # overflow: empty reclaim + notifier 0 -> pr_warn EBUSY
    emit("S", START, START + 0x2000)
    emit("A", 0, P, P, START, END, GFP_KERNEL, 0)   # full fit: the FREE object freed to cache; a fresh object goes busy
    emit("A", 0, 0x10000, P, START, END, GFP_KERNEL, 0)  # empty -> EBUSY


def s2_fits():
    emit("# S2: the fit matrix + search geometry (T) + rollback")
    scen_base()
    emit("S", START + 0x100000, START + 0x120000)
    emit("A", 0, 0x20000, P, START, END, GFP_KERNEL, 0)     # FL_FIT
    emit("S", START + 0x200000, START + 0x210000)
    emit("A", 0, 0x4000, P, START, END, GFP_KERNEL, 0)      # LE (nva == start, size < end-start)
    emit("S", START + 0x300000, START + 0x304000)
    emit("A", 0, 0x4000, P, START + 0x300000, END, GFP_KERNEL, 0)  # RE (search picks the 0x4000 gap exactly: nva=start nva+size=end)
    emit("S", START + 0x301000, START + 0x305000)           # overlapping-ish gap (exercises merge on the next free)
    emit("Y", 0)
    emit("A", 0, 0x2000, 0x2000, START, END, GFP_KERNEL, 0)  # NE split (preload consumed)
    emit("A", 0, 0x1000, 0x2000, START, END, GFP_KERNEL, 0)  # NE split (GFP_NOWAIT fallback)
    emit("T", 0, P, P, START + 0x500000, START + 0x501000)   # empty miss ENOENT
    emit("S", START + 0x500000, START + 0x501000)
    emit("T", 0, P, 0x2000, START + 0x500000, START + 0x501000)  # adjust-off (vend-vstart==size) exact hit
    emit("T", 0, P, 0x4000, START + 0x500000, START + 0x501000)  # align miss ENOENT
    emit("S", START + 0x600000, START + 0x600800)
    emit("T", 0, P, P, START + 0x600000, START + 0x600400)   # ERANGE
    emit("T", 0, P, P, START + 0x700000, START + 0x702000)   # descent right (no such area) ENOENT
    emit("u")                                               # (guard: LAST is a seeded FREE area) skip
    emit("A", 0, 0x2000, P, START, END, GFP_KERNEL, 0x500)   # flags garbage high bits pass-through


def s3_pools():
    emit("# S3: pool populate (purge recycle), del legs, rotation, sanity WARN")
    scen_base()
    for cpu in (0, 1):
        emit("A", cpu, P, P, START + cpu * ZONE, END, GFP_KERNEL, 0)
        emit("u")
        emit("z")                                  # lazy node cpu (flags-encoded)
    emit("E", 0)                                   # inline purges: recycle pools
    emit("H", 0, P, P, START, END)                 # node0 pool idx0 hit -> LAST
    emit("B", 1, LAST)                             # park in node1 pool idx0
    emit("H", 1, 0x2000, P, START, END)            # wrong-idx empty miss
    emit("H", 1, P, 0x20000000, START, END)        # alignment-miss ROTATION
    emit("H", 1, P, P, START + 0x70000000, END)    # absurd vstart -> empty pool1 miss? (pool1 HAS the entry) -> err WARN leg
    emit("H", 1, P, P, START, END)                 # sane -> hit (entry STAYED)
    emit("B", 1, LAST)
    emit("H", 1, P, P, START + 0x4001000, END)     # va_start < vstart -> err WARN(1987) once, entry STAYS
    emit("H", 1, P, P, START, END)                 # hit again
    emit("B", 2, LAST)
    emit("H", 2, P, P, START, END)                 # pop
    emit("B", 2, LAST)
    emit("M", 2, 1)                                # full decay of pool2 -> global
    emit("M", 2, 0)                                # empty pool


def s4_decay():
    emit("# S4: pool decay partial/full + global reclaim merge")
    scen_base()
    for cpu in (2, 3, 2, 3, 2, 3):
        emit("A", cpu, 0x2000, P, START + cpu * ZONE, END, GFP_KERNEL, 0)
        emit("u")
        emit("z")
    emit("E", 0)                                   # recycle: pool2/3 len 3
    emit("M", 2, 0)                                # partial: 3>>2 == 0 decayed (len stays)
    emit("M", 2, 1)                                # full: whole pool -> global (merges)
    emit("M", 3, 0)
    emit("E", 1)                                   # full purge: skip_populate + full decay
    emit("X", 0)                                   # direct purge (empty lists)
    emit("D")


def s5_overflow():
    emit("# S5: overflow -> reclaim(purge lazy) -> retry; notifier legs; knobs")
    scen_base(nr=1, zone=END - START)
    emit("S", START, START + 0x1000000)            # 16MB block
    emit("A", 0, 0x800000, P, START, END, GFP_KERNEL, 0)
    emit("u")
    emit("z")                                      # lazy 8MB (nr_vmap_nodes 1: addr routing)
    emit("A", 0, 0x800000, P, START, END, GFP_KERNEL, 0)  # exhausted -> overflow reclaim purges+merges -> retry OK
    emit("A", 0, 0x2000000, P, START, END, GFP_KERNEL, 0)  # impossible -> EBUSY (pr_warn)
    emit("P", 1)
    emit("A", 0, 0x2000000, P, START, END, GFP_KERNEL, 0)  # notifier 1 -> second reclaim -> notifier(0) -> EBUSY
    emit("K", 1)
    emit("A", 0, P, P, START, END, GFP_KERNEL, 0)  # cache fail -> ENOMEM
    emit("K", 0)
    emit("A", 0, P, P, START, END, GFP_NOWAIT, 0)  # non-blocking overflow -> out_free_va EBUSY (no reclaim, no notifier)
    emit("A", 0, 0x400000, P, START, END, GFP_NOWAIT, 0)   # NOWAIT success (fits the remainder)


def s6_preload():
    emit("# S6: preload + the GFP_NOWAIT clip fallback + knob inside NE")
    scen_base(nr=1, zone=END - START)
    emit("Y", 0)                                   # preload obj (bump)
    emit("Y", 0)                                   # slot filled: no alloc
    emit("S", START + 0x1000, START + 0x5000)      # not 2P-aligned start
    emit("A", 0, 0x2000, 0x2000, START, END, GFP_KERNEL, 0)  # NE via preload
    emit("A", 0, 0x1000, 0x2000, START, END, GFP_KERNEL, 0)  # NE via fresh cache obj
    emit("K", 1)
    emit("S", START + 0x10000, START + 0x15000)
    emit("A", 0, 0x1000, 0x2000, START, END, GFP_KERNEL, 0)  # NE clip ENOMEM -> overflow -> retry: knob consumed by the failed clip attempt; the retry's fallback alloc succeeds
    emit("K", 0)


def s7_purge_helpers():
    emit("# S7: the helper budget (deferred flush vs inline) + narrow online")
    scen_base(online=0x1)                          # lmp = fls(1)*8192 = 8192
    for cpu in (0, 1, 2, 3):
        emit("A", cpu, 0x1000000, P, START + cpu * ZONE, END, GFP_KERNEL, 0)  # 16MB in zone cpu
        emit("u")
        emit("z")                                  # lazy_nr = 16384 -> helpers = clamp(2,1,4)-1 = 1
    emit("O", 0x3)                                 # cpus 2/3 offline: schedule_work vs _on
    emit("E", 0)                                   # node0 DEFERRED (pass-2 flush); 1..3 inline; pools recycled (partial)
    emit("E", 1)                                   # full decay of the pools back to global
    scen_base(online=0x0f)                         # lmp = fls(4)*8192 = 32768
    for cpu in (0, 1, 2, 3):
        emit("A", cpu, 0x1000000, P, START + cpu * ZONE, END, GFP_KERNEL, 0)
        emit("u")
        emit("z")                                  # lazy_nr 16384 -> helpers = clamp(0,1,4)-1 = 0
    emit("E", 0)                                   # ALL inline


def s8_noflush():
    emit("# S8: noflush routing (encoded vn vs addr) + codec ops")
    scen_base()
    emit("A", 1, P, P, START, END, GFP_KERNEL, 0)  # node path: cpu1%4 -> flags 0x200
    emit("u")                                      # unlink from addr's node (node0!)
    emit("z")                                      # noflush routes by FLAGS -> LAZY1
    emit("Z", LAST)                                # already LAZY -> guard skip
    emit("G", 3)                                   # encode valid
    emit("G", 4)                                   # encode bad -> WARN 1037 once, 0
    emit("N", 0x400)                               # decode 3
    emit("N", 0x500)                               # decode >= nn -> WARN 1056 once, nn
    emit("N", 0)                                   # the UINT_MAX leg -> no warn, nn
    emit("N", 0x1234)                              # 17 >= nn -> slot3 once-consumed -> nn
    emit("D")                                      # drain: lazy1 -> POOL1 (valid vn, partial)
    emit("A", 1, P, P, START, END, GFP_KERNEL, 0)  # node path POOL1 HIT (the recycled object!)
    emit("u")
    emit("z")                                      # back to LAZY1
    emit("E", 1)                                   # full: skip_populate -> NO recycle -> global


def s9_find():
    emit("# S9: find_vmap_area/find_unlink_vmap_area + the node cycles")
    scen_base()
    addrs = []
    for cpu in (0, 1, 2, 3):
        emit("A", cpu, 0x10000, P, START + cpu * ZONE, END, GFP_KERNEL, 0)
        addrs.append(START + cpu * ZONE)
    for a in addrs:
        emit("F", a)
    emit("F", START + 0x123400)
    for a in addrs[:2]:
        emit("U", a)                               # cycle finds home node j = addr's node first
    emit("F", addrs[0])                            # gone (cycle -> miss)
    emit("U", addrs[0])                            # double-unlink miss
    emit("F", END - P)
    scen_base(nr=1, zone=END - START)
    emit("S", START, START + P)
    emit("F", START)                               # free-area: find is busy-only -> miss
    emit("U", START)                               # unlink miss


def s10_drain():
    emit("# S10: the lazy threshold + the coalescing drain schedule + pool hit from drain")
    scen_base(online=0x1)                          # lmp 8192
    emit("S", START, END)                          # seed the whole window
    for _ in range(33):
        emit("A", 0, 0x100000, P, START, END, GFP_KERNEL, 0)  # 1MB = 256 pages
        emit("u")
        emit("z")                                  # crosses 8192 on the 33rd -> schedule once
    emit("z")                                      # LAST already LAZY -> skip
    emit("D")                                      # the scripted step (partial pools: recycle)
    emit("A", 0, 0x100000, P, START, END, GFP_KERNEL, 0)      # node pool hit (the recycled object)
    emit("u")
    emit("z")                                      # lazy still > 8192 -> re-schedule (pending cleared)
    emit("D")
    emit("K", 1)
    emit("Y", 0)                                   # preload best-effort fail (knob consumed, slot stays)
    emit("K", 0)


def s11_clip_knobs():
    emit("# S11: dangling objects via C/u; the preload slot + pool park/pop")
    scen_base(nr=1, zone=END - START)
    emit("J", 2, CLEAR)
    emit("C")                                      # dangling object -> LAST
    emit("J", 2, LAST)                             # slot2 = the dangling object
    emit("S", START + 0x1000, START + 0x5000)
    emit("A", 2, 0x2000, 0x2000, START, END, GFP_KERNEL, 0)  # NE consumes slot2 (no cache bump)
    emit("J", 3, LAST)                             # (LAST is now the A object: BUSY) skip
    emit("C")
    emit("B", 0, LAST)                             # park dangling in pool0
    emit("H", 0, P, P, START, END)                 # pop (LAST)
    emit("B", 0, LAST)
    emit("J", 1, LAST)                             # slot1 = the (parked) object? obj_state = POOL -> skip
    emit("H", 0, P, 0x1000, START, END)            # pop again
    emit("J", 1, LAST)                             # now dangling -> slot1 set
    emit("A", 1, 0x1000, 0x2000, START, END, GFP_KERNEL, 0)  # NE (2P) via slot1
    emit("u")                                      # LAST busy -> dangling
    emit("w")                                      # dangling -> W guard skip
    emit("z")                                      # -> LAZY0
    emit("D")


def fuzz(nseeds=60, ops_per=30, seed0=1970):
    rng = random.Random(seed0)
    for s in range(nseeds):
        emit(f"# FUZZ seed {s}")
        nr = rng.choice([1, 2, 4, 4])
        zone = (END - START) // nr
        scen_base(nr=nr, zone=zone,
                  online=rng.choice([0x1, 0x3, 0x0f, 0xff]))
        rng2 = random.Random(seed0 + s)
        n_s = n_a = n_c = n_y = 0
        for _ in range(ops_per):
            r = rng2.random()
            if r < 0.16 and n_s < 10:
                nblk = rng2.randint(1, 32)
                base = START + rng2.randrange(0, (END - START) // P - 33) * P
                emit("S", base, base + nblk * P)
                n_s += 1
            elif r < 0.44 and n_a < 14:
                cpu = rng2.randrange(4)
                size = rng2.choice([1, 1, 1, 2, 3, 4, 8]) * P
                align = rng2.choice([P, P, P, 2 * P, 4 * P])
                gfp = GFP_KERNEL if rng2.random() < 0.8 else GFP_NOWAIT
                flags = rng2.choice([0, 0, 0, 0x100, 0x200, 0x500])
                if rng2.random() < 0.85:
                    vs, ve = START, END
                else:
                    vs = START + rng2.randrange(0, (END - START) // P - 40) * P
                    ve = min(END, vs + size + rng2.randint(1, 40) * P + align)
                emit("A", cpu, size, align, vs, ve, gfp, flags)
                if rng2.random() < 0.6:
                    emit("u")
                    emit("z")
                n_a += 1
            elif r < 0.47:
                emit("w")
            elif r < 0.485:
                emit("W", rng2.randrange(12))
            elif r < 0.50:
                emit("z")
            elif r < 0.515:
                emit("Z", rng2.randrange(12))
            elif r < 0.52:
                emit("u")
            elif r < 0.56:
                emit("U", START + rng2.randrange(0, (END - START) // P) * P)
            elif r < 0.60:
                emit("F", START + rng2.randrange(0, (END - START) // P) * P)
            elif r < 0.64:
                cpu = rng2.randrange(4)
                size = rng2.choice([1, 2, 4]) * P
                align = rng2.choice([P, 2 * P])
                vs = START + rng2.randrange(0, (END - START) // P - 40) * P
                ve = min(END, vs + rng2.randint(1, 40) * P)
                emit("T", cpu, size, align, vs, ve)
            elif r < 0.70:
                emit("E", rng2.choice([0, 0, 1]))
            elif r < 0.73:
                emit("D")
            elif r < 0.76:
                emit("M", rng2.randrange(nr), rng2.choice([0, 1]))
            elif r < 0.78:
                emit("X", rng2.randrange(nr))
            elif r < 0.80 and n_y < 4:
                emit("Y", rng2.randrange(4))
                n_y += 1
            elif r < 0.83 and n_c < 6:
                emit("C")
                n_c += 1
                if rng2.random() < 0.5:
                    emit("B", rng2.randrange(nr),
                         rng2.choice([LAST, rng2.randrange(10)]))
                else:
                    emit("J", rng2.randrange(4),
                         rng2.choice([LAST, rng2.randrange(10)]))
            elif r < 0.87:
                emit("H", rng2.randrange(nr), rng2.choice([1, 1, 2, 4]) * P,
                     rng2.choice([P, P, 2 * P]), START, END)
            elif r < 0.89:
                emit("K", rng2.choice([1, 1, 2]))
            elif r < 0.90:
                emit("J", rng2.randrange(4), CLEAR)
            elif r < 0.92:
                emit("P", rng2.choice([0, 0, 1, 2]))
            elif r < 0.94:
                emit("G", rng2.choice([0, 1, 3, 4, 9, 256]))
            elif r < 0.96:
                emit("N", rng2.choice([0, 0x100, 0x400, 0x500, 0x1234,
                                       0xFFFFFFFF]))
            elif r < 0.97:
                emit("O", rng2.choice([0x1, 0x3, 0xff]))
            else:
                emit("w")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    s1_validation()
    s2_fits()
    s3_pools()
    s4_decay()
    s5_overflow()
    s6_preload()
    s7_purge_helpers()
    s8_noflush()
    s9_find()
    s10_drain()
    s11_clip_knobs()
    fuzz()
    with open(args.out, "w") as f:
        f.write("\n".join(L) + "\n")
    print(f"corpus: {sum(1 for x in L if not x.startswith('#'))} ops, {len(L)} lines")


if __name__ == "__main__":
    main()
