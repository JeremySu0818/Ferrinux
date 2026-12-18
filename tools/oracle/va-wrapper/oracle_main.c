/* SPDX-License-Identifier: GPL-2.0-only */
/* M-B.20e va-wrapper oracle harness — 2026-12-17.
 *
 * Environment copies + the corpus runner for the vmap_area wrapper
 * family (find_va_links/__link_va/__unlink_va/__merge_or_add/
 * insert_vmap_area_augment/vmap_init_free_space) + the list inlines +
 * the rbtree core/augmented layer (the rbtree-aug generator's
 * fragment set). The FROZEN fragments (oracle_generated.c) are the
 * algorithmic core; everything here is a harness copy with citations
 * (design boundary, README.md).
 */

#include <limits.h> /* ULONG_MAX (vmap_init_free_space :5410 — the
 * kernel's include/linux/limits.h shape: ~0UL; glibc-equivalent). */
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- environment stubs (the kernel's shapes, host-equivalent) ---- */

#ifndef __always_inline
#define __always_inline inline
#endif
#define unlikely(x) (x)
#define likely(x) (x)
/* The kernel's WRITE_ONCE/READ_ONCE (compiler.h — the volatile typeof
 * cast shape; the rbtree-aug precedent). */
#define WRITE_ONCE(addr, val) (*(volatile __typeof__(val) *)&(addr)) = (val)
#define READ_ONCE(addr) (*(volatile __typeof__(addr) *)&(addr))
#define EXPORT_SYMBOL(sym)

/* container_of — include/linux/container_of.h:19-23 shape. */
#define container_of(ptr, type, member) \
	((type *)((char *)(ptr) - offsetof(type, member)))

/* The vmalloc.c environment (design §3 — the defconfig reductions):
 * - DEBUG_AUGMENT_PROPAGATE_CHECK = 0 (vmalloc.c:890 — the check paths
 *   compile-dead; augment_tree_propagate_from's #if :1411-1413).
 * - CONFIG_DEBUG_LIST unset → LIST_HARDENED unset → the list validity
 *   checks are the #else trivial variants (list.h:144-153 — `return
 *   true`; harness copies below — the fragments' uses pin the shape).
 * - The three WARN shapes of the fragments (each records its own
 *   counter — the C's control flow unchanged):
 *   WARN(1, ...) find_va_links :1234 → overlap; WARN_ON RB_EMPTY_NODE
 *   __unlink_va :1322 → unlink-empty; WARN_ON_ONCE(!free)
 *   vmap_init_free_space :5423/:5438 → zalloc (the harness's zalloc
 *   never fails — fail-loud overflow exit — so the counter stays 0;
 *   the Rust side has no counter (the fail-loud panic) — the dump's
 *   W line matches by construction, recorded).
 * - __init: empty. kmem_cache_zalloc/free: the pool model (the free
 *   stack LIFO — the Rust VmapAreaState's identical logic). */
#define DEBUG_AUGMENT_PROPAGATE_CHECK 0
#define __init
#define GFP_NOWAIT 0

static unsigned long warn_overlap_count;
static unsigned long warn_unlink_empty_count;
static unsigned long warn_zalloc_count;

#define WARN(cond, ...) ((void)(cond), warn_overlap_count++)
#define WARN_ON(cond) ((cond) ? (warn_unlink_empty_count++, 1) : 0)
#define WARN_ON_ONCE(cond) ((cond) ? (warn_zalloc_count++, 1) : 0)

/* ---- harness copies (before the generated include — the fragments
 * reference them). ---- */

/* struct list_head — include/linux/list.h:24-27 (next/prev). */
struct list_head {
	struct list_head *next, *prev;
};

/* struct rb_node/rb_root — include/linux/rbtree_types.h:5-12/:16-18. */
struct rb_node {
	unsigned long  __rb_parent_color;
	struct rb_node *rb_right;
	struct rb_node *rb_left;
} __attribute__((aligned(sizeof(long))));

struct rb_root {
	struct rb_node *rb_node;
};

/* struct rb_augment_callbacks — include/linux/rbtree_augmented.h:27-31. */
struct rb_augment_callbacks {
	void (*propagate)(struct rb_node *node, struct rb_node *stop);
	void (*copy)(struct rb_node *old, struct rb_node *new);
	void (*rotate)(struct rb_node *old, struct rb_node *new);
};

/* struct vmap_area — include/linux/vmalloc.h:71-89: va_start :72 /
 * va_end :73 / rb_node :75 / list :76 (the address-sorted list — the
 * FULL field this time; the M-B.20e list model) / the union's
 * subtree_max_size :85 (the free-tree member; the busy-tree union
 * member + flags :88 out of the slice — recorded). */
struct vmap_area {
	unsigned long va_start;
	unsigned long va_end;
	struct rb_node rb_node;
	struct list_head list;
	unsigned long subtree_max_size;
};

/* struct vm_struct — include/linux/vmalloc.h:52-59 subset: next :54
 * (the vmlist chain — :5420 `busy = busy->next`) / addr :58 (void * —
 * the C's (unsigned long) cast :5421) / size :59. */
struct vm_struct {
	struct vm_struct *next;
	void *addr;
	unsigned long size;
};

/* The list validity trivial variants — list.h:144-153 (the #else of
 * CONFIG_LIST_HARDENED — unset; design §3). */
static bool __list_add_valid(struct list_head *new, struct list_head *prev,
			     struct list_head *next)
{
	return true;
}
static bool __list_del_entry_valid(struct list_head *entry)
{
	return true;
}

/* ---- the corpus state ---- */

#define POOL_CAP 64
#define BUSY_CAP 16

static struct vmap_area pool[POOL_CAP];
static unsigned long pool_used;
static unsigned long free_stack[POOL_CAP];
static unsigned long free_len;
/* The linked bitmap — REBUILT from the tree after every op (the C's
 * flow guarantees the membership; the corpus discipline checks the
 * op preconditions against it). */
static bool linked[POOL_CAP];

static struct rb_root free_vmap_area_root;
static struct list_head free_vmap_area_list;

static struct vm_struct busy_pool[BUSY_CAP];
static unsigned long busy_used;
static struct vm_struct *vmlist; /* NULL = empty (the payload fact) */

/* kmem_cache_zalloc(vmap_area_cachep, GFP_NOWAIT) — the pool model
 * (the free stack first, then the bump; exhaustion = fail-loud). */
#define vmap_area_cachep ((void *)0)

static struct vmap_area *harness_zalloc(void)
{
	if (free_len > 0) {
		free_len--;
		return &pool[free_stack[free_len]];
	}
	if (pool_used >= POOL_CAP) {
		fprintf(stderr, "FATAL: pool overflow\n");
		exit(3);
	}
	return &pool[pool_used++];
}

static void harness_free(struct vmap_area *va)
{
	free_stack[free_len++] = va - pool;
}

#define kmem_cache_zalloc(c, g) harness_zalloc()
#define kmem_cache_free(c, va) harness_free(va)

/* ---- the frozen fragments (the algorithmic core) ----
 * The MAX instantiation (vmalloc.c:1086-1087) is a GENERATED
 * fragment (the generator's CALL mode — the wrapper fragments below
 * reference free_vmap_area_rb_augment_cb_*). */

#include "oracle_generated.c"

/* ---- the corpus ops ---- */

static void rebuild_linked(void)
{
	memset(linked, 0, sizeof(linked));
	for (struct rb_node *n = rb_first(&free_vmap_area_root); n; n = rb_next(n))
		linked[(unsigned long)(rb_entry(n, struct vmap_area, rb_node) - pool)] = true;
}

static struct vmap_area *pool_at(unsigned long id)
{
	if (id >= POOL_CAP) {
		fprintf(stderr, "FATAL: id %lu out of range\n", id);
		exit(3);
	}
	return &pool[id];
}

static void op_alloc(unsigned long start, unsigned long end)
{
	struct vmap_area *va = harness_zalloc();
	/* The kmem_cache_zalloc ZERO state (rb_node {0, NULL, NULL} +
	 * list {NULL, NULL} — the C's zeroed object; the Rust side's
	 * (0, 0) list mirror matches — the unlinked fields are never
	 * read (list_add/link_node overwrite before any read; the
	 * __unlink_va empty-guard targets linked nodes only — the
	 * divergence (the Rust clear_node's pc == addr(id) "empty" vs
	 * the C's pc == 0) is unobservable in the corpus, recorded). */
	va->rb_node.__rb_parent_color = 0;
	va->rb_node.rb_right = NULL;
	va->rb_node.rb_left = NULL;
	va->list.next = NULL;
	va->list.prev = NULL;
	va->va_start = start;
	va->va_end = end;
}

static void op_insert(unsigned long id)
{
	struct vmap_area *va = pool_at(id);
	if (linked[id]) {
		fprintf(stderr, "FATAL: I on a linked area (id %lu)\n", id);
		exit(3);
	}
	insert_vmap_area_augment(va, NULL, &free_vmap_area_root,
				 &free_vmap_area_list);
}

static void op_merge(unsigned long id)
{
	struct vmap_area *va = pool_at(id);
	if (linked[id]) {
		fprintf(stderr, "FATAL: M on a linked area (id %lu)\n", id);
		exit(3);
	}
	merge_or_add_vmap_area_augment(va, &free_vmap_area_root,
				       &free_vmap_area_list);
}

static void op_unlink(unsigned long id)
{
	struct vmap_area *va = pool_at(id);
	if (!linked[id]) {
		fprintf(stderr, "FATAL: U on an unlinked area (id %lu)\n", id);
		exit(3);
	}
	unlink_va_augment(va, &free_vmap_area_root);
}

static void op_busy(unsigned long addr, unsigned long size)
{
	if (busy_used >= BUSY_CAP) {
		fprintf(stderr, "FATAL: busy overflow\n");
		exit(3);
	}
	busy_pool[busy_used].addr = (void *)addr;
	busy_pool[busy_used].size = size;
	busy_used++;
}

static void op_free_space(void)
{
	/* The vmlist chain rebuild (the corpus input state → the C
	 * global the fragment walks). */
	for (unsigned long i = 0; i < busy_used; i++)
		busy_pool[i].next = (i + 1 < busy_used) ? &busy_pool[i + 1] : NULL;
	vmlist = busy_used ? &busy_pool[0] : NULL;
	vmap_init_free_space();
}

/* ---- the invariants (after EVERY op — both sides) ---- */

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

static unsigned long inv_prev_key;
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
	if (rb_is_red(n)) {
		struct rb_node *p = rb_parent(n);
		if (!p || rb_is_red(p))
			inv_fail("no red-red");
	}
	inv_order(n->rb_right);
}

/* The list ≡ tree in-order invariant (the address-sort consistency —
 * derived + recorded: the merge/unlink preserve both orders). */
static void inv_list_tree_agree(void)
{
	struct rb_node *tn = rb_first(&free_vmap_area_root);
	struct list_head *ln = free_vmap_area_list.next;
	while (tn && ln != &free_vmap_area_list) {
		struct vmap_area *tva = rb_entry(tn, struct vmap_area, rb_node);
		struct vmap_area *lva = list_entry(ln, struct vmap_area, list);
		if (tva->va_start != lva->va_start)
			inv_fail("the list ≡ tree in-order");
		tn = rb_next(tn);
		ln = ln->next;
	}
	if (tn || ln != &free_vmap_area_list)
		inv_fail("the list/tree length mismatch");
}

static void check_invariants(void)
{
	struct rb_node *r = free_vmap_area_root.rb_node;
	if (r) {
		if (rb_is_red(r))
			inv_fail("the root is black");
		if (rb_parent(r))
			inv_fail("the root's parent");
		inv_have_prev = false;
		inv_order(r);
		inv_black_h(r);
		inv_subtree(r);
	}
	inv_list_tree_agree();
}

/* ---- the dump ---- */

static FILE *O;

static void op_dump(void)
{
	struct rb_node *n;
	for (n = rb_first(&free_vmap_area_root); n; n = rb_next(n)) {
		struct vmap_area *va = rb_entry(n, struct vmap_area, rb_node);
		fprintf(O, "D %lu %lu %lu %lu %c %lu\n",
			(unsigned long)(va - pool), va->va_start, va->va_end,
			va->va_end - va->va_start,
			rb_is_red(n) ? 'R' : 'B', va->subtree_max_size);
	}
	fprintf(O, "L ");
	struct list_head *ln = free_vmap_area_list.next;
	if (ln == &free_vmap_area_list) {
		fprintf(O, "-\n");
	} else {
		bool first = true;
		for (; ln != &free_vmap_area_list; ln = ln->next) {
			struct vmap_area *va = list_entry(ln, struct vmap_area, list);
			fprintf(O, "%s%lu", first ? "" : ",",
				(unsigned long)(va - pool));
			first = false;
		}
		fprintf(O, "\n");
	}
	fprintf(O, "W %lu %lu %lu\n", warn_overlap_count,
		warn_unlink_empty_count, warn_zalloc_count);
	fprintf(O, "V ");
	if (!busy_used) {
		fprintf(O, "-\n");
	} else {
		/* The corpus input state (busy_pool — the vmlist chain
		 * the F fragment walks is rebuilt at F; the dump emits
		 * the input order directly, matching the Rust side). */
		bool first = true;
		for (unsigned long i = 0; i < busy_used; i++) {
			fprintf(O, "%s%lu:%lu", first ? "" : ",", i,
				busy_pool[i].size);
			first = false;
		}
		fprintf(O, "\n");
	}
}

/* ---- the corpus runner ---- */

int main(int argc, char **argv)
{
	if (argc < 3) {
		fprintf(stderr, "usage: %s <scenarios> <dump-out>\n", argv[0]);
		return 1;
	}
	FILE *in = fopen(argv[1], "r");
	if (!in) { perror("scenarios"); return 1; }
	O = fopen(argv[2], "w");
	if (!O) { perror("dump-out"); return 1; }

	/* The initial state: the free list INIT_LIST_HEAD'd (the
	 * vmap_init flow — vmalloc.c:5560s); the root NULL (RB_ROOT). */
	INIT_LIST_HEAD(&free_vmap_area_list);
	free_vmap_area_root.rb_node = NULL;

	char line[256];
	while (fgets(line, sizeof(line), in)) {
		size_t len = strlen(line);
		while (len && (line[len - 1] == '\n' || line[len - 1] == '\r'))
			line[--len] = '\0';
		if (!len || line[0] == '#')
			continue;
		char tag = line[0];
		char args[256];
		snprintf(args, sizeof(args), "%s", line + 1);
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
			/* Scenario isolation (the Rust side resets its
			 * fixture on S — the rbtree-aug precedent). */
			pool_used = 0;
			free_len = 0;
			busy_used = 0;
			vmlist = NULL;
			memset(linked, 0, sizeof(linked));
			warn_overlap_count = 0;
			warn_unlink_empty_count = 0;
			warn_zalloc_count = 0;
			INIT_LIST_HEAD(&free_vmap_area_list);
			free_vmap_area_root.rb_node = NULL;
			fprintf(O, "== S %s\n", name);
			break;
		}
		case 'A':
			if (sscanf(a, "%lu %lu", &u1, &u2) != 2) {
				fprintf(stderr, "FATAL: bad A: %s\n", line);
				return 1;
			}
			fprintf(O, "OP A %lu %lu\n", u1, u2);
			op_alloc(u1, u2);
			check_invariants();
			break;
		case 'I':
			if (sscanf(a, "%lu", &u1) != 1) {
				fprintf(stderr, "FATAL: bad I: %s\n", line);
				return 1;
			}
			fprintf(O, "OP I %lu\n", u1);
			op_insert(u1);
			rebuild_linked();
			check_invariants();
			break;
		case 'M':
			if (sscanf(a, "%lu", &u1) != 1) {
				fprintf(stderr, "FATAL: bad M: %s\n", line);
				return 1;
			}
			fprintf(O, "OP M %lu\n", u1);
			op_merge(u1);
			rebuild_linked();
			check_invariants();
			break;
		case 'U':
			if (sscanf(a, "%lu", &u1) != 1) {
				fprintf(stderr, "FATAL: bad U: %s\n", line);
				return 1;
			}
			fprintf(O, "OP U %lu\n", u1);
			op_unlink(u1);
			rebuild_linked();
			check_invariants();
			break;
		case 'B':
			if (sscanf(a, "%lu %lu", &u1, &u2) != 2) {
				fprintf(stderr, "FATAL: bad B: %s\n", line);
				return 1;
			}
			fprintf(O, "OP B %lu %lu\n", u1, u2);
			op_busy(u1, u2);
			break;
		case 'F':
			fprintf(O, "OP F\n");
			op_free_space();
			rebuild_linked();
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