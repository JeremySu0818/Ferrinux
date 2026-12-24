# Engineering lookup

Use [bounded resume](../PLAN.md) first. Read one relevant row at a time.

| Question | Entry point |
|---|---|
| Which Linux and environment? | [Pin](provenance.md), [reference builds](reference-builds.md), [exceptions](exceptions.md) |
| Which contracts? | [Architecture](engineering/architecture.md), [verification](engineering/verification.md) |
| How do I implement, audit or repair a unit? | [Workflow](engineering/context.md), [risk-driven skill](engineering/ferrinux-impl/SKILL.md) |
| What does upstream contain? | [Overview](inventory/00-overview.md), [architectures](inventory/01-architectures.md), [subsystems](inventory/02-subsystems.md), [Kconfig](inventory/03-kconfig.md), [syscalls](inventory/04-syscalls.md), [tests](inventory/05-tests.md), [artifacts](inventory/06-build-artifacts.md) |
| What exists in Rust? | [Area status](inventory/status-map.json), [Cargo membership](inventory/workspace.tsv), [unit mapping](../maps/upstream-map.toml). Search for the symbol or path. Mapping remains incomplete. |
| Which dependency is missing? | [Live register](inventory/dependency-tracking.md), [Foundations](inventory/foundations.md), [subsystem records](inventory/08-functional-obligations.md), [integration notes](inventory/10-integration-classification.md) |
| Which checks ran? | Search [evidence by unit](evidence/index.md). Build records are under dist/. Use the matching revision and image. |
| Which earlier findings apply? | [Early models](inventory/07-implementation-classification.md), [recurrence](inventory/09-recurrence-audit-f24-f27.md), [source review](inventory/09-audit-2026-12-21.md) |
| Where is the old ledger? | [Indexed history](history/af5a7cc/index.md), [earlier resume snapshot](progress-archive/resume-state-20261219.md) |

The [former charter](history/af5a7cc/charter.txt), [draft plan](history/af5a7cc/PLAN.md)
and [old README](history/af5a7cc/README.md) are historical. Interpret old
paths and instructions at their original revision. Use Git history for
superseded decisions. Design notes under design/ describe individual units.

Run `python3 tools/tests/check_docs.py --write` to refresh the generated
evidence and workspace indexes after adding units, then run without flags.
