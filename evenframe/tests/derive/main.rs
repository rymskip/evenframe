//! The derive's tests, one binary so SurrealDB is linked once.
//! `surreal_keys` and `surreal_value` stay apart: each builds a schema from
//! every type registered in its binary.

mod newtypes;
mod scope;
mod serde_shapes;
mod surreal_casing;
mod ts_names;
mod typesync_attributes;
mod validator_overrides;
mod validators;
