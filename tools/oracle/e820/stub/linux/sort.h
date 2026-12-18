/* SPDX-License-Identifier: GPL-2.0-only */
/* Stub linux/sort.h for the M-B.5a e820 oracle harness.
 *
 * Mirrors the frozen tree's include/linux/sort.h PUBLIC API exactly
 * (signatures verified 2026-12-17 against sort.h:17-40); the real
 * lib/sort.c is compiled unmodified against these declarations, so any
 * signature drift fails the oracle build loudly. Test-only tooling.
 */
#ifndef _FERRINUX_ORACLE_STUB_LINUX_SORT_H
#define _FERRINUX_ORACLE_STUB_LINUX_SORT_H

#include <linux/types.h>

#define cmp_int(l, r) (((l) > (r)) - ((l) < (r)))

void sort_r(void *base, size_t num, size_t size,
	    cmp_r_func_t cmp_func,
	    swap_r_func_t swap_func,
	    const void *priv);

void sort(void *base, size_t num, size_t size,
	  cmp_func_t cmp_func,
	  swap_func_t swap_func);

void sort_r_nonatomic(void *base, size_t num, size_t size,
		      cmp_r_func_t cmp_func,
		      swap_r_func_t swap_func,
		      const void *priv);

void sort_nonatomic(void *base, size_t num, size_t size,
		    cmp_func_t cmp_func,
		    swap_func_t swap_func);

#endif /* _FERRINUX_ORACLE_STUB_LINUX_SORT_H */