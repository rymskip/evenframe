# test(e2e): run the CLI against SurrealDB's engine in the test process

- **Date:** 2026-12-13 09:56
- **Commit:** this commit
- **Area:** Testground e2e tests

## Problem

The end-to-end tests needed a SurrealDB server running at `localhost:8000`.

## Fix

The tests serve SurrealDB's in-memory engine over HTTP from their own process, on a free port. The
CLI still connects, signs in, queries and exports through the SDK's HTTP client, and the assertions
are unchanged. `SURREALDB_URL` no longer points them at another server. The clean-up of namespaces
left by killed runs is gone with the data it removed.

Databases are created at compatibility level 3, as they were on the server the tests used, whose
store predates SurrealDB 4. At level 4, the default of a new store, schemasync cannot change a
field over existing rows: it writes no `MIGRATE EXISTING ROWS`.

## Verified

Verify's e2e step: 317 tests pass, 28 of them against the embedded database.

With `surrealdb-core` and its parser built at `opt-level = 1` without debug assertions, one
schemasync test takes 22 seconds of CPU, down from 44.
