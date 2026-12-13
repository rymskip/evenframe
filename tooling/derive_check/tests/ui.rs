//! What the derive accepts and refuses. It runs here rather than beside the
//! derive because trybuild builds its own copy of this crate's dependencies,
//! which leave out SurrealDB's engine.
#![cfg(all(feature = "metadata", feature = "surrealdb-types"))]

#[test]
fn the_derive_compiles_what_it_accepts_and_refuses_the_rest() {
    let cases = trybuild::TestCases::new();
    cases.pass("tests/ui/pass/*.rs");
    cases.compile_fail("tests/ui/fail/*.rs");
}
