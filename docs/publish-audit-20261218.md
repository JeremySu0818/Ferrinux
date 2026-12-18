# Pre-publication audit — first push to the public repository (2026-12-18)

Scope: the complete Git-tracked tree (926 files) and the complete history
(181 commits, `git rev-list --all`) at HEAD `5c3210c`, before the first
push to `origin` (`https://github.com/JeremySu0818/Ferrinux.git`, PUBLIC,
previously empty). Publication authorized by the project owner on
2026-12-18.

## 1. Secrets scan — CLEAN

`git grep` over **all revisions** for: PEM/OpenSSH private-key headers;
GitHub token shapes (`gh[pous]_`, `github_pat_`); AWS access-key ids
(`AKIA…`); Slack tokens (`xox*`); Google API keys (`AIza…`);
`Authorization: Bearer/token`; `AWS_SECRET`, `private_token`,
`PASSWORD=`, `passwd` assignment shapes. Result: **zero matches** in any
revision. A second full-tree pass for the words
password/passwd/credential/secret matched only prose in `AGENTS.md`
(the rule "access unrelated secrets"). No email addresses appear in any
tracked file content. The GitHub CLI token used for the push lives in the
local `~/.config/gh/` config only, never in the tree or history.

## 2. Personal information — retained, documented (owner's own identifiers)

- **Git authorship:** `JeremySu0818 <xinghong.su0818@gmail.com>` (175
  commits) and `Jeremy <jeremy@localhost>` (6 early commits). Commit
  metadata cannot be removed without rewriting history; history
  preservation is an explicit project requirement, so authorship is
  published as-is.
- **Build-environment identifiers in captured fixtures/docs:** the golden
  boot logs' kernel-version banner embeds the reference build identity
  `jeremy@jeremy-desktop` (Kbuild's default USER@HOST), and some docs/
  meta/evidence records reference `/home/jeremy/...` paths. These are
  byte-exact captures that anchor every recorded DIFF-PASS verdict;
  redacting them would invalidate the differential evidence chain. They
  are the maintainer's own machine identifiers and are retained; a future
  golden recapture with neutral `KBUILD_BUILD_USER/HOST` is the only
  correct remediation should this ever be desired.

## 3. Artifacts that should not be public — none found

- No kernel images or binaries are tracked: `rust/dist/` stores only small
  JSON build records; `.gitignore` excludes `*.bin`, `target/`,
  `__pycache__` (verified via `git ls-files`).
- No vendored upstream source, tarballs, or reference-build outputs (the
  reference checkout lives outside the repository by design).
- Largest tracked files are text evidence (2×1.4 MB oracle dumps under
  `docs/evidence/`), retained per the raw-artifact preservation policy.
- Dotfile inventory: only `.gitignore`.

## 4. License compliance — actions taken this commit

- Added **`LICENSE`**: the GNU GPL version 2 text (verbatim, body only)
  as carried by the pinned upstream tree
  (`LICENSES/preferred/GPL-2.0` of Linux v7.3.9) — the same license the
  baseline is under, which this derivative-workspace adopts
  (**GPL-2.0-only**).
- Added `SPDX-License-Identifier: GPL-2.0-only` headers to every Rust/C/H/
  Python source under `rust/` and `tools/` that lacked one (82 `.rs`,
  18 `.c/.h`, 20 `.py`; 120 files, comment-only changes; post-change gates:
  workspace `cargo test` 70 suites green, all touched `.py`
  `py_compile`-clean). Newer files already carried the identifier.
- Evidence snapshots and raw captures were **not** edited (evidence
  integrity; header gaps in generated oracle scripts under
  `docs/evidence/` are covered by the repo-level license).
- Attribution/provenance: `docs/provenance.md` (pinned baseline, tarball
  sha256, PGP key fingerprint) is retained and referenced from the README
  licensing section. No upstream code is vendored or linked; upstream
  file:line citations in design notes/comments are traceability, and
  Linux copyrights/names remain with their owners.

## 5. Records

- README.md added: mission, honest current state, verification
  methodology, build steps, known limitations (no exaggeration of
  completeness; untested configurations listed as unverified).
- Verification gates at audit time: `cargo test --workspace` 70 ok /
  0 failed; clippy baselines unchanged; the 8-way boot-matrix gate green
  at HEAD (image `aa3d9d66…`, `docs/evidence/mb23a-*/`).
