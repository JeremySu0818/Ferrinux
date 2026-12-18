/* SPDX-License-Identifier: GPL-2.0-only */
/* M-B.7c initrd-relocate oracle harness — runs the SHARED scenario
 * corpus (scenarios.txt) through the UNMODIFIED frozen-baseline
 * fragments (oracle_generated.c, produced by generate_oracle.py from
 * /home/jeremy/ferrinux-ref/linux: the reserve_initrd/relocate_initrd/
 * get_ramdisk_* flow from arch/x86/kernel/setup.c, pfn_range_is_mapped
 * from arch/x86/mm/init.c, and the memblock region/allocation core from
 * mm/memblock.c + include/linux/memblock.h inlines), and emits the
 * canonical dump that rust/mm/memblock/tests/initrd_oracle_dump.rs must
 * match byte-for-byte (run.sh diffs them).
 *
 * TEST-ONLY tooling: the kernel environment below (stubs + harness
 * copies with citations) replaces the kernel build environment; nothing
 * here is linked into the Ferrinux kernel (AGENTS.md: kernel logic in
 * Rust; C here is the differential oracle).
 *
 * DESIGN BOUNDARY (design note docs/design/x86-memory-slice.md §3.6):
 *  - decision 1: pfn_mapped[] is DERIVED by the harness from the
 *    scenario's memory regions (the slice model: the direct map covers
 *    the RAM regions; entry = [base>>PAGE_SHIFT, end>>PAGE_SHIFT) per
 *    init.c:552's add_pfn_range_mapped convention).
 *  - decision 2: max_pfn_mapped is DERIVED the same way (init.c:510
 *    code-authoritative max = the end-pfn of the highest region).
 *  - decision 4: copy_from_early_mem is modeled SUCCESS (the slice does
 *    not manage memory contents; mm/early_ioremap.c:263-283 mechanism
 *    recorded; its -ENOMEM panic is unreachable in the model).
 *  - decision 5: panic() has NO console/panic infrastructure in the
 *    slice. The canonical dump record = the formatted panic MESSAGE
 *    (fmt + args, trailing newline stripped) — the "Kernel panic - not
 *    syncing:" wrapper and the payload's FERRINUX-PANIC-MODEL marker
 *    text are NOT compared (recorded deviation; trigger: panic/console
 *    unit). The DECISION (which panic fired, with which arguments) IS
 *    compared.
 *  - The memblock lists' UNION coverage is what the dump compares
 *    (interval-merged on the C side; the Rust RegionList is already
 *    minimal-union): the baseline's flag-sensitive merge grouping
 *    (memblock.c:547-550 refuses to merge differing flags/nodes) is an
 *    internal artifact — every observable of this flow (page counts,
 *    printed lines, allocation addresses) is grouping-invariant
 *    (rust/mm/memblock/src/region.rs doc; the slice collapses flags,
 *    recorded). Union coverage is the flag-invariant canonical form.
 *
 * Corpus discipline: the region lists stay FAR below INIT_MEMBLOCK_
 * REGIONS=128 (memblock.c:32) — memblock_double_array is a LOUD-ABORT
 * stub (reaching it = discipline violated; e820-oracle precedent).
 * WARN_ON/BUG_ON firing = list corruption = harness/corpus bug -> loud
 * abort. The nid values follow the frozen wrappers: memblock_add ->
 * MAX_NUMNODES (memblock.c:758), memblock_reserve/_kern -> NUMA_NO_NODE
 * (memblock.h:135-143).
 *
 * Harness flow per scenario (mirrors the baseline ordering, design
 * §3.5/§3.6): reset -> boot_params fields from L/I/X/P lines -> R lines
 * via memblock_reserve -> early_reserve_initrd() (setup.c:821, after the
 * 64K-low reservation at :819 — the corpus R lines carry it) -> M lines
 * via memblock_add (the ingestion RESULTS; the e820 ingestion itself is
 * the M-B.5a oracle's scope) -> derive pfn_mapped[]/max_pfn_mapped
 * (decisions 1-2) -> reserve_initrd() (setup.c:1185) -> dump.
 */

#include <errno.h>
#include <limits.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>

/* ------------------------------------------------------------------ */
/* Kernel-environment stubs (test-only).                               */
/* ------------------------------------------------------------------ */

#define __init
#define __initdata
#define __init_memblock
#define __initdata_memblock
#define __refdata
/* glibc's sys/cdefs.h defines __always_inline (pulled in via errno.h);
 * the kernel's (include/linux/compiler_attributes.h) is semantically
 * identical for the fragments' uses — undef+redefine keeps the harness
 * self-contained. */
#undef __always_inline
#define __always_inline inline __attribute__((always_inline))

#define likely(x)   (x)
#define unlikely(x) (x)

#define ARRAY_SIZE(arr) (sizeof(arr) / sizeof((arr)[0]))

/* BUG_ON / WARN_ON: firing = list corruption = harness/corpus bug ->
 * loud abort (e820-oracle precedent: the scenarios must never fire
 * them). */
#define BUG_ON(x)                                                          \
	do {                                                                \
		if (unlikely(x)) {                                           \
			fprintf(stderr, "ORACLE BUG_ON fired: %s\n", #x);    \
			abort();                                             \
		}                                                            \
	} while (0)

/* WARN_ON: firing = list corruption = harness/corpus bug -> loud abort
 * (e820-oracle precedent: the scenarios must never fire them). Returns
 * int like the kernel's WARN_ON (the fragments use it in conditions);
 * the return is only ever 0 (firing aborts). */
static int warn_or_die(int cond, const char *what)
{
	if (cond) {
		fprintf(stderr, "ORACLE WARN fired: %s\n", what);
		abort();
	}
	return 0;
}
#define WARN_ON(x) warn_or_die((int)(x), #x)
#define WARN_ON_ONCE(x) WARN_ON(x)

/* The !align branch's stack dump (memblock.c:1581) — unreachable from
 * relocate_initrd (passes PAGE_SIZE, setup.c:328); recorded. */
static void dump_stack(void) { }

/* memblock_dbg (memblock.c:163-167): gated by memblock_debug (default
 * 0, :169) — no-op. */
#define memblock_dbg(fmt, ...) do { } while (0)

/* pr_warn_ratelimited: the MIRROR-retry path is dead for this call
 * shape (flags == MEMBLOCK_NONE, memblock.c:1598-1603). */
#define pr_warn_ratelimited(fmt, ...) do { } while (0)

/* ------------------------------------------------------------------ */
/* Types / constants — harness copies with citations.                  */
/* ------------------------------------------------------------------ */

/* phys_addr_t = u64: include/linux/types.h:169-173 under
 * CONFIG_PHYS_ADDR_T_64BIT=y (reference defconfig
 * /home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config). */
typedef uint64_t phys_addr_t;
typedef phys_addr_t resource_size_t;	/* types.h:180 */

/* u64: the kernel's typedef __u64 u64 (include/linux/types.h; __u64 =
 * unsigned long long via asm-generic/int-ll64.h) — host uint64_t is
 * width/signedness-equivalent on LP64. */
typedef uint64_t u64;
/* u32: typedef __u32 u32 (types.h; unsigned int via int-ll64.h). */
typedef uint32_t u32;

/* GFP_NOWAIT: the name from include/linux/gfp.h — the VALUE is irrelevant
 * (the kzalloc_node fallback branch is dead: slab_is_available() == 0 and
 * the harness stub loud-aborts if reached). */
#define GFP_NOWAIT 0

#define PHYS_ADDR_MAX	(~(phys_addr_t)0)	/* include/linux/limits.h:11 */

#define NUMA_NO_NODE	(-1)		/* include/linux/nodemask_types.h:15 */
#define NODES_SHIFT	6			/* reference defconfig CONFIG_NODES_SHIFT=6 */
#define MAX_NUMNODES	(1 << NODES_SHIFT)	/* nodemask_types.h:13 */

#define PAGE_SHIFT	12			/* x86_64 (arch/x86: PAGE_SHIFT) */
#define PAGE_SIZE	(1UL << PAGE_SHIFT)
#define PFN_DOWN(x)	((x) >> PAGE_SHIFT)	/* include/linux/pfn.h:11-12 */
#define PFN_PHYS(x)	((phys_addr_t)(x) << PAGE_SHIFT)

/* ALIGN chain: include/vdso/align.h:8 (ALIGN = __ALIGN_KERNEL) +
 * include/uapi/linux/const.h:48-49 (__ALIGN_KERNEL / __ALIGN_KERNEL_MASK);
 * PAGE_ALIGN = ALIGN(x, PAGE_SIZE) (include/linux/mm.h:225). */
#define __ALIGN_KERNEL(x, a)		__ALIGN_KERNEL_MASK(x, (__typeof__(x))(a) - 1)
#define __ALIGN_KERNEL_MASK(x, mask)	(((x) + (mask)) & ~(mask))
#define ALIGN(x, a)			__ALIGN_KERNEL(x, a)
#define PAGE_ALIGN(x)			ALIGN(x, PAGE_SIZE)

/* round_up/round_down/__round_mask: include/linux/math.h:15,25,35
 * (power-of-2 multiples). */
#define __round_mask(x, y) ((__typeof__(x))((y)-1))
#define round_up(x, y) ((((x)-1) | __round_mask(x, y))+1)
#define round_down(x, y) ((x) & ~__round_mask(x, y))

/* max/min/max_t/clamp: include/linux/minmax.h semantics (the kernel's
 * type-checked __careful_cmp collapses to the ternary for the slice's
 * homogeneous u64/int uses; clamp = min(max(val, lo), hi), minmax.h:206). */
#define max(a, b) ((a) > (b) ? (a) : (b))
#define min(a, b) ((a) < (b) ? (a) : (b))
#define max_t(type, a, b) max((type)(a), (type)(b))
#define clamp(val, lo, hi) ((val) < (lo) ? (lo) : ((val) > (hi) ? (hi) : (val)))

/* SMP_CACHE_BYTES: the !align fallback (memblock.c:1584) = L1_CACHE_BYTES
 * (include/vdso/cache.h:8) = 1 << CONFIG_X86_L1_CACHE_SHIFT; reference
 * defconfig CONFIG_X86_L1_CACHE_SHIFT=6 -> 64. */
#define SMP_CACHE_BYTES 64

/* PAGE_OFFSET: arch/x86/include/asm/page_types.h:27
 * ((unsigned long)__PAGE_OFFSET); __PAGE_OFFSET = page_offset_base under
 * CONFIG_RANDOMIZE_MEMORY=y (reference config) / __PAGE_OFFSET_BASE_L4
 * 0xffff888000000000 otherwise (page_64_types.h:42-44). The runtime
 * value is a KASLR variable — NOT observable in this slice (initrd_start/
 * end are virtual; the dump carries physical addresses + printed lines
 * only). Recorded constant = the L4 base. */
#define PAGE_OFFSET ((unsigned long)0xffff888000000000UL)

#define CONFIG_NUMA 1			/* reference defconfig CONFIG_NUMA=y */
/* CONFIG_ARCH_KEEP_MEMBLOCK not set (reference defconfig) -> IS_ENABLED
 * collapses to 0 (memblock.c:998 phys_free branch). */
#define IS_ENABLED(x) 0

/* kho_scratch_only: memblock.c:117-121 — CONFIG_MEMBLOCK_KHO_SCRATCH
 * not set (reference defconfig) -> the false macro. */
#define kho_scratch_only false

/* ------------------------------------------------------------------ */
/* Structs / enums — harness copies with citations.                    */
/* ------------------------------------------------------------------ */

/* enum memblock_flags — include/linux/memblock.h:56-66. */
enum memblock_flags {
	MEMBLOCK_NONE		= 0x0,
	MEMBLOCK_HOTPLUG	= 0x1,
	MEMBLOCK_MIRROR		= 0x2,
	MEMBLOCK_NOMAP		= 0x4,
	MEMBLOCK_DRIVER_MANAGED = 0x8,
	MEMBLOCK_RSRV_NOINIT	= 0x10,
	MEMBLOCK_RSRV_KERN	= 0x20,
	MEMBLOCK_KHO_SCRATCH	= 0x40,
	MEMBLOCK_RSRV_HUGETLB	= 0x80,
};

/* struct memblock_region — memblock.h:75-82 (CONFIG_NUMA=y: nid present). */
struct memblock_region {
	phys_addr_t base;
	phys_addr_t size;
	enum memblock_flags flags;
	int nid;
};

/* struct memblock_type — memblock.h:92-98. */
struct memblock_type {
	unsigned long cnt;
	unsigned long max;
	phys_addr_t total_size;
	struct memblock_region *regions;
	char *name;
};

/* struct memblock — memblock.h:106-112. */
struct memblock {
	bool bottom_up;
	phys_addr_t current_limit;
	struct memblock_type memory;
	struct memblock_type reserved;
};

/* MEMBLOCK_ALLOC_* sentinels — memblock.h:387,388,393. */
#define MEMBLOCK_ALLOC_ANYWHERE		(~(phys_addr_t)0)
#define MEMBLOCK_ALLOC_ACCESSIBLE	0
#define MEMBLOCK_ALLOC_NOLEAKTRACE	1

/* struct range — include/linux/range.h:6-9. */
struct range {
	u64   start;
	u64   end;
};

/* for_each macros — memblock.c:158-161 (for_each_memblock_type),
 * memblock.h:214-220 (__for_each_mem_range), :222-241
 * (__for_each_mem_range_rev — note the initial i = ULLONG_MAX), :357-360
 * (for_each_free_mem_range_reverse). */
#define for_each_memblock_type(i, memblock_type, rgn)			\
	for (i = 0, rgn = &memblock_type->regions[0];			\
	     i < memblock_type->cnt;					\
	     i++, rgn = &memblock_type->regions[i])

#define __for_each_mem_range(i, type_a, type_b, nid, flags,		\
			   p_start, p_end, p_nid)			\
	for (i = 0, __next_mem_range(&i, nid, flags, type_a, type_b,	\
				     p_start, p_end, p_nid);		\
	     i != (u64)ULLONG_MAX;					\
	     __next_mem_range(&i, nid, flags, type_a, type_b,		\
			      p_start, p_end, p_nid))

#define __for_each_mem_range_rev(i, type_a, type_b, nid, flags,		\
				 p_start, p_end, p_nid)			\
	for (i = (u64)ULLONG_MAX,					\
		     __next_mem_range_rev(&i, nid, flags, type_a, type_b, \
					  p_start, p_end, p_nid);	\
	     i != (u64)ULLONG_MAX;					\
	     __next_mem_range_rev(&i, nid, flags, type_a, type_b,	\
				  p_start, p_end, p_nid))

#define for_each_free_mem_range_reverse(i, nid, flags, p_start, p_end,	\
				       p_nid)			\
	__for_each_mem_range_rev(i, &memblock.memory, &memblock.reserved, \
				 nid, flags, p_start, p_end, p_nid)

/* __memblock_reserve declaration — include/linux/memblock.h:132-133 (the
 * definition is an extracted fragment, ordered AFTER the memblock_reserve
 * inline that calls it; C requires the declaration before use). */
int __memblock_reserve(phys_addr_t base, phys_addr_t size, int nid,
		       enum memblock_flags flags);

/* __memblock_find_range_bottom_up: the REAL fragment is memblock.c:234-251
 * — NOT extracted because the branch is DEAD in the kernel proper
 * (memblock.bottom_up == false, memblock.c:138 sole writer; design §3.6),
 * yet memblock_find_in_range_node (:322-324) compiles the call. LOUD-ABORT
 * stub: reaching it = the bottom-up fact was violated = harness/corpus
 * bug. */
static phys_addr_t __init_memblock __memblock_find_range_bottom_up(
				phys_addr_t start, phys_addr_t end,
				phys_addr_t size, phys_addr_t align, int nid,
				enum memblock_flags flags)
{
	(void)start; (void)end; (void)size; (void)align; (void)nid;
	(void)flags;
	fprintf(stderr,
		"ORACLE: __memblock_find_range_bottom_up reached — memblock.bottom_up must stay false (memblock.c:138)\n");
	abort();
}

/* ------------------------------------------------------------------ */
/* Globals — harness instances with citations.                         */
/* ------------------------------------------------------------------ */

/* The memblock instance: frozen initializer memblock.c:129-140 —
 * bottom_up = false (THE kernel-proper fact, design §3.6),
 * current_limit = MEMBLOCK_ALLOC_ANYWHERE; init arrays INIT_MEMBLOCK_
 * REGIONS = 128 (memblock.c:32,35-40). The baseline's arrays grow via
 * memblock_double_array (:429+, loud-abort stub below — headroom
 * discipline). */
#define INIT_MEMBLOCK_REGIONS 128
static struct memblock_region memblock_memory_init_regions[INIT_MEMBLOCK_REGIONS];
static struct memblock_region memblock_reserved_init_regions[INIT_MEMBLOCK_REGIONS];
struct memblock memblock = {
	.memory.regions		= memblock_memory_init_regions,
	.memory.max		= INIT_MEMBLOCK_REGIONS,
	.memory.name		= "memory",

	.reserved.regions	= memblock_reserved_init_regions,
	.reserved.max		= INIT_MEMBLOCK_REGIONS,
	.reserved.name		= "reserved",

	.bottom_up		= false,
	.current_limit		= MEMBLOCK_ALLOC_ANYWHERE,
};

/* memblock_memory pointer — memblock.c:156 (should_skip_region :1214). */
static struct memblock_type *memblock_memory = &memblock.memory;

/* system_has_some_mirror — memblock.c:170 (default false; nothing in
 * the slice's flow sets it; choose_memblock_flags :180-187). */
static bool system_has_some_mirror;

/* memblock_double_array — LOUD-ABORT stub (headroom discipline; the
 * corpus never approaches the 128-region bound; reaching this = corpus
 * bug, e820-oracle precedent). */
static int memblock_double_array(struct memblock_type *type,
				 phys_addr_t new_area_start,
				 phys_addr_t new_area_size)
{
	(void)type; (void)new_area_start; (void)new_area_size;
	fprintf(stderr,
		"ORACLE: memblock_double_array reached — headroom discipline violated\n");
	abort();
}

/* pfn_mapped[] / nr_pfn_mapped — init.c:501-502; E820_MAX_ENTRIES =
 * E820_MAX_ENTRIES_ZEROPAGE(128, uapi/asm/bootparam.h:108) +
 * 3*MAX_NUMNODES(64) = 320 (e820/types.h:80). The harness DERIVES the
 * entries from the scenario's memory regions (decision 1). */
#define E820_MAX_ENTRIES	(128 + 3 * MAX_NUMNODES)
struct range pfn_mapped[E820_MAX_ENTRIES];
int nr_pfn_mapped;

/* max_pfn_mapped — setup.c:71 (definition); init.c:510 (writer). The
 * harness DERIVES it (decision 2). */
unsigned long max_pfn_mapped;

/* initrd_start / initrd_end — init/do_mounts_initrd.c:9. */
unsigned long initrd_start, initrd_end;

/* phys_initrd_start/size — init/do_mounts_initrd.c:13-14 (the
 * get_ramdisk_* fallback, setup.c:300-303/312-315). */
phys_addr_t phys_initrd_start;
phys_addr_t phys_initrd_size;

/* boot_params fake — minimal field set. The real struct boot_params
 * (uapi/asm/bootparam.h) is 4KB+; the fragments touch exactly these
 * five fields (setup.c:296-317 get_ramdisk_*, :356-358/:370-372 guards).
 * Names/types cited; offsets are irrelevant in the harness (values set
 * by name). Field names verified against the frozen bootparam.h. */
struct fake_boot_params {
	struct {
		uint8_t  type_of_loader;	/* hdr +0x1f (zeropage 0x210) */
		uint32_t ramdisk_image;	/* hdr +0x27 (zeropage 0x218) */
		uint32_t ramdisk_size;	/* hdr +0x2b (zeropage 0x21c) */
	} hdr;
	uint32_t ext_ramdisk_image;	/* zeropage 0xc0 */
	uint32_t ext_ramdisk_size;	/* zeropage 0xc4 */
} boot_params;

/* ------------------------------------------------------------------ */
/* Observable-output capture: printk / panic / copy_from_early_mem.    */
/* ------------------------------------------------------------------ */

/* printk capture: the KERN_* level prefix ("_<6>") is stripped by the
 * console/loglevel machinery — the golden captures prove the observable
 * form (tests/golden/reference-defconfig-boot.log line 36:
 * "RAMDISK: [mem ...]" without a level prefix). Trailing newlines are
 * stripped for the line-based dump records. */
#define KERN_INFO "<6>"
static char print_buf[1 << 16];
static size_t print_len;

static void printk_capture_reset(void)
{
	print_len = 0;
	print_buf[0] = '\0';
}

static void printk_emit(const char *fmt, ...)
{
	va_list ap;
	const char *p = fmt;

	if (p[0] == '<') {	/* strip the leading "<N>" level prefix */
		const char *q = strchr(p, '>');
		if (q)
			p = q + 1;
	}
	va_start(ap, fmt);
	int n = vsnprintf(print_buf + print_len, sizeof(print_buf) - print_len,
			  p, ap);
	va_end(ap);
	if (n < 0 || (size_t)n >= sizeof(print_buf) - print_len) {
		fprintf(stderr, "ORACLE: printk capture overflow\n");
		abort();
	}
	print_len += (size_t)n;
}
#define printk(...) printk_emit(__VA_ARGS__)

/* panic: canonical record = the formatted MESSAGE (fmt + args) with the
 * trailing newline stripped; the "Kernel panic - not syncing:" wrapper
 * is NOT modeled (design §3.6 decision 5 — the slice has no
 * panic/console infrastructure; trigger: panic/console unit). The
 * scenario ends after the dump (panic does not return). */
static jmp_buf panic_jmp;
static int panic_fired;
static char panic_msg[512];

static void panic_capture_reset(void)
{
	panic_fired = 0;
	panic_msg[0] = '\0';
}

static void panic_emit(const char *fmt, ...) __attribute__((noreturn, format(printf, 1, 2)));

static void panic_emit(const char *fmt, ...)
{
	va_list ap;

	va_start(ap, fmt);
	vsnprintf(panic_msg, sizeof(panic_msg), fmt, ap);
	va_end(ap);
	size_t n = strlen(panic_msg);
	while (n && panic_msg[n - 1] == '\n')
		panic_msg[--n] = '\0';
	panic_fired = 1;
	longjmp(panic_jmp, 1);
}
#define panic(...) panic_emit(__VA_ARGS__)

/* copy_from_early_mem — modeled SUCCESS (decision 4; the mechanism
 * mm/early_ioremap.c:263-283 + its -ENOMEM panic setup.c:340-341 are
 * recorded, unreachable in the model). */
static int copy_from_early_mem(void *dest, phys_addr_t src, unsigned long size)
{
	(void)dest; (void)src; (void)size;
	return 0;
}

/* ------------------------------------------------------------------ */
/* Dead-path / config stubs.                                           */
/* ------------------------------------------------------------------ */

/* slab_is_available: early boot — the kzalloc_node fallback
 * (memblock.c:1572-1576) and the post-buddy __free_reserved_area branch
 * (memblock.c:1001-1002) are unreachable; both loud-abort if reached. */
static int slab_is_available(void) { return 0; }

static void *kzalloc_node(size_t size, int flags, int nid)
{
	(void)size; (void)flags; (void)nid;
	fprintf(stderr, "ORACLE: kzalloc_node reached (slab_is_available must be 0)\n");
	abort();
}

static phys_addr_t virt_to_phys(const void *v)
{
	(void)v;
	fprintf(stderr, "ORACLE: virt_to_phys reached (kzalloc fallback must be dead)\n");
	abort();
}

static void __free_reserved_area(phys_addr_t start, phys_addr_t end, int page)
{
	(void)start; (void)end; (void)page;
	fprintf(stderr, "ORACLE: __free_reserved_area reached (post-buddy branch must be dead)\n");
	abort();
}

/* kmemleak: off in the slice's flow (memblock_prep_allocation :1508-1532
 * kmemleak trace + phys_free :996 free-part) — no-ops. */
static void kmemleak_alloc_phys(phys_addr_t p, size_t size, int min_count)
{
	(void)p; (void)size; (void)min_count;
}
static void kmemleak_free_part_phys(phys_addr_t p, size_t size)
{
	(void)p; (void)size;
}

/* accept_memory: no-op without SEV/TDX (include/linux/mm.h:5452-5458
 * stub; x86 SEV hook; QEMU qemu64 harness; design §3.6 decision 3 —
 * trigger: SEV unit). */
static void accept_memory(phys_addr_t start, unsigned long size)
{
	(void)start; (void)size;
}

/* movable_node_is_enabled: memory_hotplug.h:213-216 (!CONFIG_MEMORY_
 * HOTPLUG — reference defconfig "is not set") -> false. */
static bool movable_node_is_enabled(void) { return false; }

/* numa_valid_node: include/linux/numa.h:10-13. */
static bool numa_valid_node(int nid)
{
	return nid >= 0 && nid < MAX_NUMNODES;
}

/* ------------------------------------------------------------------ */
/* The frozen fragments (GENERATED — unmodified).                      */
/* ------------------------------------------------------------------ */

#include "oracle_generated.c"

/* ------------------------------------------------------------------ */
/* Scenario parsing + runner + dump.                                   */
/* ------------------------------------------------------------------ */

/* Grammar (shared with the Rust side — scenarios.txt header):
 *   S <name> initrd     scenario start (kind: initrd)
 *   L <type_of_loader>  loader byte (default 0xB0 = QEMU's — rust/
 *                       boot-x86_64/setup.S:35 "type_of_loader=0xB0
 *                       (QEMU)"; the golden boots pass the guard with it)
 *   M <addr> <size>     memory region via memblock_add (applied in
 *                       corpus order AFTER early_reserve_initrd)
 *   R <addr> <size>     reserved region via memblock_reserve (applied
 *                       in corpus order BEFORE early_reserve_initrd —
 *                       the baseline's 64K-low :819 precedes :821)
 *   I <image> <size>    hdr.ramdisk_image/size (default 0 0)
 *   X <ext_image> <ext_size>  ext_ramdisk_image/size (default 0 0)
 *   P <phys_start> <phys_size> phys_initrd fallback (default 0 0)
 * Addresses/sizes: hex 0x... or decimal.
 *
 * Dump records (canonical, decimal):
 *   S <name>
 *   L <printk message verbatim, trailing newline stripped, in order>
 *   P <canonical panic message>          (only if panic fired)
 *   MEM <total_size>                     (memory list, baseline-tracked)
 *   MEMREG <base> <size>                 (memory UNION interval, ascending)
 *   RSV <total_size>                     (reserved list, baseline-tracked)
 *   RSVREG <base> <size>                 (reserved UNION interval, ascending)
 */

struct scenario {
	char name[128];
	unsigned long loader;		/* default 0xB0 */
	uint64_t ram_lines[64][2];	/* R lines (addr, size) */
	int nr_lines;
	uint64_t mem_lines[64][2];	/* M lines */
	int nm_lines;
	uint64_t image, size;		/* I */
	uint64_t ext_image, ext_size;	/* X */
	uint64_t phys_start, phys_size;	/* P */
};

static uint64_t parse_num(const char *s)
{
	if (s[0] == '0' && (s[1] == 'x' || s[1] == 'X'))
		return strtoull(s, NULL, 16);
	return strtoull(s, NULL, 10);
}

static void scenario_reset(struct scenario *sc)
{
	memset(sc, 0, sizeof(*sc));
	sc->loader = 0xB0;
}

/* One scenario run. Returns 0 on success; the dump goes to `out`. */
static int run_scenario(struct scenario *sc, FILE *out)
{
	int i;

	/* --- reset (mirror the baseline's empty-list state: add_range's
	 * empty special case keys on regions[0].size == 0, memblock.c:626) */
	memset(memblock_memory_init_regions, 0, sizeof(memblock_memory_init_regions));
	memset(memblock_reserved_init_regions, 0, sizeof(memblock_reserved_init_regions));
	memblock.memory.cnt = 0;
	memblock.memory.total_size = 0;
	memblock.reserved.cnt = 0;
	memblock.reserved.total_size = 0;
	memset(&boot_params, 0, sizeof(boot_params));
	boot_params.hdr.type_of_loader = (uint8_t)sc->loader;
	boot_params.hdr.ramdisk_image = (uint32_t)sc->image;
	boot_params.hdr.ramdisk_size = (uint32_t)sc->size;
	boot_params.ext_ramdisk_image = (uint32_t)sc->ext_image;
	boot_params.ext_ramdisk_size = (uint32_t)sc->ext_size;
	phys_initrd_start = sc->phys_start;
	phys_initrd_size = sc->phys_size;
	nr_pfn_mapped = 0;
	max_pfn_mapped = 0;
	initrd_start = initrd_end = 0;
	printk_capture_reset();
	panic_capture_reset();

	fprintf(out, "S %s\n", sc->name);
	fflush(out);

	if (setjmp(panic_jmp) == 0) {
		/* R lines: memblock_reserve (flags 0, nid NUMA_NO_NODE —
		 * memblock.h:135-138). */
		for (i = 0; i < sc->nr_lines; i++) {
			int r = memblock_reserve(sc->ram_lines[i][0],
						sc->ram_lines[i][1]);
			if (r) {
				fprintf(stderr, "ORACLE: memblock_reserve failed (%d)\n", r);
				abort();
			}
		}
		/* early_reserve_initrd (setup.c:821, inside early_reserve_
		 * memory :972 — after the 64K-low at :819). */
		early_reserve_initrd();
		/* M lines: memblock_add (memblock.c:751-759 — nid
		 * MAX_NUMNODES, flags 0). The corpus M lines are the
		 * e820 ingestion RESULTS (post-trim geometry; the ingestion
		 * itself is the M-B.5a oracle's scope). */
		for (i = 0; i < sc->nm_lines; i++) {
			int r = memblock_add(sc->mem_lines[i][0],
					     sc->mem_lines[i][1]);
			if (r) {
				fprintf(stderr, "ORACLE: memblock_add failed (%d)\n", r);
				abort();
			}
		}
		/* Decision-1 model: pfn_mapped[] = the memory regions as
		 * [base>>PAGE_SHIFT, end>>PAGE_SHIFT) (init.c:552
		 * add_pfn_range_mapped convention); decision-2 model:
		 * max_pfn_mapped = the highest end-pfn (init.c:510). */
		nr_pfn_mapped = 0;
		max_pfn_mapped = 0;
		for (i = 0; i < (int)memblock.memory.cnt; i++) {
			struct memblock_region *r = &memblock.memory.regions[i];
			pfn_mapped[nr_pfn_mapped].start = r->base >> PAGE_SHIFT;
			pfn_mapped[nr_pfn_mapped].end =
				(r->base + r->size) >> PAGE_SHIFT;
			nr_pfn_mapped++;
			if (pfn_mapped[nr_pfn_mapped - 1].end > max_pfn_mapped)
				max_pfn_mapped = pfn_mapped[nr_pfn_mapped - 1].end;
		}
		/* reserve_initrd (setup.c:1185 — after ingestion :1089). */
		reserve_initrd();
	}
	/* panic fired (longjmp) or the flow completed: dump. */

	/* captured printk lines (trailing newline stripped per record) */
	{
		char *save = NULL;
		char *copy = strdup(print_buf);
		if (!copy) { fprintf(stderr, "ORACLE: oom\n"); abort(); }
		for (char *line = strtok_r(copy, "\n", &save); line;
		     line = strtok_r(NULL, "\n", &save))
			fprintf(out, "L %s\n", line);
		free(copy);
	}
	if (panic_fired)
		fprintf(out, "P %s\n", panic_msg);

	/* list dumps: baseline-tracked total_size + UNION coverage
	 * (interval-merged; the flag-sensitive merge grouping is not
	 * compared — design boundary above). */
	fprintf(out, "MEM %llu\n", (unsigned long long)memblock.memory.total_size);
	{
		unsigned long j;
		int in_interval = 0;
		uint64_t cur_base = 0, cur_end = 0;
		for (j = 0; j < memblock.memory.cnt; j++) {
			struct memblock_region *r = &memblock.memory.regions[j];
			uint64_t b = r->base, e = r->base + r->size;
			if (!in_interval) {
				cur_base = b; cur_end = e; in_interval = 1;
			} else if (b <= cur_end) {
				if (e > cur_end) cur_end = e;
			} else {
				fprintf(out, "MEMREG %llu %llu\n",
					(unsigned long long)cur_base,
					(unsigned long long)(cur_end - cur_base));
				cur_base = b; cur_end = e;
			}
		}
		if (in_interval)
			fprintf(out, "MEMREG %llu %llu\n",
				(unsigned long long)cur_base,
				(unsigned long long)(cur_end - cur_base));
	}
	fprintf(out, "RSV %llu\n", (unsigned long long)memblock.reserved.total_size);
	{
		unsigned long j;
		int in_interval = 0;
		uint64_t cur_base = 0, cur_end = 0;
		for (j = 0; j < memblock.reserved.cnt; j++) {
			struct memblock_region *r = &memblock.reserved.regions[j];
			uint64_t b = r->base, e = r->base + r->size;
			if (!in_interval) {
				cur_base = b; cur_end = e; in_interval = 1;
			} else if (b <= cur_end) {
				if (e > cur_end) cur_end = e;
			} else {
				fprintf(out, "RSVREG %llu %llu\n",
					(unsigned long long)cur_base,
					(unsigned long long)(cur_end - cur_base));
				cur_base = b; cur_end = e;
			}
		}
		if (in_interval)
			fprintf(out, "RSVREG %llu %llu\n",
				(unsigned long long)cur_base,
				(unsigned long long)(cur_end - cur_base));
	}
	fflush(out);
	return 0;
}

int main(int argc, char **argv)
{
	const char *corpus_path, *dump_path;
	FILE *corpus, *dump;
	struct scenario sc;
	int have_sc = 0;
	char line[512];

	if (argc < 3) {
		fprintf(stderr, "usage: %s <scenarios.txt> <dump-out>\n", argv[0]);
		return 2;
	}
	corpus_path = argv[1];
	dump_path = argv[2];
	corpus = fopen(corpus_path, "r");
	if (!corpus) { perror(corpus_path); return 1; }
	dump = fopen(dump_path, "w");
	if (!dump) { perror(dump_path); return 1; }

	scenario_reset(&sc);
	while (fgets(line, sizeof(line), corpus)) {
		char *nl = strchr(line, '\n');
		char tag;
		char args[384];
		char *p;

		if (nl) *nl = '\0';
		if (line[0] == '#' || line[0] == '\0')
			continue;
		tag = line[0];
		p = line + 1;
		while (*p == ' ')
			p++;
		snprintf(args, sizeof(args), "%s", p);

		switch (tag) {
		case 'S': {
			char nm[128], kind[64];
			if (have_sc) {
				if (run_scenario(&sc, dump)) return 1;
			}
			scenario_reset(&sc);
			if (sscanf(args, "%127s %63s", nm, kind) != 2 ||
			    strcmp(kind, "initrd") != 0) {
				fprintf(stderr, "ORACLE: bad S line: %s\n", line);
				abort();
			}
			snprintf(sc.name, sizeof(sc.name), "%s", nm);
			have_sc = 1;
			break;
		}
		case 'L':
			sc.loader = parse_num(args);
			break;
		case 'M': {
			uint64_t a = parse_num(strtok(args, " "));
			uint64_t s = parse_num(strtok(NULL, " "));
			if (sc.nm_lines >= 64) { fprintf(stderr, "ORACLE: M overflow\n"); abort(); }
			sc.mem_lines[sc.nm_lines][0] = a;
			sc.mem_lines[sc.nm_lines][1] = s;
			sc.nm_lines++;
			break;
		}
		case 'R': {
			uint64_t a = parse_num(strtok(args, " "));
			uint64_t s = parse_num(strtok(NULL, " "));
			if (sc.nr_lines >= 64) { fprintf(stderr, "ORACLE: R overflow\n"); abort(); }
			sc.ram_lines[sc.nr_lines][0] = a;
			sc.ram_lines[sc.nr_lines][1] = s;
			sc.nr_lines++;
			break;
		}
		case 'I':
			sc.image = parse_num(strtok(args, " "));
			sc.size = parse_num(strtok(NULL, " "));
			break;
		case 'X':
			sc.ext_image = parse_num(strtok(args, " "));
			sc.ext_size = parse_num(strtok(NULL, " "));
			break;
		case 'P':
			sc.phys_start = parse_num(strtok(args, " "));
			sc.phys_size = parse_num(strtok(NULL, " "));
			break;
		default:
			fprintf(stderr, "ORACLE: unknown tag: %s\n", line);
			abort();
		}
	}
	if (have_sc) {
		if (run_scenario(&sc, dump)) return 1;
	}
	fclose(corpus);
	fclose(dump);
	printf("oracle: corpus %s -> %s\n", corpus_path, dump_path);
	return 0;
}