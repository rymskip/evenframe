# fix(schemasync): look for an empty string in a collection without a filter

- **Date:** 2026-12-13 03:11
- **Commit:** this commit
- **Area:** Schemasync, the generated `ASSERT`

## Problem

Every non-empty string inside a collection put a `[WHERE …]` filter in the field's `ASSERT`.
SurrealDB 4 prepares a new write against the assertions of all the table's fields, so it prepares
every filter again whichever field the write sets.

## Cause

The generator stated every check inside a collection the same way, as
`array::len(xs[WHERE !(P)]) = 0`, though a list of strings can say by itself that none is empty.

## Introduced

453aa0c (2026-11-24, "chore(deps): move to SurrealDB 4.0.1 and Rust 1.100.0 as 0.7.0") replaced
`array::all` and its closure, from dd23fcf (2026-10-07), with the filter, because a field clause in
SurrealDB 4 cannot make a closure.

## Fix

A string whose only validator is `StringValidator::NonEmpty` is looked for among the strings the
collection holds, which takes no filter and refuses the same values:

| Field | Before | After |
| --- | --- | --- |
| `Vec<Name>` | `array::len($value[WHERE !(string::len($this) > 0)]) = 0` | `'' NOT IN $value` |
| `Vec<Contact>`, `name: Name` | `array::len($value[WHERE !(string::len($this.name) > 0)]) = 0` | `'' NOT IN $value.name` |
| `BTreeMap<Name, u32>` | `array::len(object::keys($value)[WHERE !(string::len($this) > 0)]) = 0` | `'' NOT IN object::keys($value)` |

A filter remains where the strings alone do not decide it: an optional element, an enum variant's
payload, a tuple's item, an array inside the collection, and any other validator. One filter states
all of those a collection has. The assertion on a field's own value is unchanged.

The next schemasync redefines each field whose assertion changed. Its stored records are untouched.

## Verified

The exact text of each form above, and of each case that keeps its filter, passes in
the `scan::configs` tests. In `nested_assert_e2e`, the embedded SurrealDB 4.0.1 stored records whose
collections hold good names, a single space or nothing, and refused an empty one in an array, a key
of an array's object, an object inside it, a tuple's item, an optional element, a map's key, a
map's value and a key of a map's value.
