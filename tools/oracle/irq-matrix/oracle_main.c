// SPDX-License-Identifier: GPL-2.0-only
/*
 * F.7b irq_matrix oracle harness — compiles the FROZEN
 * kernel/irq/matrix.c (v7.3.9, whole-file via matrix_frozen.c) against
 * a host shim of the small kernel API it uses, and replays a scenario
 * corpus (argv[1]) against it, dumping a canonical state/event trace
 * (argv[2]). The Rust side (rust/kernel/irq/matrix oracle_dump test)
 * implements the SAME corpus language + dump format; byte-identical
 * dumps = DIFF-PASS (the spinlock/buddy oracle contract).
 *
 * Shim model of record (documented deviation surface — everything the
 * shim implements is checked against the FROZEN generic-C kernel
 * counterparts named inline; none of it is kernel POLICY, only the
 * generic bitops/cpumask/percpu machinery the frozen file calls):
 *  - bitmaps: plain-C loops matching lib/bitmap.c semantics
 *    (bitmap_or / bitmap_andnot(dst=src2&~src1) /
 *    bitmap_find_next_zero_area / bitmap_set / find_first_bit /
 *    {set,clear,test,test_and_set,test_and_clear}_bit).
 *  - cpumask: fixed NR_CPUS=8 bitmask; for_each_cpu = ascending scan
 *    (the kernel generic form; x86 compiles the same ascending order
 *    via cpumask_next).
 *  - percpu: __alloc_percpu allocates a NR_CPUS stride array;
 *    per_cpu_ptr/this_cpu_ptr index it (this_cpu == host cpu 0 — all
 *    replay ops run as the boot CPU, which is also the
 *    lapic_assign_system_vectors reality).
 *  - tracepoints: no-ops; BUG_ON: abort; WARN_ON_ONCE: stderr + the
 *    kernel's condition-value semantics; pr_warn: stderr.
 *
 * THIS IS TEST-ONLY TOOLING (AGENTS.md): nothing here enters the
 * kernel build.
 */
#include <limits.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ------------------------------------------------------------------ */
/* NR_CPUS + the cpumask shim                                         */
/* ------------------------------------------------------------------ */
#define NR_CPUS 8
static int shim_nr_cpus = 1; /* scenario `cpus N` sets the possible set */

struct cpumask {
	unsigned long bits[NR_CPUS / 64 + 1];
};

static bool shim_cpu_isset(const struct cpumask *m, int cpu)
{
	return (m->bits[cpu / 64] >> (cpu % 64)) & 1UL;
}

static int shim_cpumask_next(int prev, const struct cpumask *m)
{
	int b;

	for (b = prev + 1; b < shim_nr_cpus; b++)
		if (shim_cpu_isset(m, b))
			return b;
	return shim_nr_cpus; /* >= shim_nr_cpus terminates the loop */
}

/* The kernel form (arch/x86 and asm-generic/cpumask.h): ascending
 * iteration; `continue` in the body behaves (hence a real for-loop).
 * The (int) casts: the frozen file mixes `unsigned int cpu` and
 * `int cpu` loop variables (the kernel's own iterators are type
 * agnostic); values stay in 0..NR_CPUS so the cast is value-preserving. */
#define for_each_cpu(cpu, mask)                                             \
	for ((cpu) = shim_cpumask_next(-1, (mask));                          \
	     (int)(cpu) < shim_nr_cpus;                                     \
	     (cpu) = shim_cpumask_next((int)(cpu), (mask)))

static bool cpumask_empty(const struct cpumask *m)
{
	int c;

	for (c = 0; c < shim_nr_cpus; c++)
		if (shim_cpu_isset(m, c))
			return false;
	return true;
}

static struct cpumask shim_single[NR_CPUS];

static const struct cpumask *cpumask_of(int cpu)
{
	return &shim_single[cpu];
}

#define for_each_possible_cpu(cpu) \
	for ((cpu) = 0; (int)(cpu) < shim_nr_cpus; (cpu)++)

/* ------------------------------------------------------------------ */
/* bitmaps (plain-C; semantics per lib/bitmap.c + asm-generic/bitops) */
/* ------------------------------------------------------------------ */
#define BITS_TO_LONGS(bits) (((bits) + 63) / 64)

static void shim_mkmask(unsigned long *d, unsigned int nbits)
{
	/* unused today; kept for symmetry with the frozen nbits use */
	(void)d;
	(void)nbits;
}

static bool test_bit(unsigned int bit, const unsigned long *addr)
{
	return (addr[bit / 64] >> (bit % 64)) & 1UL;
}

static void set_bit(unsigned int bit, unsigned long *addr)
{
	addr[bit / 64] |= 1UL << (bit % 64);
}

static void clear_bit(unsigned int bit, unsigned long *addr)
{
	addr[bit / 64] &= ~(1UL << (bit % 64));
}

static bool test_and_set_bit(unsigned int bit, unsigned long *addr)
{
	bool old = test_bit(bit, addr);

	set_bit(bit, addr);
	return old;
}

static bool test_and_clear_bit(unsigned int bit, unsigned long *addr)
{
	bool old = test_bit(bit, addr);

	clear_bit(bit, addr);
	return old;
}

static void bitmap_or(unsigned long *d, const unsigned long *a,
		      const unsigned long *b, unsigned int nbits)
{
	unsigned int i;

	for (i = 0; i < BITS_TO_LONGS(nbits); i++)
		d[i] = a[i] | b[i];
}

/* lib/bitmap.c:177 __bitmap_andnot — VERBATIM semantics: whole words
 * unmasked, the PARTIAL last word masked with BITMAP_LAST_WORD_MASK,
 * and dst = src1 & ~src2 (include/linux/bitmap.h:51 — matrix.c relies
 * on this for "managed bits which are NOT allocated"). */
static bool bitmap_andnot(unsigned long *d, const unsigned long *a,
			  const unsigned long *b, unsigned int nbits)
{
	unsigned int k, lim = nbits / 64;
	unsigned long result = 0;

	for (k = 0; k < lim; k++)
		result |= (d[k] = a[k] & ~b[k]);
	if (nbits % 64)
		result |= (d[k] = a[k] & ~b[k] & (~0UL >> (64 - nbits % 64)));
	return result != 0;
}

static void bitmap_set(unsigned long *d, unsigned int off, unsigned int len)
{
	unsigned int b;

	for (b = off; b < off + len; b++)
		set_bit(b, d);
}

static unsigned int find_first_bit(const unsigned long *addr,
				   unsigned int nbits)
{
	unsigned int b;

	for (b = 0; b < nbits; b++)
		if (test_bit(b, addr))
			return b;
	return nbits;
}

/* lib/bitmap.c __bitmap_find_next_zero_area semantics (align==0 case:
 * no alignment; returns `size` when no area exists). */
static unsigned long bitmap_find_next_zero_area(unsigned long *map,
						unsigned long size,
						unsigned long start,
						unsigned int nr,
						unsigned long align)
{
	unsigned long index, i;

	(void)align; /* the frozen call sites pass 0 */
	for (index = start; index + nr <= size; index++) {
		for (i = 0; i < nr; i++)
			if (test_bit(index + i, map))
				break;
		if (i == nr)
			return index;
	}
	return size;
}

/* ------------------------------------------------------------------ */
/* kernel.h surface                                                    */
/* ------------------------------------------------------------------ */
#define __init

/* asm-generic/errno.h values (the frozen file's only error codes). */
#define EINVAL	22
#define ENOSPC	28

/* include/linux/stddef.h: sizeof(*p) + n * sizeof(p->mem[0]) (the flex
 * counter of __set_flex_counter is project-internal bookkeeping the
 * frozen file never reads; allocation size is what matters here). */
#define struct_size(p, mem, n)                                              \
	(sizeof(*(p)) + (size_t)(n) * sizeof((p)->mem[0]))

#define BUG_ON(x)                                                            \
	do {                                                                 \
		if (x) {                                                     \
			fprintf(stderr, "BUG_ON %s:%d\n", __FILE__,          \
				__LINE__);                                   \
			exit(2);                                             \
		}                                                            \
	} while (0)

#define WARN_ON_ONCE(x)                                                      \
	({                                                                   \
		bool __w = !!(x);                                            \
		if (__w)                                                     \
			fprintf(stderr, "WARN_ON_ONCE line %d\n",            \
				__LINE__);                                   \
		__w;                                                         \
	})

#define pr_warn(fmt, ...)                                                    \
	do {                                                                 \
		fprintf(stderr, "pr_warn: " fmt, ##__VA_ARGS__);             \
	} while (0)

#define trace_irq_matrix_alloc(...)              do {} while (0)
#define trace_irq_matrix_alloc_managed(...)      do {} while (0)
#define trace_irq_matrix_assign(...)             do {} while (0)
#define trace_irq_matrix_assign_system(...)      do {} while (0)
#define trace_irq_matrix_free(...)               do {} while (0)
#define trace_irq_matrix_offline(...)            do {} while (0)
#define trace_irq_matrix_online(...)             do {} while (0)
#define trace_irq_matrix_remove_managed(...)     do {} while (0)
#define trace_irq_matrix_remove_reserved(...)    do {} while (0)
#define trace_irq_matrix_reserve(...)            do {} while (0)
#define trace_irq_matrix_reserve_managed(...)    do {} while (0)

/* ------------------------------------------------------------------ */
/* allocation + percpu                                                */
/* ------------------------------------------------------------------ */
#define kzalloc_flex(s, mem, n)                                              \
	calloc(1, sizeof(s) + (size_t)(n) * sizeof((s).mem[0]))

#define kfree(p) free(p)

#define __percpu

static size_t shim_percpu_stride; /* the one percpu object's unit size */

static void *shim_alloc_percpu(size_t size, size_t align)
{
	/* The frozen file allocates exactly ONE percpu object (struct
	 * cpumap with a flex alloc_map[] — the kernel's percpu
	 * allocator strides units by the full allocated size, which is
	 * why per_cpu_ptr arithmetic here must use the unit size, NOT
	 * sizeof(*ptr) which excludes the flex array). */
	if (shim_percpu_stride) {
		fprintf(stderr, "second percpu allocation unsupported\n");
		exit(2);
	}
	shim_percpu_stride = (size + align - 1) / align * align;
	return calloc(NR_CPUS, shim_percpu_stride);
}

#define __alloc_percpu(size, align) shim_alloc_percpu((size), (align))

#define per_cpu_ptr(ptr, cpu)                                                \
	((typeof(*(ptr)) *)((char *)(ptr) +                                   \
			    (size_t)(cpu) * shim_percpu_stride))
#define this_cpu_ptr(ptr) per_cpu_ptr((ptr), 0)

/* ------------------------------------------------------------------ */
/* THE FROZEN MATRIX (whole file, minus includes/trace/debug_show)     */
/* ------------------------------------------------------------------ */
/* Prototypes (kernel: include/linux/irq.h) — the frozen file calls
 * some public functions before their definitions, as the kernel's
 * header allows. */
struct irq_matrix;

void irq_matrix_remove_managed(struct irq_matrix *m, const struct cpumask *msk);
int irq_matrix_reserve_managed(struct irq_matrix *m, const struct cpumask *msk);

#include "matrix_frozen.c"

/* ------------------------------------------------------------------ */
/* the corpus interpreter + canonical dump                             */
/* ------------------------------------------------------------------ */
static struct irq_matrix *M;
static FILE *OUT;

static void put_map(const char *tag, const unsigned long *map,
		    unsigned int bits)
{
	unsigned int i;

	fprintf(OUT, "%s", tag);
	for (i = 0; i < BITS_TO_LONGS(bits); i++)
		fprintf(OUT, " %016lx", map[i]);
	fprintf(OUT, "\n");
}

static void dump_state(void)
{
	struct cpumap *cm;
	unsigned int c;

	fprintf(OUT,
		"M online_maps=%u global_available=%u global_reserved=%u "
		"systembits_inalloc=%u total_allocated=%u\n",
		M->online_maps, M->global_available, M->global_reserved,
		M->systembits_inalloc, M->total_allocated);
	put_map("SYSMAP", M->system_map, M->matrix_bits);
	for (c = 0; c < (unsigned int)shim_nr_cpus; c++) {
		cm = per_cpu_ptr(M->maps, c);
		fprintf(OUT,
			"CPU %u init=%d online=%d avl=%u allocd=%u man=%u "
			"mana=%u\n",
			c, cm->initialized, cm->online, cm->available,
			cm->allocated, cm->managed, cm->managed_allocated);
		put_map("AMAP", cm->alloc_map, M->matrix_bits);
		put_map("MMAP", cm->managed_map, M->matrix_bits);
	}
}

static void parse_mask(const char *tok, struct cpumask *m)
{
	unsigned long v = strtoul(tok, NULL, 16);
	int c;

	memset(m, 0, sizeof(*m));
	for (c = 0; c < NR_CPUS; c++)
		if ((v >> c) & 1)
			set_bit(c, m->bits);
}

int main(int argc, char **argv)
{
	char line[256];
	int lineno = 0;
	FILE *IN;

	if (argc != 3) {
		fprintf(stderr, "usage: %s scenarios.txt dump.txt\n", argv[0]);
		return 1;
	}
	IN = fopen(argv[1], "r");
	OUT = fopen(argv[2], "w");
	if (!IN || !OUT) {
		perror("open");
		return 1;
	}
	for (int c = 0; c < NR_CPUS; c++)
		set_bit(c, shim_single[c].bits);

	while (fgets(line, sizeof(line), IN)) {
		char op[64];
		char *rest;
		size_t len;
		lineno++;
		/* Trim the line terminator BEFORE parsing so the raw
		 * mask tokens echoed into the dump are clean (the
		 * corpus echo uses %s of the operand text). */
		len = strlen(line);
		while (len && (line[len - 1] == '\n' || line[len - 1] == '\r'))
			line[--len] = '\0';
		if (line[0] == '#' || line[0] == '\0')
			continue;
		if (sscanf(line, "%63s", op) != 1)
			continue;
		rest = strchr(line, ' ');
		rest = rest ? rest + 1 : "";

		if (!strcmp(op, "cpus")) {
			shim_nr_cpus = atoi(rest);
			fprintf(OUT, "EV %d cpus %d\n", lineno, shim_nr_cpus);
		} else if (!strcmp(op, "alloc_matrix")) {
			unsigned b, s, e;

			sscanf(rest, "%u %u %u", &b, &s, &e);
			M = irq_alloc_matrix(b, s, e);
			fprintf(OUT, "EV %d alloc_matrix %u %u %u -> %s\n",
				lineno, b, s, e, M ? "ok" : "NULL");
		} else if (!strcmp(op, "assign_system")) {
			unsigned v = strtoul(rest, NULL, 0);
			bool repl = strstr(rest, "replace=1") != NULL;

			irq_matrix_assign_system(M, v, repl);
			fprintf(OUT, "EV %d assign_system %u replace=%d\n",
				lineno, v, repl);
		} else if (!strcmp(op, "online")) {
			irq_matrix_online(M);
			fprintf(OUT, "EV %d online\n", lineno);
		} else if (!strcmp(op, "offline")) {
			irq_matrix_offline(M);
			fprintf(OUT, "EV %d offline\n", lineno);
		} else if (!strcmp(op, "assign")) {
			unsigned v = strtoul(rest, NULL, 0);

			irq_matrix_assign(M, v);
			fprintf(OUT, "EV %d assign %u\n", lineno, v);
		} else if (!strcmp(op, "reserve")) {
			irq_matrix_reserve(M);
			fprintf(OUT, "EV %d reserve\n", lineno);
		} else if (!strcmp(op, "remove_reserved")) {
			irq_matrix_remove_reserved(M);
			fprintf(OUT, "EV %d remove_reserved\n", lineno);
		} else if (!strcmp(op, "reserve_managed")) {
			struct cpumask m;

			parse_mask(rest, &m);
			int r = irq_matrix_reserve_managed(M, &m);

			fprintf(OUT, "EV %d reserve_managed mask=%s -> %d\n",
				lineno, rest, r);
		} else if (!strcmp(op, "remove_managed")) {
			struct cpumask m;

			parse_mask(rest, &m);
			irq_matrix_remove_managed(M, &m);
			fprintf(OUT, "EV %d remove_managed mask=%s\n", lineno,
				rest);
		} else if (!strcmp(op, "alloc")) {
			unsigned res;
			char masktok[32];
			struct cpumask m;
			unsigned cpu = 99;
			int r;

			sscanf(rest, "%u %31s", &res, masktok);
			parse_mask(masktok, &m);
			r = irq_matrix_alloc(M, &m, res, &cpu);
			fprintf(OUT, "EV %d alloc reserved=%u mask=%s -> %d "
				"cpu=%u\n", lineno, res, masktok, r,
				r < 0 ? 99u : cpu);
		} else if (!strcmp(op, "alloc_managed")) {
			struct cpumask m;
			unsigned cpu = 99;
			int r;

			parse_mask(rest, &m);
			r = irq_matrix_alloc_managed(M, &m, &cpu);
			fprintf(OUT, "EV %d alloc_managed mask=%s -> %d "
				"cpu=%u\n", lineno, rest, r, r < 0 ? 99u : cpu);
		} else if (!strcmp(op, "free")) {
			unsigned v, c, man = 0;

			sscanf(rest, "%u %u %u", &v, &c, &man);
			irq_matrix_free(M, c, v, man);
			fprintf(OUT, "EV %d free %u cpu=%u managed=%u\n",
				lineno, v, c, man);
		} else if (!strcmp(op, "alloc_until_enospc")) {
			unsigned res;
			char masktok[32];
			struct cpumask m;
			unsigned cpu;
			int r, n = 0, first = -1;

			sscanf(rest, "%u %31s", &res, masktok);
			parse_mask(masktok, &m);
			for (;;) {
				cpu = 99;
				r = irq_matrix_alloc(M, &m, res, &cpu);
				if (r < 0)
					break;
				if (n == 0)
					first = r;
				n++;
			}
			fprintf(OUT, "EV %d alloc_until_enospc reserved=%u "
				"mask=%s count=%d first=%d last=%d\n", lineno,
				res, masktok, n, first, r);
		} else if (!strcmp(op, "available")) {
			fprintf(OUT, "EV %d available cpudown=%d -> %u\n",
				lineno, atoi(rest) != 0,
				irq_matrix_available(M, atoi(rest) != 0));
		} else if (!strcmp(op, "allocated")) {
			fprintf(OUT, "EV %d allocated cpudown=%d -> %u\n",
				lineno, atoi(rest) != 0,
				irq_matrix_allocated(M));
		} else if (!strcmp(op, "reserved")) {
			fprintf(OUT, "EV %d reserved -> %u\n", lineno,
				irq_matrix_reserved(M));
		} else if (!strcmp(op, "dump")) {
			fprintf(OUT, "EV %d dump\n", lineno);
			dump_state();
		} else {
			fprintf(stderr, "unknown op line %d: %s\n", lineno,
				op);
			return 1;
		}
	}
	(void)shim_mkmask;
	fclose(OUT);
	fclose(IN);
	printf("oracle ran %d scenario lines\n", lineno);
	return 0;
}
