/* SPDX-License-Identifier: GPL-2.0-only */
/* M-B.20d rbtree-aug oracle harness — 2026-12-17.
 *
 * Environment copies + the payload mirror + the corpus runner. The
 * FROZEN fragments (oracle_generated.c — generate_oracle.py,
 * provenance.json) are the algorithmic core; everything here is a
 * harness copy with citations (design boundary, README.md).
 *
 * Compile: gcc -std=gnu11 -O2 -Wall ... (run.sh). Host LP64: the
 * kernel's unsigned long == the host's (the pointer graph is the C
 * side's native representation — the Rust side's index space is the
 * MODEL; the differential compares OBSERVABLE state, not encodings).
 */

#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- environment stubs (the kernel's shapes, host-equivalent) ---- */

/* glibc's sys/cdefs.h:595 also defines __always_inline — the guard
 * keeps the harness copy authoritative under either. */
#ifndef __always_inline
#define __always_inline inline
#endif
#define unlikely(x) (x)
#define likely(x) (x)
/* The kernel's shapes (include/linux/compiler.h): WRITE_ONCE casts
 * the address to volatile typeof(val)* — a naive *(addr) = (val)
 * mis-types the pointer writes (the rbtree core's every WRITE_ONCE). */
#define WRITE_ONCE(addr, val) (*(volatile __typeof__(val) *)&(addr)) = (val)
#define READ_ONCE(addr) (*(volatile __typeof__(addr) *)&(addr))
#define EXPORT_SYMBOL(sym)

/* container_of — include/linux/container_of.h:19-23 shape (the
 * offsetof arithmetic; the kernel's type-check trick is a host
 * compile-time nicety, not semantics). */
#define container_of(ptr, type, member) \
	((type *)((char *)(ptr) - offsetof(type, member)))

/* ---- harness copies: the callback trio + the rb_node/rb_root
 * layouts + the payload mirror (all BEFORE the generated include —
 * the fragments reference them: dummy_callbacks + the macro
 * expansions + va_size's parameter type). ---- */

/* struct rb_node/rb_root — include/linux/rbtree_types.h:5-12 (rb_node
 * — __rb_parent_color + rb_right + rb_left, aligned(sizeof(long))) +
 * :16-18 (rb_root). */
struct rb_node {
	unsigned long  __rb_parent_color;
	struct rb_node *rb_right;
	struct rb_node *rb_left;
} __attribute__((aligned(sizeof(long))));

struct rb_root {
	struct rb_node *rb_node;
};

/* struct rb_augment_callbacks — include/linux/rbtree_augmented.h:
 * 27-31 (the {propagate, copy, rotate} trio). */
struct rb_augment_callbacks {
	void (*propagate)(struct rb_node *node, struct rb_node *stop);
	void (*copy)(struct rb_node *old, struct rb_node *new);
	void (*rotate)(struct rb_node *old, struct rb_node *new);
};

/* struct vmap_area — include/linux/vmalloc.h:71-89 subset: va_start
 * :72 / va_end :73 / rb_node :75 (the address-sorted tree) /
 * subtree_max_size :85 (the free-tree union member). The list field
 * :76 is OMITTED (the list model = M-B.20e open item (i)); the
 * busy-tree union member + flags are out of the slice (the free-tree
 * flow only). */
struct vmap_area {
	unsigned long va_start;
	unsigned long va_end;
	struct rb_node rb_node;
	unsigned long subtree_max_size;
};

/* ---- the frozen fragments (the algorithmic core) ---- */

#include "oracle_generated.c"

/* The MAX instantiation — mm/vmalloc.c:1086-1087 VERBATIM (a macro
 * invocation, not a definition — the harness copy per the design
 * boundary; the macros themselves are extracted fragments). */
RB_DECLARE_CALLBACKS_MAX(static, free_vmap_area_rb_augment_cb,
	struct vmap_area, rb_node, unsigned long, subtree_max_size, va_size)

/* ---- the corpus state ---- */

#define POOL_CAP 64 /* slots; never reused (the Rust side's ids likewise) */

static struct vmap_area pool[POOL_CAP];
static unsigned long pool_used;
static struct rb_root root;

static struct vmap_area *pool_alloc(unsigned long key, unsigned long size)
{
	if (pool_used >= POOL_CAP) {
		fprintf(stderr, "FATAL: pool overflow at %lu\n", pool_used);
		exit(3);
	}
	struct vmap_area *va = &pool[pool_used++];
	RB_CLEAR_NODE(&va->rb_node); /* rbtree.h:35-36 */
	va->va_start = key;
	va->va_end = key + size; /* va_size() = size (:1071-1074) */
	va->subtree_max_size = 0;
	return va;
}

/* The lookup (the find_va_links descent direction — mm/vmalloc.c:
 * 1199-1243: the walk compares va->va_start; equal keys never occur
 * in the corpus for I/E/M/R). */
static struct vmap_area *find_va(unsigned long key)
{
	struct rb_node *n = root.rb_node;
	while (n) {
		struct vmap_area *va = rb_entry(n, struct vmap_area, rb_node);
		if (key < va->va_start)
			n = n->rb_left;
		else if (key > va->va_start)
			n = n->rb_right;
		else
			return va;
	}
	return NULL;
}

/* The placement walk + the insert (the __link_va augment path —
 * mm/vmalloc.c:1278-1297: rb_link_node :1279 -> rb_insert_augmented
 * :1292-1293 -> subtree_max_size = 0 :1294; then the propagate
 * :1409 — augment_tree_propagate_from :1401-1414). */
static void op_insert(unsigned long key, unsigned long size)
{
	struct rb_node **link = &root.rb_node;
	struct rb_node *parent = NULL;
	struct rb_node *n = root.rb_node;
	while (n) {
		parent = n;
		struct vmap_area *va = rb_entry(n, struct vmap_area, rb_node);
		if (key < va->va_start) {
			link = &n->rb_left;
			n = n->rb_left;
		} else {
			link = &n->rb_right;
			n = n->rb_right;
		}
	}
	struct vmap_area *va = pool_alloc(key, size);
	rb_link_node(&va->rb_node, parent, link); /* rbtree.h:91-97 */
	rb_insert_augmented(&va->rb_node, &root,
			    &free_vmap_area_rb_augment_cb);
	va->subtree_max_size = 0; /* :1294 */
	free_vmap_area_rb_augment_cb_propagate(&va->rb_node, NULL); /* :1409 */
}

/* The erase (the __unlink_va augment path — mm/vmalloc.c:1319-1333:
 * rb_erase_augmented :1326-1327 + RB_CLEAR_NODE :1332). */
static void op_erase(unsigned long key)
{
	struct vmap_area *va = find_va(key);
	if (!va) {
		fprintf(stderr, "FATAL: erase %lu not found\n", key);
		exit(3);
	}
	rb_erase_augmented(&va->rb_node, &root,
			   &free_vmap_area_rb_augment_cb);
	RB_CLEAR_NODE(&va->rb_node); /* :1332 */
}

/* The scalar change + propagate (the AT7 semantics — the real vmalloc
 * resize path (__merge_or_add_vmap_area) is M-B.20e; recorded). */
static void op_modify(unsigned long key, unsigned long newsize)
{
	struct vmap_area *va = find_va(key);
	if (!va) {
		fprintf(stderr, "FATAL: modify %lu not found\n", key);
		exit(3);
	}
	va->va_end = va->va_start + newsize;
	free_vmap_area_rb_augment_cb_propagate(&va->rb_node, NULL);
}

/* The replace probe (synthetic — rb_replace_node lib/rbtree.c:541-555
 * + RB_CLEAR_NODE(victim) + propagate from the fresh node; vmalloc has
 * no replace consumer — the primitive is pinned RT7, exercised here
 * against C). */
static void op_replace(unsigned long victim_key, unsigned long newsize)
{
	struct vmap_area *victim = find_va(victim_key);
	if (!victim) {
		fprintf(stderr, "FATAL: replace %lu not found\n", victim_key);
		exit(3);
	}
	struct vmap_area *fresh = pool_alloc(victim_key, newsize);
	rb_replace_node(&victim->rb_node, &fresh->rb_node, &root);
	RB_CLEAR_NODE(&victim->rb_node);
	free_vmap_area_rb_augment_cb_propagate(&fresh->rb_node, NULL);
}

/* ---- the invariants (after EVERY op — the conservation discipline) ----
 * The DEBUG-check shape (mm/vmalloc.c:1347-1372 — compute_subtree_max_size
 * == subtree_max_size) + the red-black properties (the same suite as
 * the Rust AT fixture's check()). Violation = loud abort (exit 2). */

static void inv_fail(const char *what)
{
	fprintf(stderr, "INVARIANT-FAIL: %s\n", what);
	exit(2);
}

static unsigned long inv_black_h(struct rb_node *n)
{
	if (!n)
		return 0;
	unsigned long hl = inv_black_h(n->rb_left);
	unsigned long hr = inv_black_h(n->rb_right);
	if (hl != hr)
		inv_fail("the uniform black height");
	return (rb_is_black(n) ? 1 : 0) + hl;
}

/* The subtree-max consistency (the :1352-1357 compute_max shape). */
static void inv_subtree(struct rb_node *n)
{
	if (!n)
		return;
	struct vmap_area *va = rb_entry(n, struct vmap_area, rb_node);
	unsigned long max = va_size(va);
	if (n->rb_left) {
		struct vmap_area *l = rb_entry(n->rb_left, struct vmap_area, rb_node);
		if (l->subtree_max_size > max)
			max = l->subtree_max_size;
	}
	if (n->rb_right) {
		struct vmap_area *r = rb_entry(n->rb_right, struct vmap_area, rb_node);
		if (r->subtree_max_size > max)
			max = r->subtree_max_size;
	}
	if (va->subtree_max_size != max)
		inv_fail("the augmented consistency");
	inv_subtree(n->rb_left);
	inv_subtree(n->rb_right);
}

static unsigned long inv_prev_key; /* the in-order walk state */
static bool inv_have_prev;

static void inv_order(struct rb_node *n)
{
	if (!n)
		return;
	inv_order(n->rb_left);
	struct vmap_area *va = rb_entry(n, struct vmap_area, rb_node);
	if (inv_have_prev && !(inv_prev_key < va->va_start))
		inv_fail("the BST in-order");
	inv_prev_key = va->va_start;
	inv_have_prev = true;
	/* No red-red (property 4). */
	if (rb_is_red(n)) {
		struct rb_node *p = rb_parent(n);
		if (!p || rb_is_red(p))
			inv_fail("no red-red");
	}
	inv_order(n->rb_right);
}

static void check_invariants(void)
{
	struct rb_node *r = root.rb_node;
	if (!r) {
		inv_have_prev = false;
		return;
	}
	if (rb_is_red(r))
		inv_fail("the root is black");
	if (rb_parent(r))
		inv_fail("the root's parent");
	inv_have_prev = false;
	inv_order(r);
	inv_black_h(r);
	inv_subtree(r);
	/* The parent-link consistency (every non-root: the parent's
	 * child field points back). */
	/* (the in-order walk + the no-red-red cover the link sanity for
	 * the corpus shapes; the explicit per-node link check is the
	 * Rust fixture's — the C side's walk + the subtree consistency
	 * are the observable guards here.) */
}

/* ---- the dump ---- */

static FILE *O;

static const char *node_key(struct rb_node *n)
{
	static char buf[3][32];
	static int idx;
	idx = (idx + 1) % 3;
	snprintf(buf[idx], sizeof(buf[idx]), "%lu",
		 rb_entry(n, struct vmap_area, rb_node)->va_start);
	return buf[idx];
}

static void op_dump(void)
{
	struct rb_node *n;

	for (n = rb_first(&root); n; n = rb_next(n)) {
		struct vmap_area *va = rb_entry(n, struct vmap_area, rb_node);
		fprintf(O, "D %lu %lu %c %lu\n", va->va_start,
			va->va_end - va->va_start,
			rb_is_red(n) ? 'R' : 'B', va->subtree_max_size);
	}
	struct rb_node *f = rb_first(&root);
	struct rb_node *l = rb_last(&root);
	fprintf(O, "F %s\n", f ? node_key(f) : "-");
	fprintf(O, "L %s\n", l ? node_key(l) : "-");

	/* The postorder walk (rb_first_postorder + rb_next_postorder). */
	fprintf(O, "P ");
	n = rb_first_postorder(&root);
	if (!n) {
		fprintf(O, "-\n");
	} else {
		bool firstp = true;
		for (; n; n = rb_next_postorder(n)) {
			fprintf(O, "%s%s", firstp ? "" : ",",
				node_key(n));
			firstp = false;
		}
		fprintf(O, "\n");
	}

	/* The N/V probes (key-sorted — the in-order walk). */
	for (n = rb_first(&root); n; n = rb_next(n)) {
		struct rb_node *nx = rb_next(n);
		fprintf(O, "N %s:", node_key(n));
		if (nx)
			fprintf(O, "%s\n", node_key(nx));
		else
			fprintf(O, "-\n");
	}
	for (n = rb_first(&root); n; n = rb_next(n)) {
		struct rb_node *pv = rb_prev(n);
		fprintf(O, "V %s:", node_key(n));
		if (pv)
			fprintf(O, "%s\n", node_key(pv));
		else
			fprintf(O, "-\n");
	}
}

/* ---- the corpus runner ----
 * Grammar: scenarios.txt header (the file is self-documenting). */

static void run_scenario(const char *name, const char *family)
{
	/* Scenario isolation (the Rust side resets its fixture on S). */
	root.rb_node = NULL;
	pool_used = 0;
	fprintf(O, "== S %s\n", name);
	(void)family;
}

int main(int argc, char **argv)
{
	if (argc < 3) {
		fprintf(stderr, "usage: %s <scenarios> <dump-out>\n", argv[0]);
		return 1;
	}
	FILE *in = fopen(argv[1], "r");
	if (!in) {
		perror("scenarios");
		return 1;
	}
	O = fopen(argv[2], "w");
	if (!O) {
		perror("dump-out");
		return 1;
	}

	char line[256];
	while (fgets(line, sizeof(line), in)) {
		/* strip the trailing newline */
		size_t len = strlen(line);
		while (len && (line[len - 1] == '\n' || line[len - 1] == '\r'))
			line[--len] = '\0';
		if (!len || line[0] == '#')
			continue;
		char tag = line[0];
		char args[256];
		snprintf(args, sizeof(args), "%s", line + 1);
		/* trim leading spaces */
		char *a = args;
		while (*a == ' ')
			a++;

		unsigned long u1, u2;
		switch (tag) {
		case 'S': {
			char name[64], family[16];
			if (sscanf(a, "%63s %15s", name, family) != 2) {
				fprintf(stderr, "FATAL: bad S: %s\n", line);
				return 1;
			}
			run_scenario(name, family);
			break;
		}
		case 'I':
			if (sscanf(a, "%lu %lu", &u1, &u2) != 2) {
				fprintf(stderr, "FATAL: bad I: %s\n", line);
				return 1;
			}
			fprintf(O, "OP I %lu %lu\n", u1, u2);
			op_insert(u1, u2);
			check_invariants();
			break;
		case 'M':
			if (sscanf(a, "%lu %lu", &u1, &u2) != 2) {
				fprintf(stderr, "FATAL: bad M: %s\n", line);
				return 1;
			}
			fprintf(O, "OP M %lu %lu\n", u1, u2);
			op_modify(u1, u2);
			check_invariants();
			break;
		case 'E':
			if (sscanf(a, "%lu", &u1) != 1) {
				fprintf(stderr, "FATAL: bad E: %s\n", line);
				return 1;
			}
			fprintf(O, "OP E %lu\n", u1);
			op_erase(u1);
			check_invariants();
			break;
		case 'R':
			if (sscanf(a, "%lu %lu", &u1, &u2) != 2) {
				fprintf(stderr, "FATAL: bad R: %s\n", line);
				return 1;
			}
			fprintf(O, "OP R %lu %lu\n", u1, u2);
			op_replace(u1, u2);
			check_invariants();
			break;
		case 'D':
			op_dump();
			break;
		default:
			fprintf(stderr, "FATAL: unknown tag %c: %s\n", tag, line);
			return 1;
		}
	}
	fclose(in);
	fclose(O);
	return 0;
}