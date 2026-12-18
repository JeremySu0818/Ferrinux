/* SPDX-License-Identifier: GPL-2.0-only */
/* Stub linux/array_size.h for the M-B.5b bootparam oracle harness.
 *
 * The REAL sanitize_boot_params (arch/x86/include/asm/bootparam_utils.h)
 * uses ARRAY_SIZE (:82) and carries the note "This file is included
 * from multiple environments. Do not add completing #includes to make
 * it standalone." (:8-11) — the includer provides the environment.
 * In the kernel, ARRAY_SIZE comes from include/linux/array_size.h:11:
 *
 *   #define ARRAY_SIZE(arr) \
 *       (sizeof(arr) / sizeof((arr)[0]) + __must_be_array(arr))
 *
 * where __must_be_array is a compile-time type check (BUILD_BUG_ON_ZERO
 * trick, include/linux/compiler-based). The stub keeps the arithmetic
 * IDENTICAL and drops the type-check decoration (host gcc already
 * type-checks the loop bounds; the decoration's value contribution is
 * zero). Test-only tooling.
 */
#ifndef _FERRINUX_ORACLE_STUB_LINUX_ARRAY_SIZE_H
#define _FERRINUX_ORACLE_STUB_LINUX_ARRAY_SIZE_H

#define __must_be_array(a) 0

#define ARRAY_SIZE(arr) (sizeof(arr) / sizeof((arr)[0]) + __must_be_array(arr))

#endif /* _FERRINUX_ORACLE_STUB_LINUX_ARRAY_SIZE_H */