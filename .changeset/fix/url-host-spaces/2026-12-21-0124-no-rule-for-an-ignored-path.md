# fix(tooling): drop verify's rule for a directory git ignores

- **Date:** 2026-12-21 01:24
- **Commit:** this commit
- **Area:** `tooling/src/verify/scope.rs`

## Problem

`every_rule_names_something_that_exists_and_can_match` failed in CI on the rule for `.agents/`.

## Cause

`.agents/` holds a `.gitignore` that ignores the whole directory, so a clean checkout does not have it.
The rule could not match either: `verify` reads only the files git tracks or would.

## Introduced

`bb8a3e0` (2026-12-13, "perf(tooling): make verify faster") added the rules, `.agents/` among them.

## Fix

Removed the rule.

## Verified

`verify`'s own tests pass locally, and every path the remaining rules name exists in a clean clone.
