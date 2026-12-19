# fix(typesync): reject forbidden host spaces in generated URL checks

- **Date:** 2026-12-19 02:02
- **Commit:** this commit
- **Area:** `evenframe_core/src/typesync/js_checks.rs`, `evenframe_core/src/typesync/effect.rs`, `evenframe_core/src/typesync/arktype.rs`, `evenframe_core/src/validator/keywords.rs`

## Problem

Per WHATWG URL Standard §3.2, a space in a host is a forbidden code point, so Rust's
`url::Url::parse`, Firefox, Safari, and Deno reject inputs such as `https://our main site`.
Chromium's `URL.canParse` and `new URL` instead percent-encode spaces in special-scheme hosts
(`http:`, `https:`, `ws:`, `wss:`, `ftp:`, `file:`) and accept them. Evenframe's generated TypeScript
URL checks therefore accepted values in Chromium that the Rust server rejected.

## Cause

`js_checks::string_check` emitted `URL.canParse(value)` for `StringValidator::Url`, Effect's
`FromText<url::Url>` emitted `Schema.URL` (calling `new URL`), and ArkType emitted `'string.url'`
and `'string.url.parse'` (calling `URL.canParse`).

## Introduced

`aca1ae4` (2026-09-29, "Type generated output as serde writes it, check it with the tools that read
it, and fail loudly on what cannot be generated"), which added `URL.canParse(value)` in
`js_checks.rs`; `dd23fcf` (2026-10-07, "feat(core): morphs, text forms and nested schema
assertions") added `FromText<url::Url>` as `Schema.URL` and `'string.url.parse'`.

## Fix

Replaced `URL.canParse(value)` in `js_checks::string_check` with a `new URL(value)` check that also
rejects `%` or space in `url.hostname` for WHATWG special schemes (`http:`, `https:`, `ws:`, `wss:`,
`ftp:`, `file:`), and routed Effect's `FromText<url::Url>` and ArkType's `StringValidator::Url` and
`FromText<url::Url>` through the same predicate. Updated `keywords::is_url`'s doc comment and added
Rust and TypeScript runtime tests.

## Verified

- Chromium (via Playwright) evaluated the generated predicate on 29 URL edge cases: all 29 matched
  WHATWG/`url::Url::parse` (including rejecting `https://our main site`, `https://our%20main%20site`,
  and `file://our main site/path` while accepting spaces in paths, queries, userinfo, `file:///`,
  IPv6, IDN, and `foo://our%20main%20site`).
- `pixi run test-generated` passed type-checking and all runtime cases in `schema-values.ts`.
- `pixi run verify --retry` passed all 9 steps (advisories, glob imports, fmt, clippy, derive
  feature matrix, derive UI, workspace tests, generated output, e2e tests).
