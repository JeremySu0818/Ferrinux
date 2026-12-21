//! `setattr_should_drop_sgid` /
//! `setattr_should_drop_suidgid` /
//! `dentry_needs_remove_privs` host cells
//! (fs/attr.c:33, 63; fs/inode.c:2361).

use fs_core::attr_privs::*;
use fs_core::inode::Inode;
use fs_core::permission::Cred;
use fs_core::*;

fn inode(mode: u32, gid: u32, flags: u32) -> Inode {
    Inode {
        i_mode: mode,
        i_gid: gid,
        i_flags: flags,
        ..Default::default()
    }
}

#[test]
fn drop_sgid_rules() {
    let user = Cred::new(1000, 100);
    // No sgid bit: 0.
    assert_eq!(
        setattr_should_drop_sgid(&user, &inode(S_IFREG | 0o644, 100, 0)),
        0
    );
    // Group-executable sgid: always dropped.
    assert_eq!(
        setattr_should_drop_sgid(&user, &inode(S_IFREG | 0o2755, 100, 0)),
        ATTR_KILL_SGID
    );
    // In the file's group (no exec): kept.
    assert_eq!(
        setattr_should_drop_sgid(&user, &inode(S_IFREG | 0o2644, 100, 0)),
        0
    );
    // Not in the group: dropped.
    assert_eq!(
        setattr_should_drop_sgid(&user, &inode(S_IFREG | 0o2644, 200, 0)),
        ATTR_KILL_SGID
    );
    // CAP_FSETID keeps it for a stranger.
    let privileged = Cred::new(1000, 100).with_cap(CAP_FSETID);
    assert_eq!(
        setattr_should_drop_sgid(&privileged, &inode(S_IFREG | 0o2644, 200, 0)),
        0
    );
}

#[test]
fn drop_suidgid_regular_and_cap() {
    let user = Cred::new(1000, 100);
    // Regular file, suid present, no CAP_FSETID: drop.
    assert_eq!(
        setattr_should_drop_suidgid(&user, &inode(S_IFREG | 0o6755, 100, 0)),
        ATTR_KILL_SUID | ATTR_KILL_SGID
    );
    // CAP_FSETID: kept.
    let privileged = Cred::new(1000, 100).with_cap(CAP_FSETID);
    assert_eq!(
        setattr_should_drop_suidgid(&privileged, &inode(S_IFREG | 0o6755, 100, 0)),
        0
    );
    // Non-regular (directory): never dropped here.
    assert_eq!(
        setattr_should_drop_suidgid(&user, &inode(S_IFDIR | 0o4755, 100, 0)),
        0
    );
    // Plain file: 0.
    assert_eq!(
        setattr_should_drop_suidgid(&user, &inode(S_IFREG | 0o644, 100, 0)),
        0
    );
}

#[test]
fn needs_remove_privs_cases() {
    let user = Cred::new(1000, 100);
    let i = inode(S_IFREG | 0o6755, 200, 0);
    // Suidgid mask plus KILL_PRIV from the seam.
    assert_eq!(
        dentry_needs_remove_privs(&user, &i, &mut || 1),
        (ATTR_KILL_SUID | ATTR_KILL_SGID | ATTR_KILL_PRIV) as i32
    );
    // Seam error propagates.
    assert_eq!(dentry_needs_remove_privs(&user, &i, &mut || -5), -5);
    // IS_NOSEC: 0 without calling the seam.
    let nosec = inode(S_IFREG | 0o6755, 200, S_NOSEC);
    assert_eq!(
        dentry_needs_remove_privs(&user, &nosec, &mut || panic!("no seam call")),
        0
    );
}
