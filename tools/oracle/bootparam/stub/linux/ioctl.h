/* SPDX-License-Identifier: GPL-2.0-only */
/* Stub linux/ioctl.h for the M-B.5b bootparam oracle harness.
 *
 * include/uapi/linux/apm_bios.h:133 includes <linux/ioctl.h> and uses
 * _IO only inside #defines (APM_IOC_STANDBY/SUSPEND, :135-136) — never
 * expanded at file scope, so an empty stub is sufficient for compiling
 * sanitize_boot_params. Test-only tooling.
 */
#ifndef _FERRINUX_ORACLE_STUB_LINUX_IOCTL_H
#define _FERRINUX_ORACLE_STUB_LINUX_IOCTL_H

/* Intentionally empty. */

#endif /* _FERRINUX_ORACLE_STUB_LINUX_IOCTL_H */