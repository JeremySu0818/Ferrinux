#!/usr/bin/env python3
"""F.7b-live-2 era-2 experiment: instrument the reference tree COPY
(/tmp/opencode/fexpr-linux) with FEXPR prints around the setup_IO_APIC
vector-matrix chain. The pinned tree at /home/jeremy/ferrinux-ref/linux
is NEVER touched."""
import re, sys

TREE = "/tmp/opencode/fexpr-linux"

def load(p):
    return open(TREE + p).read()
def save(p, s):
    open(TREE + p, "w").write(s)

def insert_after_func_open(text, fname, code, path):
    """Insert `code` right after the opening brace of the function
    definition named fname (unique match asserted)."""
    pat = re.compile(r'(?m)^[A-Za-z_][^\n;]*\b' + fname +
                     r'\([^;{]*\)[^;{]*\n\{')
    ms = list(pat.finditer(text))
    assert len(ms) == 1, f"{path}:{fname}: {len(ms)} matches"
    e = ms[0].end()
    return text[:e] + "\n" + code + text[e:]

def rep(text, old, new, path, n=1):
    c = text.count(old)
    assert c == n, f"{path}: {c} != {n} for {old[:60]!r}"
    return text.replace(old, new)

# ---------------- kernel/irq/matrix.c ----------------
p = "/kernel/irq/matrix.c"
s = load(p)
s = insert_after_func_open(s, "irq_matrix_assign_system",
    '\tprintk(KERN_ERR "FEXPR mass bit=%x repl=%d\\n", bit, replace);', p)
s = insert_after_func_open(s, "irq_matrix_assign",
    '\tprintk(KERN_ERR "FEXPR masg bit=%x\\n", bit);', p)
s = insert_after_func_open(s, "irq_matrix_reserve",
    '\tprintk(KERN_ERR "FEXPR mresv\\n");', p)
s = insert_after_func_open(s, "irq_matrix_remove_reserved",
    '\tprintk(KERN_ERR "FEXPR mrmresv\\n");', p)
s = insert_after_func_open(s, "irq_matrix_online",
    '\tprintk(KERN_ERR "FEXPR mon cpu=%d\\n", raw_smp_processor_id());', p)
s = insert_after_func_open(s, "irq_matrix_offline",
    '\tprintk(KERN_ERR "FEXPR moff cpu=%d\\n", raw_smp_processor_id());', p)
s = insert_after_func_open(s, "irq_matrix_free",
    '\tprintk(KERN_ERR "FEXPR mfree bit=%x cpu=%u\\n", bit, cpu);', p)
s = insert_after_func_open(s, "irq_matrix_alloc",
    '\tprintk(KERN_ERR "FEXPR malloc resv=%d\\n", (int)reserved);', p)
s = insert_after_func_open(s, "irq_matrix_alloc_managed",
    '\tprintk(KERN_ERR "FEXPR mallocm\\n");', p)
s = insert_after_func_open(s, "irq_matrix_reserve_managed",
    '\tprintk(KERN_ERR "FEXPR mresvm\\n");', p)
s = insert_after_func_open(s, "irq_matrix_remove_managed",
    '\tprintk(KERN_ERR "FEXPR mrmgm\\n");', p)
s += """
extern void fexpr_dump_matrix(const char *tag, struct irq_matrix *m);
void __ref fexpr_dump_matrix(const char *tag, struct irq_matrix *m)
{
\tstruct cpumap *cm = this_cpu_ptr(m->maps);
\tint w, nwords = (m->matrix_bits + 63) / 64;

\tprintk(KERN_ERR "FEXPR M %s bits=%x start=%x end=%x gresv=%u sysbits=%u total=%u onmaps=%u | cpu0 alloc=%u avail=%u online=%d\\n",
\t       tag, m->matrix_bits, m->alloc_start, m->alloc_end,
\t       m->global_reserved, m->systembits_inalloc,
\t       m->total_allocated, m->online_maps,
\t       cm->allocated, cm->available, cm->online);
\tprintk(KERN_ERR "FEXPR M %s amap=", tag);
\tfor (w = nwords - 1; w >= 0; w--)
\t\tprintk_cont("0x%016lx ", cm->alloc_map[w]);
\tprintk_cont("\\n");
\tprintk(KERN_ERR "FEXPR M %s sysmap=", tag);
\tfor (w = nwords - 1; w >= 0; w--)
\t\tprintk_cont("0x%016lx ", m->system_map[w]);
\tprintk_cont("\\n");
}
EXPORT_SYMBOL_GPL(fexpr_dump_matrix);
"""
save(p, s)

# ---------------- arch/x86/kernel/apic/vector.c ----------------
p = "/arch/x86/kernel/apic/vector.c"
s = load(p)
s = insert_after_func_open(s, "lapic_assign_legacy_vector",
    '\tprintk(KERN_ERR "FEXPR lalv irq=%u repl=%d\\n", irq, replace);', p)
s = insert_after_func_open(s, "apic_free_vector",
    '\tprintk(KERN_ERR "FEXPR vfree cpu=%u vec=%x man=%d\\n", cpu, vector, managed);', p)
s = rep(s,
    "\tvector = irq_matrix_alloc(vector_matrix, dest, resvd, &cpu);\n"
    "\ttrace_vector_alloc(irqd->irq, vector, resvd, vector);\n",
    "\tvector = irq_matrix_alloc(vector_matrix, dest, resvd, &cpu);\n"
    "\ttrace_vector_alloc(irqd->irq, vector, resvd, vector);\n"
    "\tprintk(KERN_ERR \"FEXPR vasg irq=%u ret=%d cpu=%d\\n\", irqd->irq,\n"
    "\t       vector, vector >= 0 ? (int)cpu : -1);\n", p)
s = rep(s,
    "static void reserve_irq_vector_locked(struct irq_data *irqd)\n"
    "{\n"
    "\tstruct apic_chip_data *apicd = apic_chip_data(irqd);\n"
    "\n"
    "\tirq_matrix_reserve(vector_matrix);\n"
    "\tapicd->can_reserve = true;\n"
    "\tapicd->has_reserved = true;\n"
    "\tirqd_set_can_reserve(irqd);\n"
    "\ttrace_vector_reserve(irqd->irq, 0);\n"
    "\tvector_assign_managed_shutdown(irqd);\n"
    "}\n",
    "static void reserve_irq_vector_locked(struct irq_data *irqd)\n"
    "{\n"
    "\tstruct apic_chip_data *apicd = apic_chip_data(irqd);\n"
    "\n"
    "\tirq_matrix_reserve(vector_matrix);\n"
    "\tapicd->can_reserve = true;\n"
    "\tapicd->has_reserved = true;\n"
    "\tirqd_set_can_reserve(irqd);\n"
    "\ttrace_vector_reserve(irqd->irq, 0);\n"
    "\tvector_assign_managed_shutdown(irqd);\n"
    "\tprintk(KERN_ERR \"FEXPR vresv irq=%u\\n\", irqd->irq);\n"
    "}\n", p)
s = rep(s,
    "\tapicd->vector = ISA_IRQ_VECTOR(virq);\n"
    "\tapicd->cpu = 0;\n"
    "\n"
    "\traw_spin_lock_irqsave(&vector_lock, flags);\n",
    "\tapicd->vector = ISA_IRQ_VECTOR(virq);\n"
    "\tapicd->cpu = 0;\n"
    "\n"
    "\tprintk(KERN_ERR \"FEXPR vconf virq=%u vec=%x act=%d\\n\", virq,\n"
    "\t       ISA_IRQ_VECTOR(virq), irqd_is_activated(irqd));\n"
    "\n"
    "\traw_spin_lock_irqsave(&vector_lock, flags);\n", p)
s = rep(s,
    "\t\tif (i != PIC_CASCADE_IR)\n"
    "\t\t\tirq_matrix_assign(vector_matrix, ISA_IRQ_VECTOR(i));\n"
    "\t}\n"
    "}\n",
    "\t\tif (i != PIC_CASCADE_IR)\n"
    "\t\t\tirq_matrix_assign(vector_matrix, ISA_IRQ_VECTOR(i));\n"
    "\t}\n"
    "\textern void fexpr_dump_matrix(const char *tag, struct irq_matrix *m);\n"
    "\tfexpr_dump_matrix(\"post_lasv\", vector_matrix);\n"
    "}\n", p)
s += """
extern void fexpr_dump_matrix(const char *tag, struct irq_matrix *m);
void __ref fexpr_vec_dump(const char *tag)
{
\tfexpr_dump_matrix(tag, vector_matrix);
}
EXPORT_SYMBOL_GPL(fexpr_vec_dump);
"""
save(p, s)

# ---------------- arch/x86/kernel/apic/io_apic.c ----------------
p = "/arch/x86/kernel/apic/io_apic.c"
s = load(p)
s = rep(s,
    "\tio_apic_irqs = nr_legacy_irqs() ? ~PIC_IRQS : ~0UL;\n",
    "\tio_apic_irqs = nr_legacy_irqs() ? ~PIC_IRQS : ~0UL;\n"
    "\tprintk(KERN_ERR \"FEXPR setupIOA irqs=0x%lx\\n\", io_apic_irqs);\n", p)
s = rep(s,
    "\tsync_Arb_IDs();\n"
    "\tsetup_IO_APIC_irqs();\n"
    "\tinit_IO_APIC_traps();\n",
    "\textern void fexpr_vec_dump(const char *tag);\n"
    "\tsync_Arb_IDs();\n"
    "\tsetup_IO_APIC_irqs();\n"
    "\tfexpr_vec_dump(\"post_sioai\");\n"
    "\tinit_IO_APIC_traps();\n"
    "\tfexpr_vec_dump(\"post_traps\");\n", p)
s = rep(s,
    "\tfor_each_active_irq(irq) {\n"
    "\t\tcfg = irq_cfg(irq);\n"
    "\t\tif (IO_APIC_IRQ(irq) && cfg && !cfg->vector) {\n",
    "\tfor_each_active_irq(irq) {\n"
    "\t\tstruct irq_data *fid = irq_get_irq_data(irq);\n"
    "\t\tcfg = irq_cfg(irq);\n"
    "\t\tprintk(KERN_ERR \"FEXPR traploop irq=%u ioai=%d cfgvec=%d chip=%s\\n\",\n"
    "\t\t       irq, !!IO_APIC_IRQ(irq), cfg ? (int)cfg->vector : -1,\n"
    "\t\t       (fid && fid->chip) ? fid->chip->name : \"none\");\n"
    "\t\tif (IO_APIC_IRQ(irq) && cfg && !cfg->vector) {\n"
    "\t\t\tprintk(KERN_ERR \"FEXPR TRAPFIRE irq=%u\\n\", irq);\n", p)
s = rep(s,
    "\t\t\telse\n"
    "\t\t\t\tirq_set_chip(irq, &no_irq_chip);\n"
    "\t\t}\n"
    "\t}\n"
    "}\n",
    "\t\t\telse\n"
    "\t\t\t\tirq_set_chip(irq, &no_irq_chip);\n"
    "\t\t}\n"
    "\t}\n"
    "\t{\n"
    "\t\tunsigned int ii;\n"
    "\t\tstruct irq_data *fid;\n"
    "\t\tstruct irq_cfg *cc;\n"
    "\n"
    "\t\tfor (ii = 0; ii < nr_legacy_irqs(); ii++) {\n"
    "\t\t\tfid = irq_get_irq_data(ii);\n"
    "\t\t\tcc = irq_cfg(ii);\n"
    "\t\t\tprintk(KERN_ERR \"FEXPR post irq=%u chip=%s vec=%d\\n\", ii,\n"
    "\t\t\t       (fid && fid->chip) ? fid->chip->name : \"none\",\n"
    "\t\t\t       cc ? (int)cc->vector : -1);\n"
    "\t\t}\n"
    "\t}\n"
    "}\n", p)
s = rep(s,
    "\t\t} else {\n"
    "\t\t\tpin_2_irq(idx, ioapic, pin, ioapic ? 0 : IOAPIC_MAP_ALLOC);\n"
    "\t\t}\n",
    "\t\t} else {\n"
    "\t\t\tprintk(KERN_ERR \"FEXPR sioai ioapic=%u pin=%u idx=%d\\n\",\n"
    "\t\t\t       ioapic, pin, idx);\n"
    "\t\t\tpin_2_irq(idx, ioapic, pin, ioapic ? 0 : IOAPIC_MAP_ALLOC);\n"
    "\t\t}\n", p)
s = rep(s,
    "\t\tif (irq >= 0) {\n"
    "\t\t\tdata = irq_get_chip_data(irq);\n"
    "\t\t\tdata->count++;\n"
    "\t\t}\n"
    "\t}\n"
    "\treturn irq;\n"
    "}\n",
    "\t\tif (irq >= 0) {\n"
    "\t\t\tdata = irq_get_chip_data(irq);\n"
    "\t\t\tdata->count++;\n"
    "\t\t}\n"
    "\t}\n"
    "\tprintk(KERN_ERR \"FEXPR mmpin gsi=%u pin=%d -> irq=%d\\n\", gsi, pin, irq);\n"
    "\treturn irq;\n"
    "}\n", p)
save(p, s)

# ---------------- arch/x86/kernel/i8259.c ----------------
p = "/arch/x86/kernel/i8259.c"
s = load(p)
s = insert_after_func_open(s, "make_8259A_irq",
    '\tprintk(KERN_ERR "FEXPR make8259A irq=%u\\n", irq);', p)
save(p, s)

print("FEXPR instrumentation applied OK")
