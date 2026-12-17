# Baseline provenance — Linux stable v7.3.9

This document records how the Ferrinux baseline was discovered, pinned, and verified.
Per `AGENTS.md`: *Discover the upstream source, pin its exact commit, record provenance
and preserve an immutable reference checkout.* The baseline is **never silently changed**.

## Baseline decision

| field | value |
|---|---|
| Tree | Official upstream Linux (kernel.org stable tree) |
| Release | **v7.3.9** (stable moniker; released 2026-12-14) |
| Commit | `d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` |
| Tag object | `a4f8e73382b6758ab356bb445ba5c7a509889f1b` (refs/tags/v7.3.9) |
| Official tarball | https://cdn.kernel.org/pub/linux/kernel/v7.x/linux-7.3.9.tar.xz |
| Tarball SHA256 | `0b4e36affa68dcfe85fee4575e1760060fbf5d47b1794d63f9509c1a5dcc34ae` |
| Detached signature | https://cdn.kernel.org/pub/linux/kernel/v7.x/linux-7.3.9.tar.sign |
| Signing key | Greg Kroah-Hartman (Linux kernel stable release signing key), fingerprint `647F 2865 4894 E3BD 4571 99BE 38DB BDC8 6092 693E` |

### Why v7.3.9 and not mainline (7.4-rc7)?

- It is the current **production** kernel line (the host runs 7.3.8-arch); a
  production-grade replacement targets what users actually run.
- It is a **tagged, immutable** release with an official kernel.org tarball and
  published checksums/signature — the strongest available provenance anchor.
- Mainline 7.4-rc7 moves daily; pinning it would make "preserving the behavior of
  the pinned original revision" a moving target. The decision is recorded here so
  it is explicit, not silent. (Mainline tip at discovery time was
  `0c2bc7e77f8a46125d6da37a048612fe7dd4be24` = v7.4-rc7; noted for the record.)

## Discovery evidence (2026-12-17)

- `https://www.kernel.org/releases.json` → stable 7.3.9 released 2026-12-14;
  mainline 7.4-rc7 released 2026-12-13.
- `git ls-remote https://git.kernel.org/pub/scm/linux/kernel/git/stable/linux.git refs/tags/v7.3.9*`
  → tag `a4f8e73382b6758ab356bb445ba5c7a509889f1b`, peeled commit
  `d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5`.

## Verification performed

1. **Checksum (verified 2026-12-17)**: computed SHA256 of downloaded
   `linux-7.3.9.tar.xz` equals kernel.org published value in
   `https://www.kernel.org/pub/linux/kernel/v7.x/sha256sums.asc`:
   `0b4e36affa68dcfe85fee4575e1760060fbf5d47b1794d63f9509c1a5dcc34ae`. ✔
2. **PGP signature (verified 2026-12-17)**: key obtained via kernel.org WKD
   (`gpg --locate-keys gregkh@kernel.org`, isolated keyring under
   `ferrinux-ref/gnupg`); imported fingerprint matches the kernel.org-published
   stable-release signing key `647F28654894E3BD457199BE38DBBDC86092693E`.
   `xz -cd linux-7.3.9.tar.xz | gpg --verify linux-7.3.9.tar.sign -` →
   **"Good signature from Greg Kroah-Hartman <gregkh@kernel.org>"**, signature
   date 2026-12-14. The standard web-of-trust WARNING (no certified path) is
   expected and does not affect signature validity. ✔
3. **Git/tarball cross-check (verified 2026-12-17)**: shallow clone of the stable
   tree at tag v7.3.9 (`/home/jeremy/ferrinux-ref/linux`, HEAD
   `d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5`, `git describe` = v7.3.9, clean)
   compared byte-for-byte against the extracted official tarball with
   `diff -rq --exclude=.git` over all 96,108 files → **identical, exit 0**. ✔
4. **Freeze (2026-12-17)**: reference tree made read-only (`chmod -R a-w`);
   git read operations verified working post-freeze. The extracted tarball copy
   was removed after the cross-check (the `.tar.xz` itself is retained as the
   pristine official artifact).

## Immutable reference checkout

- Location: `/home/jeremy/ferrinux-ref/linux` — deliberately **outside** the
  ferrinux repository so upstream history stays separate (AGENTS.md requirement).
- Clone: `git clone --depth 1 --branch v7.3.9 https://git.kernel.org/pub/scm/linux/kernel/git/stable/linux.git`
- After verification the tree is made read-only (`chmod -R a-w`) and its state is
  recorded here. Any future need for upstream history is fetched deliberately and
  kept out of this repo.

## Reproduction commands

```sh
cd /home/jeremy/ferrinux-ref
curl -fLO https://cdn.kernel.org/pub/linux/kernel/v7.x/linux-7.3.9.tar.xz
curl -fLO https://www.kernel.org/pub/linux/kernel/v7.x/sha256sums.asc
grep linux-7.3.9.tar.xz sha256sums.asc
sha256sum linux-7.3.9.tar.xz
# PGP (kernel.org documented method; key via kernel.org WKD):
gpg --locate-keys gregkh@kernel.org          # fingerprint must be 647F...693E
xz -cd linux-7.3.9.tar.xz | gpg --verify linux-7.3.9.tar.sign -
```