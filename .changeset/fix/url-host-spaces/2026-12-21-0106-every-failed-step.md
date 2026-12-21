# ci: report every failed step in one run

- **Date:** 2026-12-21 01:06
- **Commit:** this commit
- **Area:** `.github/workflows/ci.yml`, `AGENTS.md`

## Problem

A failed step left the ones after it unrun, so each CI run showed one failure at a time. The first run
failed in `tests` and said nothing about `generated` or `e2e`.

## Cause

`verify` stops at the first failure unless told otherwise.

## Fix

`ci.yml` passes `--keep-going`.

## Verified

`actionlint` with `shellcheck` reports nothing.
