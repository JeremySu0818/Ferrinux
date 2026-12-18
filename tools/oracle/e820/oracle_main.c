/* SPDX-License-Identifier: GPL-2.0-only */
/* M-B.5a e820 oracle harness — runs the SHARED scenario corpus
 * (scenarios.txt) through the UNMODIFIED frozen-baseline e820.c
 * fragments (oracle_generated.c, produced by generate_oracle.py from
 * /home/jeremy/ferrinux-ref/linux) + the real lib/sort.c, and emits the
 * canonical dump that arch/x86/kernel/e820/tests/e820_tests.rs must match
 * byte-for-byte (run.sh diffs them).
 *
 * TEST-ONLY tooling: the stub headers (under stub/linux/) replace the
 * kernel build environment; nothing here is linked into the Ferrinux
 * kernel (AGENTS.md: kernel logic in Rust; C here is the differential
 * oracle).
 *
 * Semantics mirrored from the Rust side (rust/arch/x86/kernel/e820):
 *  - append: reset table (nr=0, zeroed); append_e820_table(boot_arr,
 *    boot_nr); R: 0->ok, -ENOENT->enoent, -EINVAL->einval; captured
 *    pr_err messages -> M (concatenated, len:hex).
 *  - update: table = E lines, nr = N (or len(E)); e820__update_table;
 *    R: 0->done (N = table->nr_entries after), -1->skipped (N = input
 *    nr — table untouched, baseline return -1 leaves it as-is).
 *  - setup: reset table; boot_params fields from E/N/K lines;
 *    e820__memory_setup_default(); W = returned who; N/table from the
 *    global store after the call.
 *  - rangeadd: reset table; each A line via e820__range_add (global
 *    wrapper -> pr_err captured on table-full).
 *  - updaterange (M-B.5c): table = E lines, nr = N (or len(E)); each U
 *    line via e820__range_update (GLOBAL wrapper — the same entry point
 *    trim_bios_range calls); R = sum of the returned updated-byte
 *    counts (decimal).
 *  - removerange (M-B.5c): table = E lines, nr = N; each D line via
 *    e820__range_remove (global wrapper, void); R: done.
 *  - trim (M-B.5c): table = E lines, nr = N; the REAL trim_bios_range()
 *    composition from setup.c:753-774 (page-0 RAM->RESERVED + BIOS-range
 *    removal + re-sanitize); R: done.
 *
 * Corpus discipline (trim kinds): keep table headroom (cap 320) — the
 * __e820__range_add table-full pr_err path is not exercised by these
 * kinds (arch/x86/kernel/e820/src/trim.rs documents the same invariant; a
 * table-full scenario would diverge by construction and the differential
 * would catch it).
 */

#include <errno.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ------------------------------------------------------------------ */
/* Kernel-environment stubs (test-only).                               */
/* ------------------------------------------------------------------ */

#define __init
#define __initdata
#define __refdata
#define __ro_after_init

#define likely(x)   (x)
#define unlikely(x) (x)

#define ARRAY_SIZE(arr) (sizeof(arr) / sizeof((arr)[0]))

/* BUG_ON mirror: the scenarios must never fire it; firing = harness
 * bug -> loud abort (baseline semantics: die). */
#define BUG_ON(x)                                                          \
	do {                                                                \
		if (unlikely(x)) {                                          \
			fprintf(stderr, "ORACLE BUG_ON fired: %s\n", #x);   \
			abort();                                            \
		}                                                           \
	} while (0)

/* pr_err capture: the extracted __e820__range_add table-full message
 * (e820.c:174-175) is part of the observable output under test. */
static char msg_buf[1 << 16];
static size_t msg_len;

static void capture_reset(void)
{
	msg_len = 0;
	msg_buf[0] = '\0';
}

/* -Wno-format at build time: the kernel's own %llx-with-u64 usage is
 * LP64-equivalent on the host but glibc's checker complains; the
 * kernel printf handles u64 natively. Documented deviation of the
 * HARNESS only (extracted code is unmodified). */
__attribute__((format(printf, 1, 2)))
static void oracle_pr_err(const char *fmt, ...)
{
	va_list ap;
	int n;

	va_start(ap, fmt);
	n = vsnprintf(msg_buf + msg_len, sizeof(msg_buf) - msg_len, fmt, ap);
	va_end(ap);
	if (n < 0) {
		fprintf(stderr, "ORACLE: capture overflow/truncation\n");
		abort();
	}
	msg_len += (size_t)n;
	if (msg_len >= sizeof(msg_buf)) {
		fprintf(stderr, "ORACLE: msg_buf exhausted\n");
		abort();
	}
}

#define pr_err oracle_pr_err
#define pr_info(...) do { } while (0) /* not used by extracted set */
#define pr_cont(...)  do { } while (0)

/* printk stub (M-B.5c trim extension): the extracted
 * __e820__range_update/e820__range_remove emit KERN_DEBUG traces
 * (e820.c:488, :563) that are NOT part of the observable table state
 * under test, and the Rust side does not implement them either — the
 * pr_err capture above (table-full messages) remains the only captured
 * text. Test-only stub. */
#define KERN_DEBUG ""
#define printk(...) do { } while (0)

/* max/min for the extracted fragments (e820.c:520-521, :592-593 use
 * max()/min() on u64 operands; the kernel's type-safe versions differ
 * only in compile-time checking — runtime semantics identical). */
#define max(a, b) ((a) > (b) ? (a) : (b))
#define min(a, b) ((a) < (b) ? (a) : (b))

/* Constants used by the extracted trim_bios_range (setup.c:753-775):
 * BIOS_BEGIN/BIOS_END (arch/x86/include/asm/e820/types.h:96-97);
 * PAGE_SIZE — x86 PAGE_SHIFT comes from CONFIG_PAGE_SHIFT
 * (include/vdso/page.h:13; arch/Kconfig:1393); the reference defconfig
 * build sets CONFIG_PAGE_SHIFT=12 (builds/defconfig-20261217T021654Z/
 * .config:872 + include/generated/autoconf.h:21). Same values as
 * arch/x86/kernel/e820/src/trim.rs (each pinned to its own citation). */
#define BIOS_BEGIN		0x000a0000
#define BIOS_END		0x00100000
#define PAGE_SIZE		(1UL << 12)

/* ------------------------------------------------------------------ */
/* Minimal baseline types (values verified against the frozen tree).   */
/* ------------------------------------------------------------------ */

/* enum e820_type: arch/x86/include/asm/e820/types.h:10-38. */
enum e820_type {
	E820_TYPE_RAM	    = 1,
	E820_TYPE_RESERVED    = 2,
	E820_TYPE_ACPI	    = 3,
	E820_TYPE_NVS	    = 4,
	E820_TYPE_UNUSABLE    = 5,
	E820_TYPE_PMEM	    = 7,
	E820_TYPE_PRAM	    = 12,
	E820_TYPE_SOFT_RESERVED = 0xefffffff,
};

/* struct boot_e820_entry: arch/x86/include/uapi/asm/setup_data.h:45-49
 * (packed 20-byte uapi stride). struct e820_entry (kernel side):
 * arch/x86/include/asm/e820/types.h:47-50 (same packed layout). */
struct boot_e820_entry {
	uint64_t addr;
	uint64_t size;
	uint32_t type;
} __attribute__((packed));

struct e820_entry {
	uint64_t addr;
	uint64_t size;
	enum e820_type type;
} __attribute__((packed));

_Static_assert(sizeof(struct boot_e820_entry) == 20, "uapi stride");
_Static_assert(sizeof(struct e820_entry) == 20, "kernel stride");

/* Table sizes: E820_MAX_ENTRIES_ZEROPAGE = 128
 * (arch/x86/include/uapi/asm/bootparam.h:108); E820_MAX_ENTRIES =
 * 128 + 3*MAX_NUMNODES (types.h:80); MAX_NUMNODES = 1 << NODES_SHIFT
 * (nodemask_types.h:13); reference defconfig: CONFIG_NODES_SHIFT=6. */
#define E820_MAX_ENTRIES_ZEROPAGE 128
#define NODES_SHIFT 6
#define MAX_NUMNODES (1 << NODES_SHIFT)
#define E820_MAX_ENTRIES (E820_MAX_ENTRIES_ZEROPAGE + 3 * MAX_NUMNODES)

/* struct e820_table: types.h:85-88. */
struct e820_table {
	uint32_t nr_entries;
	struct e820_entry entries[E820_MAX_ENTRIES];
};

/* Constants used by the extracted fallback: LOWMEMSIZE
 * (arch/x86/include/asm/setup.h:107), HIGH_MEMORY (types.h:99). */
#define LOWMEMSIZE()	(0x9f000)
#define HIGH_MEMORY		0x00100000

/* boot_params mini-structure: ONLY the fields the extracted
 * e820__memory_setup_default touches (e820.c:1244-1256):
 * e820_table, e820_entries, alt_mem_k, screen_info.ext_mem_k.
 * Field types per arch/x86/include/uapi/asm/bootparam.h:135-137,159 +
 * include/uapi/linux/screen_info.h:14 (__u16 ext_mem_k). Named access
 * in C -> mini-layout offsets are irrelevant to the oracle. */
struct mini_screen_info {
	uint16_t ext_mem_k;
};

struct mini_boot_params {
	struct boot_e820_entry e820_table[E820_MAX_ENTRIES_ZEROPAGE];
	uint8_t e820_entries;
	uint32_t alt_mem_k;
	struct mini_screen_info screen_info;
};

/* The extracted code references these globals by name (e820.c:62 for
 * the e820_table pointer; boot_params throughout). */
static struct e820_table e820_table_store;
struct e820_table *e820_table = &e820_table_store;
static struct mini_boot_params boot_params;

/* ------------------------------------------------------------------ */
/* Extracted baseline fragments (generated; provenance in header).     */
/* ------------------------------------------------------------------ */

#include "oracle_generated.c"

/* ------------------------------------------------------------------ */
/* Scenario corpus parsing (grammar: scenarios.txt header).            */
/* ------------------------------------------------------------------ */

enum kind {
	KIND_APPEND,
	KIND_UPDATE,
	KIND_SETUP,
	KIND_RANGEADD,
	KIND_UPDATERANGE,
	KIND_REMOVERANGE,
	KIND_TRIM,
};

struct entry {
	uint64_t addr;
	uint64_t size;
	uint32_t type;
};

/* One trim-kind operation (M-B.5c): U = range_update(start, size, t1,
 * t2); D = range_remove(start, size, t1). */
struct trim_op {
	uint64_t start;
	uint64_t size;
	uint64_t t1;
	uint64_t t2;
};

struct scenario {
	char name[128];
	enum kind kind;
	struct entry entries[512];
	size_t n_entries;
	struct entry adds[512];
	size_t n_adds;
	struct trim_op ops[256];
	size_t n_ops;
	int have_nr;
	uint32_t nr;
	uint32_t alt_mem_k;
	uint32_t ext_mem_k;
};

/* Parse "0x..." hex or decimal — identical rule to the Rust side
 * (explicit: base 0 would treat leading-zero decimals as octal). */
static uint64_t parse_num(const char *s)
{
	char *end;
	uint64_t v;

	if (s[0] == '0' && (s[1] == 'x' || s[1] == 'X'))
		v = strtoull(s, &end, 16);
	else
		v = strtoull(s, &end, 10);
	if (end == s || *end != '\0') {
		fprintf(stderr, "ORACLE: parse error: %s\n", s);
		abort();
	}
	return v;
}

static struct scenario *scenarios[256];
static size_t n_scenarios;

static void parse_scenarios(const char *path)
{
	FILE *f = fopen(path, "r");
	char line[512];
	struct scenario *cur = NULL;
	int lineno = 0;

	if (!f) {
		fprintf(stderr, "ORACLE: cannot open %s\n", path);
		exit(1);
	}
	while (fgets(line, sizeof(line), f)) {
		char kw[16], a[128], b[128], c[128], d[128];
		lineno++;

		/* trim + skip comments/blanks */
		char *p = line;
		while (*p == ' ' || *p == '\t')
			p++;
		if (*p == '#' || *p == '\n' || *p == '\r' || *p == '\0')
			continue;

		d[0] = '\0';
		if (sscanf(p, "%15s %127s %127s %127s %127s", kw, a, b, c, d) < 1)
			continue;

		if (!strcmp(kw, "S")) {
			if (n_scenarios >= 256) {
				fprintf(stderr, "ORACLE: too many scenarios\n");
				abort();
			}
			cur = calloc(1, sizeof(*cur));
			snprintf(cur->name, sizeof(cur->name), "%s", a);
			if (!strcmp(b, "append"))
				cur->kind = KIND_APPEND;
			else if (!strcmp(b, "update"))
				cur->kind = KIND_UPDATE;
			else if (!strcmp(b, "setup"))
				cur->kind = KIND_SETUP;
			else if (!strcmp(b, "rangeadd"))
				cur->kind = KIND_RANGEADD;
			else if (!strcmp(b, "updaterange"))
				cur->kind = KIND_UPDATERANGE;
			else if (!strcmp(b, "removerange"))
				cur->kind = KIND_REMOVERANGE;
			else if (!strcmp(b, "trim"))
				cur->kind = KIND_TRIM;
			else {
				fprintf(stderr, "ORACLE: line %d: bad kind %s\n",
					lineno, b);
				abort();
			}
			scenarios[n_scenarios++] = cur;
		} else if (!strcmp(kw, "E") || !strcmp(kw, "A")) {
			struct entry e = {
				.addr = parse_num(a),
				.size = parse_num(b),
				.type = (uint32_t)parse_num(c),
			};
			if (!cur) {
				fprintf(stderr, "ORACLE: %s before S\n", kw);
				abort();
			}
			if (!strcmp(kw, "E")) {
				if (cur->n_entries >= 512)
					abort(); /* capacity */
				cur->entries[cur->n_entries++] = e;
			} else {
				if (cur->n_adds >= 512)
					abort();
				cur->adds[cur->n_adds++] = e;
			}
		} else if (!strcmp(kw, "U") || !strcmp(kw, "D")) {
			struct trim_op op = { 0 };
			if (!cur) {
				fprintf(stderr, "ORACLE: %s before S\n", kw);
				abort();
			}
			if (cur->n_ops >= 256) {
				fprintf(stderr, "ORACLE: ops capacity\n");
				abort();
			}
			op.start = parse_num(a);
			op.size = parse_num(b);
			op.t1 = parse_num(c);
			if (kw[0] == 'U') {
				if (d[0] == '\0') {
					fprintf(stderr,
						"ORACLE: U needs 4 operands\n");
					abort();
				}
				op.t2 = parse_num(d);
			}
			cur->ops[cur->n_ops++] = op;
		} else if (!strcmp(kw, "N")) {
			cur->have_nr = 1;
			cur->nr = (uint32_t)parse_num(a);
		} else if (!strcmp(kw, "K")) {
			cur->alt_mem_k = (uint32_t)parse_num(a);
			cur->ext_mem_k = (uint32_t)parse_num(b);
		} else {
			fprintf(stderr, "ORACLE: line %d: unknown kw %s\n",
				lineno, kw);
			abort();
		}
	}
	fclose(f);
}

/* ------------------------------------------------------------------ */
/* Dump emission (canonical format — scenarios.txt header).            */
/* ------------------------------------------------------------------ */

static FILE *dump;

static void emit_hex(const unsigned char *data, size_t len)
{
	static const char hexd[] = "0123456789abcdef";
	for (size_t i = 0; i < len; i++) {
		fputc(hexd[data[i] >> 4], dump);
		fputc(hexd[data[i] & 0xf], dump);
	}
}

static void run_scenario(struct scenario *sc)
{
	capture_reset();
	memset(&e820_table_store, 0, sizeof(e820_table_store));
	memset(&boot_params, 0, sizeof(boot_params));

	fprintf(dump, "S %s\n", sc->name);

	uint32_t nr_out = 0;
	const char *who = NULL;
	char rtoken[32];

	uint32_t boot_nr = sc->have_nr ? sc->nr : (uint32_t)sc->n_entries;

	switch (sc->kind) {
	case KIND_APPEND: {
		static struct boot_e820_entry boot_arr[512];
		for (size_t i = 0; i < sc->n_entries; i++) {
			boot_arr[i].addr = sc->entries[i].addr;
			boot_arr[i].size = sc->entries[i].size;
			boot_arr[i].type = sc->entries[i].type;
		}
		int ret = append_e820_table(boot_arr, boot_nr);
		if (ret == 0)
			snprintf(rtoken, sizeof(rtoken), "ok");
		else if (ret == -ENOENT)
			snprintf(rtoken, sizeof(rtoken), "enoent");
		else if (ret == -EINVAL)
			snprintf(rtoken, sizeof(rtoken), "einval");
		else {
			fprintf(stderr, "ORACLE: unexpected append ret %d\n",
				ret);
			abort();
		}
		nr_out = e820_table_store.nr_entries;
		break;
	}
	case KIND_UPDATE: {
		for (size_t i = 0; i < sc->n_entries; i++) {
			e820_table_store.entries[i].addr = sc->entries[i].addr;
			e820_table_store.entries[i].size = sc->entries[i].size;
			e820_table_store.entries[i].type =
				sc->entries[i].type;
		}
		uint32_t input_nr = boot_nr;
		e820_table_store.nr_entries = input_nr;
		int ret = e820__update_table(&e820_table_store);
		if (ret == 0) {
			snprintf(rtoken, sizeof(rtoken), "done");
			nr_out = e820_table_store.nr_entries;
		} else if (ret == -1) {
			snprintf(rtoken, sizeof(rtoken), "skipped");
			/* table untouched: nr stays the input */
			nr_out = input_nr;
		} else {
			fprintf(stderr, "ORACLE: unexpected update ret %d\n",
				ret);
			abort();
		}
		break;
	}
	case KIND_SETUP: {
		for (size_t i = 0; i < sc->n_entries &&
				   i < E820_MAX_ENTRIES_ZEROPAGE; i++) {
			boot_params.e820_table[i].addr = sc->entries[i].addr;
			boot_params.e820_table[i].size = sc->entries[i].size;
			boot_params.e820_table[i].type = sc->entries[i].type;
		}
		boot_params.e820_entries = (uint8_t)boot_nr;
		boot_params.alt_mem_k = sc->alt_mem_k;
		boot_params.screen_info.ext_mem_k = (uint16_t)sc->ext_mem_k;
		char *w = e820__memory_setup_default();
		snprintf(rtoken, sizeof(rtoken), "ok");
		who = w;
		nr_out = e820_table_store.nr_entries;
		break;
	}
	case KIND_RANGEADD: {
		for (size_t i = 0; i < sc->n_adds; i++) {
			e820__range_add(sc->adds[i].addr, sc->adds[i].size,
					sc->adds[i].type);
		}
		snprintf(rtoken, sizeof(rtoken), "done");
		nr_out = e820_table_store.nr_entries;
		break;
	}
	case KIND_UPDATERANGE: {
		for (size_t i = 0; i < sc->n_entries; i++) {
			e820_table_store.entries[i].addr = sc->entries[i].addr;
			e820_table_store.entries[i].size = sc->entries[i].size;
			e820_table_store.entries[i].type =
				sc->entries[i].type;
		}
		e820_table_store.nr_entries = boot_nr;
		uint64_t total = 0;
		for (size_t i = 0; i < sc->n_ops; i++)
			total += e820__range_update(sc->ops[i].start,
						    sc->ops[i].size,
					    (enum e820_type)sc->ops[i].t1,
					    (enum e820_type)sc->ops[i].t2);
		snprintf(rtoken, sizeof(rtoken), "%llu",
			 (unsigned long long)total);
		nr_out = e820_table_store.nr_entries;
		break;
	}
	case KIND_REMOVERANGE: {
		for (size_t i = 0; i < sc->n_entries; i++) {
			e820_table_store.entries[i].addr = sc->entries[i].addr;
			e820_table_store.entries[i].size = sc->entries[i].size;
			e820_table_store.entries[i].type =
				sc->entries[i].type;
		}
		e820_table_store.nr_entries = boot_nr;
		for (size_t i = 0; i < sc->n_ops; i++)
			e820__range_remove(sc->ops[i].start, sc->ops[i].size,
					  (enum e820_type)sc->ops[i].t1);
		snprintf(rtoken, sizeof(rtoken), "done");
		nr_out = e820_table_store.nr_entries;
		break;
	}
	case KIND_TRIM: {
		for (size_t i = 0; i < sc->n_entries; i++) {
			e820_table_store.entries[i].addr = sc->entries[i].addr;
			e820_table_store.entries[i].size = sc->entries[i].size;
			e820_table_store.entries[i].type =
				sc->entries[i].type;
		}
		e820_table_store.nr_entries = boot_nr;
		/* The REAL composed trim_bios_range (setup.c:753-774):
		 * page-0 RAM->RESERVED + BIOS-range removal + re-sanitize,
		 * against the global e820_table the harness wires up. */
		trim_bios_range();
		snprintf(rtoken, sizeof(rtoken), "done");
		nr_out = e820_table_store.nr_entries;
		break;
	}
	}

	fprintf(dump, "R %s\n", rtoken);
	if (who)
		fprintf(dump, "W %s\n", who);
	if (msg_len > 0)
		fprintf(dump, "M %zu:", msg_len), emit_hex((unsigned char *)msg_buf, msg_len),
			fprintf(dump, "\n");
	fprintf(dump, "N %u\n", nr_out);
	for (uint32_t i = 0; i < nr_out; i++) {
		fprintf(dump, "E %llu %llu %u\n",
			(unsigned long long)e820_table_store.entries[i].addr,
			(unsigned long long)e820_table_store.entries[i].size,
			(unsigned)e820_table_store.entries[i].type);
	}
}

int main(int argc, char **argv)
{
	const char *scenario_path = argc > 1 ? argv[1]
		: "scenarios.txt";
	const char *dump_path = argc > 2 ? argv[2] : NULL;

	if (dump_path) {
		dump = fopen(dump_path, "w");
		if (!dump) {
			fprintf(stderr, "ORACLE: cannot open %s\n", dump_path);
			return 1;
		}
	} else {
		dump = stdout;
	}

	parse_scenarios(scenario_path);
	if (n_scenarios == 0) {
		fprintf(stderr, "ORACLE: empty scenario corpus\n");
		return 1;
	}

	for (size_t i = 0; i < n_scenarios; i++)
		run_scenario(scenarios[i]);

	if (dump != stdout)
		fclose(dump);
	fprintf(stderr, "ORACLE: %zu scenarios run\n", n_scenarios);
	return 0;
}