# chore(deps): take the patched serde_json and wasmtime and leave a yanked serde

- **Date:** 2026-12-13 06:33
- **Commit:** this commit
- **Area:** Dependencies, every lockfile

## Problem

`cargo deny check advisories` refused the lockfiles for advisories against `serde_json`
(RUSTSEC-2026-0649, 0650 and 0659) and `wasmtime` 51.0.0 (thirteen), and for the yanked
`serde` 1.0.229.

## Cause

Nothing in the repository checks the locked versions against the advisories.

## Fix

`serde` 1.0.230, `serde_json` 1.0.157, and `wasmtime` and its Cranelift crates 51.0.1, in the root
lockfile, the testground's and each test plugin's.

## Verified

`cargo deny check advisories` over the root lockfile, for the platforms evenframe is built on,
names only `chrono` and `chrono-tz`, both unmaintained.
