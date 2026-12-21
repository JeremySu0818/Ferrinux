/* Differential oracle for fs-core::permission.
 *
 * Verbatim transcription of the decision logic of
 * acl_permission_check() and generic_permission()
 * from the pinned upstream fs/namei.c (Linux 7.3.9,
 * d88db0afb), nop idmap (raw uid/gid), no POSIX
 * ACLs (check_acl -> -EAGAIN fall-through), and
 * capable_wrt_inode_uidgid() as a capability bit.
 * Prints one line per (mode, uid, gid, fsuid, fsgid,
 * caps, mask) case: "case <i> <result>".
 *
 * Build: cc -O2 -o perm_oracle perm_oracle.c
 * Run:   ./perm_oracle  (emits the table consumed by
 *          rust/fs/core/tests/permission_oracle.rs)
 */
#include <stdio.h>

#define MAY_EXEC 0x1
#define MAY_WRITE 0x2
#define MAY_READ 0x4
#define MAY_OPEN 0x20
#define CAP_DAC_OVERRIDE 1
#define CAP_DAC_READ_SEARCH 2

typedef struct {
    unsigned int mode;
    unsigned int uid;
    unsigned int gid;
} Inode;

static int capable(unsigned int caps, unsigned int cap) {
    return (caps >> cap) & 1;
}

/* fs/namei.c:430 */
static int acl_permission_check(unsigned int fsuid, unsigned int fsgid,
                                const unsigned int *groups, unsigned int ngroups,
                                const Inode *inode, unsigned int mask) {
    unsigned int mode = inode->mode;
    if (!(((mask & 7) * 0111) & ~mode)) {
        /* no_acl_inode / !IS_POSIXACL: always true in the oracle */
        return 0;
    }
    if (fsuid == inode->uid) {
        mask &= 7;
        mode >>= 6;
        return (mask & ~mode) ? -13 : 0;
    }
    mask &= 7;
    if (mask & (mode ^ (mode >> 3))) {
        int in_group = (fsgid == inode->gid);
        for (unsigned int i = 0; i < ngroups; i++) {
            if (groups[i] == inode->gid) in_group = 1;
        }
        if (in_group) mode >>= 3;
    }
    return (mask & ~mode) ? -13 : 0;
}

/* fs/namei.c:521 */
static int generic_permission(unsigned int fsuid, unsigned int fsgid,
                              const unsigned int *groups, unsigned int ngroups,
                              unsigned int caps, const Inode *inode, unsigned int mask) {
    int ret = acl_permission_check(fsuid, fsgid, groups, ngroups, inode, mask);
    if (ret != -13) return ret;
    if ((inode->mode & 0170000) == 0040000) {
        if (!(mask & MAY_WRITE) && capable(caps, CAP_DAC_READ_SEARCH)) return 0;
        if (capable(caps, CAP_DAC_OVERRIDE)) return 0;
        return -13;
    }
    mask &= MAY_READ | MAY_WRITE | MAY_EXEC;
    if (mask == MAY_READ && capable(caps, CAP_DAC_READ_SEARCH)) return 0;
    if (!(mask & MAY_EXEC) || (inode->mode & 0111))
        if (capable(caps, CAP_DAC_OVERRIDE)) return 0;
    return -13;
}

int main(void) {
    static const unsigned int modes[] = {
        0100644, 0100600, 0100640, 0100755, 0100000, 0040755, 0040700,
        0120777, 0100666, 01002755, 0104644, 0010644, 0020666,
    };
    static const unsigned int uids[] = {1000, 2000, 0};
    static const unsigned int gids[] = {1000, 2000, 100};
    static const unsigned int masks[] = {MAY_READ, MAY_WRITE, MAY_EXEC,
                                         MAY_READ | MAY_WRITE, MAY_OPEN | MAY_READ,
                                         MAY_OPEN | MAY_WRITE, MAY_OPEN | MAY_EXEC};
    static const unsigned int caps[] = {0, 1u << CAP_DAC_OVERRIDE,
                                        1u << CAP_DAC_READ_SEARCH,
                                        (1u << CAP_DAC_OVERRIDE) | (1u << CAP_DAC_READ_SEARCH)};
    unsigned int groups[2] = {100, 0};
    int n = 0;
    for (unsigned int mi = 0; mi < sizeof(modes) / sizeof(modes[0]); mi++)
        for (unsigned int ui = 0; ui < sizeof(uids) / sizeof(uids[0]); ui++)
            for (unsigned int gi = 0; gi < sizeof(gids) / sizeof(gids[0]); gi++)
                for (unsigned int ci = 0; ci < sizeof(caps) / sizeof(caps[0]); ci++)
                    for (unsigned int ki = 0; ki < sizeof(masks) / sizeof(masks[0]); ki++) {
                        Inode inode = {modes[mi], uids[ui], gids[gi]};
                        unsigned int ngroups = (gi == 2) ? 2 : 0;
                        int r = generic_permission(uids[ui], gids[gi], groups, ngroups,
                                                   caps[ci], &inode, masks[ki]);
                        printf("case %d mode=%o uid=%u gid=%u fsuid=%u fsgid=%u caps=%u mask=%u -> %d\n",
                               n++, modes[mi], uids[ui], gids[gi], uids[ui], gids[gi],
                               caps[ci], masks[ki], r);
                    }
    return 0;
}
