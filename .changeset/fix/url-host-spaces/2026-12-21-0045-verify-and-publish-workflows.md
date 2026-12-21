# ci: verify pull requests and publish on a version tag

- **Date:** 2026-12-21 00:45
- **Commit:** this commit
- **Area:** `.github/workflows/`, `AGENTS.md`

## Problem

Nothing ran `verify` but a developer's machine, and each release was published by hand.

## Cause

The repository had no CI on either of its hosts.

## Fix

`ci.yml` runs `pixi run verify --check` on a pull request into main, over the steps the branch's
changes reach. A push to main and a release tag run every step with `--full`: there `origin/main` is
the commit itself, so nothing counts as changed.

`release.yml` runs on a `vX.Y.Z` tag. It refuses a tag that is not on main or does not name the
published crates' version, runs `ci.yml`, then publishes the crates whose version crates.io lacks.
A separate job without publishing rights builds the crates from their packages: a build script of any
dependency could otherwise request the publishing credential.

## Verified

`actionlint` with `shellcheck` reports nothing on either workflow. `zizmor` finds nothing above low
severity. The release job's tag checks and its
crates.io lookup ran locally with matching and mismatching tags: `v0.7.3` is accepted and lists all four
crates, `v0.7.2` is refused as a tag and lists none, and a commit that is not on main is refused.
`cargo package --locked` packed all four crates together, and `evenframe_core` and `evenframe_derive`
compiled from their packages; the build was stopped before `evenframe` and `evenframe_plugin` finished.

Neither workflow has run on GitHub, and `verify` has not run since this commit.
