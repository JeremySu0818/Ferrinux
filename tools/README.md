# Tools

Versioned tooling for the Ferrinux mission. Everything here is deterministic and
reproducible; outputs are committed under `docs/` so claims can be re-verified.

- `inventory/` — baseline coverage inventory generator
  (`gen_inventory.py`, `run.sh`). Walks the pinned reference checkout and writes
  `docs/inventory/*`. See `docs/inventory/README.md` for the output contract.
- (more to come: reference-build recorder, differential-test harness)