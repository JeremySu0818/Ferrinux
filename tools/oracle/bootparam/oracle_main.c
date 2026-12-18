/* SPDX-License-Identifier: GPL-2.0-only */
/* M-B.5b bootparam oracle harness — runs the SHARED scenario corpus
 * (scenarios.txt) through the UNMODIFIED frozen-tree
 * sanitize_boot_params (arch/x86/include/asm/bootparam_utils.h:38-96,
 * included verbatim) operating on the REAL struct boot_params
 * (arch/x86/include/uapi/asm/bootparam.h), and dumps the full
 * 4096-byte result per scenario. The Rust side (rust/arch/x86/kernel/bootparam tests,
 * FERRINUX_BOOTPARAM_DUMP) must match byte-for-byte (run.sh diffs).
 *
 * TEST-ONLY tooling: stub headers (stub/linux/) replace the kernel
 * build environment; nothing here is linked into the Ferrinux kernel.
 *
 * Scenario semantics (shared grammar, scenarios.txt header):
 *   F <mul> <add>  fill bp[i] = (i*mul + add) & 0xff (defaults 31 17)
 *   V <val>        sentinel byte value (default 0xff)
 * The oracle uses the REAL struct fields (bp.sentinel) and the REAL
 * static-inline sanitize_boot_params; _Static_assert pins
 * sizeof(struct boot_params) == the Rust crate's BOOT_PARAMS_SIZE.
 */

#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The REAL frozen-tree header below carries the note "This file is
 * included from multiple environments. Do not add completing #includes
 * to make it standalone." (bootparam_utils.h:8-11) — the includer
 * provides the environment (in the kernel: linux/kernel.h ->
 * array_size.h). Mirror that: ARRAY_SIZE before the header. */
#include <linux/array_size.h>

/* The REAL frozen-tree headers (include paths set by run.sh): */
#include <asm/bootparam_utils.h> /* sanitize_boot_params (static inline) */

/* sizeof(struct boot_params) must equal the Rust crate's constant
 * (arch/x86/kernel/bootparam/src/lib.rs BOOT_PARAMS_SIZE = 0x1000). */
_Static_assert(sizeof(struct boot_params) == 0x1000,
	       "boot_params size != 4096 (Rust BOOT_PARAMS_SIZE)");
/* And the sentinel offset must match the Rust constant. */
_Static_assert(offsetof(struct boot_params, sentinel) == 0x1ef,
	       "sentinel offset != 0x1ef");

/* ------------------------------------------------------------------ */
/* Scenario corpus (grammar: scenarios.txt header).                    */
/* ------------------------------------------------------------------ */

struct scenario {
	char name[64];
	unsigned mul;
	unsigned add;
	unsigned sentinel;
};

static struct scenario scenarios[64];
static size_t n_scenarios;

/* Parse "0x..." hex or decimal — identical rule to the Rust side. */
static unsigned long parse_num(const char *s)
{
	char *end;
	unsigned long v;

	if (s[0] == '0' && (s[1] == 'x' || s[1] == 'X'))
		v = strtoul(s, &end, 16);
	else
		v = strtoul(s, &end, 10);
	if (end == s || *end != '\0') {
		fprintf(stderr, "ORACLE-BP: parse error: %s\n", s);
		abort();
	}
	return (unsigned)v;
}

static void parse_scenarios(const char *path)
{
	FILE *f = fopen(path, "r");
	char line[256];
	struct scenario *cur = NULL;
	int lineno = 0;

	if (!f) {
		fprintf(stderr, "ORACLE-BP: cannot open %s\n", path);
		exit(1);
	}
	while (fgets(line, sizeof(line), f)) {
		char kw[16], a[64], b[64];
		lineno++;

		char *p = line;
		while (*p == ' ' || *p == '\t')
			p++;
		if (*p == '#' || *p == '\n' || *p == '\r' || *p == '\0')
			continue;

		if (sscanf(p, "%15s %63s %63s", kw, a, b) < 1)
			continue;

		if (!strcmp(kw, "S")) {
			if (n_scenarios >= 64) {
				fprintf(stderr, "ORACLE-BP: too many scenarios\n");
				abort();
			}
			cur = &scenarios[n_scenarios++];
			memset(cur, 0, sizeof(*cur));
			snprintf(cur->name, sizeof(cur->name), "%s", a);
			cur->mul = 31; /* defaults (scenarios.txt) */
			cur->add = 17;
			cur->sentinel = 0xff;
		} else if (!strcmp(kw, "F")) {
			if (!cur) {
				fprintf(stderr, "ORACLE-BP: F before S\n");
				abort();
			}
			cur->mul = (unsigned)parse_num(a);
			cur->add = (unsigned)parse_num(b);
		} else if (!strcmp(kw, "V")) {
			if (!cur) {
				fprintf(stderr, "ORACLE-BP: V before S\n");
				abort();
			}
			cur->sentinel = (unsigned)parse_num(a);
		} else {
			fprintf(stderr, "ORACLE-BP: line %d: unknown kw %s\n",
				lineno, kw);
			abort();
		}
	}
	fclose(f);
}

/* ------------------------------------------------------------------ */
/* Run + dump.                                                         */
/* ------------------------------------------------------------------ */

int main(int argc, char **argv)
{
	const char *scenario_path = argc > 1 ? argv[1] : "scenarios.txt";
	const char *dump_path = argc > 2 ? argv[2] : NULL;
	FILE *dump = stdout;

	if (dump_path) {
		dump = fopen(dump_path, "w");
		if (!dump) {
			fprintf(stderr, "ORACLE-BP: cannot open %s\n", dump_path);
			return 1;
		}
	}

	parse_scenarios(scenario_path);
	if (n_scenarios == 0) {
		fprintf(stderr, "ORACLE-BP: empty scenario corpus\n");
		return 1;
	}

	for (size_t i = 0; i < n_scenarios; i++) {
		struct scenario *sc = &scenarios[i];
		/* The REAL struct on the C stack (4096 bytes; the oracle
		 * is host tooling — stack depth is a non-issue). */
		struct boot_params bp;
		unsigned char *raw = (unsigned char *)&bp;
		size_t j;

		memset(raw, 0, sizeof(bp));
		for (j = 0; j < sizeof(bp); j++)
			raw[j] = (unsigned char)((j * sc->mul + sc->add) & 0xff);
		bp.sentinel = (uint8_t)sc->sentinel;

		/* THE function under test — the real frozen-tree
		 * sanitize_boot_params. */
		sanitize_boot_params(&bp);

		fprintf(dump, "S %s\n", sc->name);
		fputs("B ", dump);
		for (j = 0; j < sizeof(bp); j++)
			fprintf(dump, "%02x", raw[j]);
		fputc('\n', dump);
	}

	if (dump != stdout)
		fclose(dump);
	fprintf(stderr, "ORACLE-BP: %zu scenarios run\n", n_scenarios);
	return 0;
}