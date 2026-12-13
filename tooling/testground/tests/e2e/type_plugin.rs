//! E2E tests for the decimal_override output-rule plugin.
//!
//! The plugin (see `test_plugins/decimal_override/src/lib.rs`) exercises the
//! current `OutputRulePluginOutput` surface: type-level annotations and
//! field-level annotations, keyed off derive presence and field annotations.
//!
//! Run with: `cargo test --workspace --all-features --test e2e type_plugin:: --features wasm-plugins`

use evenframe_core::config::OutputRulePluginConfig;
use evenframe_core::error::EvenframeError;
use evenframe_core::types::{FieldType, StructConfig, StructField};
use evenframe_core::typesync::plugin::OutputRulePluginManager;
use evenframe_core::typesync::plugin_types::{OutputRulePluginInput, OutputRulePluginOutput};
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::support::plugins::build_plugin;

fn testground_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn create_plugin_manager() -> OutputRulePluginManager {
    let mut plugins = BTreeMap::new();
    plugins.insert(
        "decimal_override".to_string(),
        OutputRulePluginConfig {
            path: build_plugin("decimal_override")
                .to_string_lossy()
                .into_owned(),
        },
    );
    OutputRulePluginManager::new(&plugins, &testground_root())
        .expect("failed to load decimal_override plugin")
}

fn field(name: &str, ty: &str) -> StructField {
    StructField {
        field_name: name.to_string(),
        wire: Default::default(),
        field_type: FieldType::Other(ty.to_string()),
        ..Default::default()
    }
}

fn field_with_annotation(name: &str, ty: &str, annotation: &str) -> StructField {
    let mut annotated = field(name, ty);
    annotated.annotations.push(annotation.to_string());
    annotated
}

fn struct_config(type_name: &str, derives: Vec<&str>, fields: Vec<StructField>) -> StructConfig {
    StructConfig {
        struct_name: type_name.to_string(),
        fields,
        rust_derives: derives.into_iter().map(String::from).collect(),
        ..Default::default()
    }
}

/// The loaded plugin's output for a struct `config`.
fn transform(
    manager: &mut OutputRulePluginManager,
    config: &StructConfig,
) -> Result<OutputRulePluginOutput, EvenframeError> {
    let input = OutputRulePluginInput::Struct {
        pipeline: "Both".to_string(),
        generator: "macroforge".to_string(),
        config,
    };
    let mut outputs = manager.transform(&input)?;
    assert_eq!(outputs.len(), 1, "one plugin is loaded");
    Ok(outputs.remove(0).1)
}

// ============================================================================
// Plugin loading
// ============================================================================

#[test]
fn decimal_override_plugin_loads() {
    let _pm = create_plugin_manager();
}

#[test]
fn decimal_override_missing_wasm_errors_at_load() {
    let mut plugins = BTreeMap::new();
    plugins.insert(
        "missing".to_string(),
        OutputRulePluginConfig {
            path: ".evenframe/plugins/does_not_exist.wasm".to_string(),
        },
    );
    let result = OutputRulePluginManager::new(&plugins, &testground_root());
    assert!(result.is_err(), "missing WASM file must fail at load");
}

// ============================================================================
// Decimal + Serialize → @bigdecimal annotation
// ============================================================================

#[test]
fn decimal_field_gets_bigdecimal_annotation_when_serialize_derived() {
    let mut pm = create_plugin_manager();
    let input = struct_config(
        "Payment",
        vec!["Debug", "Clone", "Serialize", "Deserialize"],
        vec![
            field("id", "String"),
            field("amount", "Decimal"),
            field("currency", "String"),
        ],
    );

    let output = transform(&mut pm, &input).expect("plugin call must succeed");
    assert!(
        output.error.is_none(),
        "plugin reported error: {:?}",
        output.error
    );

    let amount_annotations = output
        .field_overrides
        .get("amount")
        .map(|fo| fo.annotations.clone())
        .unwrap_or_default();
    assert!(
        amount_annotations
            .iter()
            .any(|annotation| annotation == "@bigdecimal"),
        "expected @bigdecimal on `amount`; got: {:?}",
        amount_annotations
    );

    assert!(
        !output.field_overrides.contains_key("id"),
        "non-Decimal fields must not be overridden; got: {:?}",
        output.field_overrides.keys().collect::<Vec<_>>()
    );
    assert!(!output.field_overrides.contains_key("currency"));
}

#[test]
fn decimal_field_is_untouched_without_serialize() {
    let mut pm = create_plugin_manager();
    let input = struct_config(
        "InternalPayment",
        vec!["Debug", "Clone"], // no Serialize
        vec![field("amount", "Decimal"), field("note", "String")],
    );

    let output = transform(&mut pm, &input).expect("plugin call must succeed");
    assert!(
        output.field_overrides.is_empty(),
        "plugin must not annotate anything without Serialize; got: {:?}",
        output.field_overrides
    );
    assert!(output.type_override.annotations.is_empty());
}

#[test]
fn non_decimal_field_is_untouched_even_with_serialize() {
    let mut pm = create_plugin_manager();
    let input = struct_config(
        "User",
        vec!["Debug", "Serialize"],
        vec![field("name", "String"), field("age", "I32")],
    );

    let output = transform(&mut pm, &input).expect("plugin call must succeed");
    assert!(
        output.field_overrides.is_empty(),
        "plugin must not touch non-Decimal fields; got: {:?}",
        output.field_overrides
    );
}

// ============================================================================
// Internal field markers
// ============================================================================

#[test]
fn internal_annotated_field_gets_stripped_marker() {
    let mut pm = create_plugin_manager();
    let input = struct_config(
        "AuditLog",
        vec!["Debug"],
        vec![
            field("message", "String"),
            field_with_annotation("internal_id", "String", "@internal"),
        ],
    );

    let output = transform(&mut pm, &input).expect("plugin call must succeed");

    let internal_annotations = output
        .field_overrides
        .get("internal_id")
        .map(|fo| fo.annotations.clone())
        .unwrap_or_default();
    assert!(
        internal_annotations
            .iter()
            .any(|annotation| annotation == "@internal_stripped"),
        "expected @internal_stripped on `internal_id`; got: {:?}",
        internal_annotations
    );
    assert!(!output.field_overrides.contains_key("message"));
}

// ============================================================================
// Type-level annotation surfaces when any field-level override fires
// ============================================================================

#[test]
fn type_level_annotation_appears_when_any_override_fires() {
    let mut pm = create_plugin_manager();
    let input = struct_config(
        "Order",
        vec!["Serialize"],
        vec![field("total", "Decimal"), field("note", "String")],
    );

    let output = transform(&mut pm, &input).expect("plugin call must succeed");

    assert!(
        output
            .type_override
            .annotations
            .iter()
            .any(|annotation| annotation == "@decimal_override_applied"),
        "expected type-level marker; got: {:?}",
        output.type_override.annotations
    );
}

#[test]
fn type_level_annotation_absent_when_no_override_fires() {
    let mut pm = create_plugin_manager();
    let input = struct_config("Empty", vec!["Debug"], vec![field("name", "String")]);

    let output = transform(&mut pm, &input).expect("plugin call must succeed");
    assert!(output.type_override.annotations.is_empty());
    assert!(output.field_overrides.is_empty());
}

// ============================================================================
// Stability
// ============================================================================

#[test]
fn plugin_is_stable_across_repeated_calls() {
    let mut pm = create_plugin_manager();
    let input = struct_config("Widget", vec!["Serialize"], vec![field("price", "Decimal")]);

    let first = transform(&mut pm, &input).expect("first call");
    for _ in 0..10 {
        let again = transform(&mut pm, &input).expect("repeat call");
        assert_eq!(
            first
                .field_overrides
                .get("price")
                .map(|field_override| field_override.annotations.clone()),
            again
                .field_overrides
                .get("price")
                .map(|field_override| field_override.annotations.clone()),
        );
    }
}

#[test]
fn empty_struct_returns_empty_output() {
    let mut pm = create_plugin_manager();
    let input = struct_config("Blank", vec![], vec![]);
    let output = transform(&mut pm, &input).expect("empty input must succeed");

    assert!(output.error.is_none());
    assert!(output.field_overrides.is_empty());
    assert!(output.type_override.annotations.is_empty());
    assert!(output.type_override.macroforge_derives.is_empty());
    assert!(output.type_override.events.is_empty());
    assert!(output.type_override.permissions.is_none());
}
