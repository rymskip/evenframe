# fix(schemasync): read the credentials before connecting

- **Date:** 2026-12-21 01:05
- **Commit:** this commit
- **Area:** `evenframe_core/src/schemasync/mod.rs`, `evenframe/tests/cli.rs`

## Problem

Without `SURREALDB_USER` or `SURREALDB_PASSWORD`, a command that connects named the missing variable
only when a server answered. With none running it reported a failed connection instead.
`a_dotenv_never_supplies_a_connection_argument` snapshots the missing variable, so it passed only on a
machine with a server on port 8000, and failed the first CI run.

## Cause

`open_database` opened the connection, which asks the server for its health, and then read the
credentials.

## Introduced

`f013ca4` (2025-08-16, "renamed common to evenframe_core") already connects before reading the
credentials. `f23a1c4` (2026-10-11, "feat(website): add the documentation site, with the CLI, scan and
schema fixes found alongside it") added the test that depended on it.

## Fix

`open_database` reads both credentials before it connects.

## Verified

With nothing listening on port 8000, `cargo test --workspace --all-features --test cli` failed on
`a_dotenv_never_supplies_a_connection_argument` before the change and passes after it.
