#!/usr/bin/env python3
"""Independent host model of topology_init_possible_cpus (F.16d-3).

Models, from the pinned upstream semantics (docs/design/f16d3-cpu-topo.md
citations): fake_topology preset + topology_set_dom propagation over the
SEVEN domains, topo_apicid masking, topo_register_apic (boot-first then
ACPI walk) domain/present maps, and the exact print block of
topology.c:491-527. CPUID input is parameterized (either 0x80000008 ECX
leg: explicit apicid_coreid_len, or the cpu_nthreads fallback); the
golden values must emerge from BOTH legs. Pure arithmetic — no payload
code consulted. Cross-checks the golden 9 lines BYTE-EXACT.
"""
import re
import sys

SMT, CORE, MODULE, TILE, DIE, DIEGRP, PKG = range(7)
MAXD = 7
MAX_LOCAL_APIC = 256  # bits modeled


def get_count_order(x):
    # C get_count_order: order(x), with order(0)=0, exact powers -> exact
    if x <= 1:
        return 0
    return (x - 1).bit_length()


DIV_ROUND_UP = lambda a, b: (a + b - 1) // b


def topology_set_dom(shifts, ncpus, dom, shift, n):
    shifts[dom] = shift
    ncpus[dom] = n
    for d in range(dom + 1, MAXD):  # propagate to upper levels
        shifts[d] = shifts[d - 1]
        ncpus[d] = ncpus[d - 1]


def parse_8000_0008(ecx):
    shifts = [0] * MAXD
    ncpus = [0] * MAXD
    # fake_topology preset
    topology_set_dom(shifts, ncpus, SMT, 0, 1)
    topology_set_dom(shifts, ncpus, CORE, 0, 1)
    if shifts:  # cpuid_level >= 1 assumed (gated separately)
        pass
    sft = (ecx >> 12) & 0xF
    if not sft:
        sft = get_count_order((ecx & 0xFF) + 1)
    # topology_update_dom(SMT, 0, 1) — update, no propagate
    shifts[SMT] = 0
    ncpus[SMT] = 1
    topology_set_dom(shifts, ncpus, CORE, sft, (ecx & 0xFF) + 1)
    return shifts


def topo_apicid(apic, dom, shifts):
    if dom == SMT:
        return apic
    return apic & (0xFFFFFFFF << shifts[dom - 1])


class Topo:
    def __init__(self, shifts):
        self.shifts = shifts
        self.maps = [set() for _ in range(MAXD)]
        self.present = set()
        # C topology.c:50 cpuid_to_apicid[] all BAD_APICID; :60-69
        # topo_info.nr_assigned_cpus INITIALIZED to 1 ("CPU #0 is
        # reserved for the boot CPU" — hence the boot branch in
        # topo_register_apic consumes slot 0 WITHOUT incrementing).
        self.cpuid_to_apicid = {}
        self.boot_cpu_apic_id = 0xFFFFFFFF  # BAD_APICID
        self.nr_assigned = 1
        self.nr_disabled = 0

    def topo_register_apic(self, apic, present):
        if present:
            self.present.add(apic)
            if apic == self.boot_cpu_apic_id:
                cpu = 0
            else:
                cpu = -1
                for i in range(self.nr_assigned):
                    if self.cpuid_to_apicid.get(i) == apic:
                        cpu = i
                        break
                if cpu < 0:
                    cpu = self.nr_assigned
                    self.nr_assigned += 1
            self.cpuid_to_apicid[cpu] = apic
        else:
            self.nr_disabled += 1
        for dom in range(MAXD):
            self.maps[dom].add(topo_apicid(apic, dom, self.shifts))

    def register_boot_apic(self, apic):
        self.boot_cpu_apic_id = apic
        self.topo_register_apic(apic, True)


def topology_unit_count(maps, shifts, apic, which, upto):
    lvlid = topo_apicid(apic, upto, shifts)
    if lvlid not in maps[upto]:
        return 0
    if which > upto:
        return 0
    if which == upto:
        return 1
    end = lvlid + (1 << shifts[upto])
    return sum(1 for b in maps[which] if lvlid <= b < end)


def model(ecx_8000_0008, lapic_ids, nr_cpu_ids=64):
    shifts = parse_8000_0008(ecx_8000_0008)
    t = Topo(shifts)
    t.register_boot_apic(0)  # apic_read_boot_cpu_id, MMIO id 0 (BSP)
    for apic in lapic_ids:  # acpi_parse_lapic walk
        t.topo_register_apic(apic, True)
    assigned = t.nr_assigned
    disabled = t.nr_disabled
    total = assigned + disabled
    allowed = min(total, nr_cpu_ids)
    assigned = min(allowed, assigned)
    disabled = allowed - assigned
    cnta = len(t.maps[PKG])
    cntb = 1  # num_phys_nodes(): fixture single node
    npkg = DIV_ROUND_UP(cntb, cnta)
    dies = len(t.maps[DIE])
    maxdie = 1 << (get_count_order(dies) - get_count_order(cnta))
    corew = len(t.maps[CORE])
    smtw = len(t.maps[SMT])
    thr_core = DIV_ROUND_UP(smtw, corew)
    firstid = min(t.maps[SMT])
    cores_pkg = topology_unit_count(t.maps, shifts, firstid, CORE, PKG)
    thr_pkg = topology_unit_count(t.maps, shifts, firstid, SMT, PKG)
    return [
        f"CPU topo: Max. logical packages: {cnta:3}",
        f"CPU topo: Max. logical nodes:    {cntb:3}",
        f"CPU topo: Num. nodes per package:{npkg:3}",
        f"CPU topo: Max. logical dies:     {dies:3}",
        f"CPU topo: Max. dies per package: {maxdie:3}",
        f"CPU topo: Max. threads per core: {thr_core:3}",
        f"CPU topo: Num. cores per package:   {cores_pkg:3}",
        f"CPU topo: Num. threads per package: {thr_pkg:3}",
        f"CPU topo: Allowing {assigned} present CPUs plus {disabled} hotplug CPUs",
    ]


def golden_window(path):
    out = []
    for l in open(path, "rb").read().decode("latin1").splitlines():
        m = re.sub(r"^\[[ 0-9.]*\] ", "", l)
        if m.startswith("CPU topo: "):
            out.append(m)
    return out


ok = True
for leg, ecx in (
    ("apicid_coreid_len=2 (qemu64-style)", (2 << 12) | 3),
    ("fallback cpu_nthreads=3 (sft=order(4)=2)", 3),
):
    got = model(ecx, lapic_ids=[0, 1, 2, 3])
    for gpath in (
        "/home/jeremy/ferrinux/tests/golden/reference-m4096-boot.log",
        "/home/jeremy/ferrinux/tests/golden/reference-defconfig-boot.log",
    ):
        want = golden_window(gpath)
        match = got == want
        ok &= match
        print(f"{gpath.rsplit('/',1)[-1]:38s} [{leg}] {'ALL MATCH' if match else 'MISMATCH'} ({len(want)} lines)")
        if not match:
            for a, b in zip(want, got):
                if a != b:
                    print(f"  G|{a!r}\n  O|{b!r}")
print("MODEL:", "ALL MATCH" if ok else "FAIL")
sys.exit(0 if ok else 1)
