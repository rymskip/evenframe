# fix(schemasync): encrypt the connection to an https database address

- **Date:** 2026-12-13 10:06
- **Commit:** this commit
- **Area:** `evenframe_core/src/schemasync/mod.rs`

## Problem

A database address starting with `https://` was connected to over plain HTTP, so the root password
and every query crossed the network unencrypted.

## Cause

`open_database` stripped the scheme and always used the SDK's `Http` engine.

## Introduced

`fa9cdc4` (2026-06-27, "feat(schemasync): generate SurrealDB ASSERT clauses from field validators"),
which began accepting an address with a scheme.

## Fix

An `https://` address uses the SDK's `Https` engine.

## Verified

A test reads the first byte a client sends: a TLS handshake for `https://`, and an HTTP request for
`http://` and for an address without a scheme.
