use std::collections::HashSet;

use raben_core::error::{ErrorCode, RabenError, WarningCode};
use raben_core::schema::{
    SchemaStatus, VersionedJsonDoc, migrate_comment_doc_in_memory, migrate_sheet_sidecar_in_memory,
    serialize_deterministic_json,
};
use raben_core::tools::ToolRegistry;

#[test]
fn error_and_warning_code_counts_match_contract_02() {
    assert_eq!(ErrorCode::ALL.len(), 27);
    assert_eq!(WarningCode::ALL.len(), 7);

    let err_names: HashSet<&str> = ErrorCode::ALL.iter().map(|c| c.as_str()).collect();
    assert_eq!(err_names.len(), 27);
    let warn_names: HashSet<&str> = WarningCode::ALL.iter().map(|w| w.as_str()).collect();
    assert_eq!(warn_names.len(), 7);

    let env = RabenError::new(ErrorCode::ERR_CHANGESET_STALE, "stale file")
        .with_detail("path", "report.md")
        .to_envelope();
    assert!(!env.ok);
    assert!(!env.error.retryable);
    assert_eq!(env.error.code, ErrorCode::ERR_CHANGESET_STALE);

    assert!(ErrorCode::ERR_SQL_TIMEOUT.retryable());
    assert!(ErrorCode::ERR_WORKSPACE_LOCKED.retryable());
    assert!(ErrorCode::ERR_CHANGESET_REV_CONFLICT.retryable());
}

#[test]
fn tool_registry_exposes_17_tools_and_respects_policy() {
    let reg = ToolRegistry::builtin();
    assert_eq!(reg.all().len(), 17);

    let readonly_tools = reg.tools_for_policy(true, false);
    assert!(readonly_tools.iter().all(|t| !t.is_write));
    assert_eq!(readonly_tools.len(), 10);

    let auto_tools = reg.tools_for_policy(false, true);
    assert_eq!(auto_tools.len(), 17);
    assert!(
        auto_tools
            .iter()
            .filter(|t| t.is_write)
            .all(|t| t.annotations.destructive_hint)
    );

    let schema = reg.export_cli_schema(None);
    assert_eq!(schema["tools"].as_array().unwrap().len(), 17);
    assert_eq!(schema["error_codes"].as_array().unwrap().len(), 27);
    assert_eq!(schema["warning_codes"].as_array().unwrap().len(), 7);
}

#[test]
fn open_core_crate_manifests_exclude_branding_and_have_no_gui_or_license_deps() {
    let cargo_toml = include_str!("../Cargo.toml");
    assert!(cargo_toml.contains("exclude = [\"../../assets/branding/**\"]"));
    assert!(cargo_toml.contains("doc_md = ["));
    assert!(cargo_toml.contains("formula = []"));
    for forbidden in ["tauri", "ed25519", "watermark", "webkit"] {
        assert!(
            !cargo_toml.to_ascii_lowercase().contains(forbidden),
            "raben-core must not depend on {forbidden}"
        );
    }
}

#[test]
fn schema_migrates_sheet_v0_and_preserves_unknown_fields() {
    let raw = include_str!("fixtures/schema/sheet_v0.json");
    let mut doc: VersionedJsonDoc = serde_json::from_str(raw).unwrap();
    let status = migrate_sheet_sidecar_in_memory(&mut doc);
    assert_eq!(status, SchemaStatus::MigratedInMemory { from: 0, to: 1 });
    assert_eq!(doc.version, 1);

    let cols = doc.fields["derived_columns"].as_array().unwrap();
    assert!(cols[0].get("expr_sql").is_none());
    assert_eq!(
        cols[0]["legacy_expr_sql"].as_str(),
        Some("(revenue - cost) / revenue")
    );
    assert_eq!(doc.fields["future_vendor_hint"]["kept"], true);
}

#[test]
fn schema_migrates_comment_v0_to_w3c_text_quote_selector() {
    let raw = include_str!("fixtures/schema/comment_v0.json");
    let mut doc: VersionedJsonDoc = serde_json::from_str(raw).unwrap();
    let status = migrate_comment_doc_in_memory(&mut doc);
    assert_eq!(status, SchemaStatus::MigratedInMemory { from: 0, to: 1 });

    let anchor = &doc.fields["comments"][0]["anchor"];
    assert!(anchor.get("quote").is_none());
    assert_eq!(anchor["exact"], "Q4 Executive Summary");
    assert_eq!(anchor["type"], "TextQuoteSelector");
    assert_eq!(doc.fields["custom_ext"], "preserve-me");
}

#[test]
fn schema_high_version_is_readonly_and_deterministic_json_sorts_keys() {
    let high_raw = include_str!("fixtures/schema/high_version_v99.json");
    let mut high_doc: VersionedJsonDoc = serde_json::from_str(high_raw).unwrap();
    let status = migrate_sheet_sidecar_in_memory(&mut high_doc);
    assert_eq!(
        status,
        SchemaStatus::ReadOnlyHigherVersion {
            found: 99,
            supported: 1
        }
    );
    assert!(status.is_read_only());
    assert_eq!(high_doc.version, 99);
    assert_eq!(high_doc.fields["new_v99_feature"], "enabled");

    let unknown_raw = include_str!("fixtures/schema/unknown_fields.json");
    let unknown_doc: VersionedJsonDoc = serde_json::from_str(unknown_raw).unwrap();
    let out = serialize_deterministic_json(&unknown_doc).unwrap();
    let a_pos = out.find("\"a_field\"").unwrap();
    let z_pos = out.find("\"z_field\"").unwrap();
    assert!(a_pos < z_pos, "keys must be deterministically sorted");
    assert!(out.ends_with('\n'));
}
