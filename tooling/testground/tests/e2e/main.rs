//! The testground's tests, one binary so SurrealDB is linked once.

// The engine's nested futures go deeper than the default when checked for `Send`.
#![recursion_limit = "256"]

mod support;

mod array_style;
mod build_api;
mod cli;
mod complex_rule;
mod database;
mod enum_struct_variant_derive;
mod evenframe_output;
mod expander;
mod flatbuffers_output;
mod generics;
mod macroforge_output;
mod pipeline;
mod protobuf_output;
mod rust_derives;
mod schema_verification;
mod surql_files;
mod synthetic_plugin;
mod test_user_plugin;
mod type_plugin;
mod type_plugin_stress;
mod wasm_plugin;
