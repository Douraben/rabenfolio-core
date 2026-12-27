use proptest::prelude::*;
use raben_core::changeset::{
    ABSENT_SENTINEL, ChangeOp, ChangeSetManager, ChangeSetStatus, accept_with_journal,
    acquire_workspace_lock, build_diff_view, rebase_changeset, recover_incomplete_journals,
    split_changeset,
};
use raben_core::doc_md::md_get_outline;
use raben_core::error::{ErrorCode, RabenError, WarningCode};
use raben_core::snapshot::{FASTCDC_THRESHOLD_BYTES, SnapshotStore, fastcdc_chunk_slices};
use raben_core::workspace::config::SnapshotConfig;
use raben_core::workspace::trust::TrustStore;
use raben_core::workspace::{OpenMode, Workspace};

fn open_ws(dir: &std::path::Path) -> Workspace {
    Workspace::init(dir).unwrap();
    let trust = TrustStore::empty(dir.join(".raben/trust-test.json"));
    Workspace::open_with_trust_store(dir, OpenMode::Cli, &trust, &[])
        .unwrap()
        .0
}

#[test]
fn fastcdc_chunks_large_files_and_manifest_tolerates_truncated_tail() {
    let small = vec![42u8; 1024];
    assert_eq!(fastcdc_chunk_slices(&small).len(), 1);

    let big_len = FASTCDC_THRESHOLD_BYTES + 2 * 1024 * 1024;
    let big: Vec<u8> = (0..big_len)
        .map(|i| (i.wrapping_mul(31) & 0xFF) as u8)
        .collect();
    let chunks = fastcdc_chunk_slices(&big);
    assert!(chunks.len() > 1, "expected FastCDC to split > 8 MiB file");
    let reconstructed: usize = chunks.iter().map(|c| c.len()).sum();
    assert_eq!(reconstructed, big.len());

    let tmp = tempfile::tempdir().unwrap();
    let ws = open_ws(tmp.path());
    std::fs::write(ws.root().join("a.csv"), "k,v\n1,2\n").unwrap();
    let store = SnapshotStore::open(ws.root());
    let snap = store.capture_pair(&ws, "a.csv", None, "test").unwrap();
    assert_eq!(snap.chunks.len(), 1);

    // Append a corrupt truncated trailing line to manifest.jsonl.
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(store.manifest_path())
        .unwrap();
    f.write_all(b"{\"version\":1,\"snapshot_id\":\"trunc")
        .unwrap();

    let listed = store.list(None, 10);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].snapshot_id, snap.snapshot_id);
}

#[test]
fn snapshot_gc_always_keeps_latest_one_per_file() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = open_ws(tmp.path());
    std::fs::write(ws.root().join("doc.md"), "v1").unwrap();
    let store = SnapshotStore::open(ws.root());
    let s1 = store.capture_pair(&ws, "doc.md", None, "v1").unwrap();

    let cfg = SnapshotConfig {
        zstd_level: 3,
        max_versions_per_file: 0,
        max_total_bytes: 0,
        min_retention_days: 0,
    };
    let removed = store.gc(&cfg).unwrap();
    assert_eq!(removed, 0);
    let listed = store.list(Some("doc.md"), 10);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].snapshot_id, s1.snapshot_id);
}

#[test]
fn toctou_absent_sentinel_and_rev_conflict_and_blob_invalidation() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = open_ws(tmp.path());
    let mgr = ChangeSetManager::open(ws.root());

    // Stage creation of a brand-new file -> base_hashes records "absent".
    let cs = mgr
        .create_or_append(
            ws.root(),
            "cs_new",
            "agent-1",
            "create report",
            None,
            ChangeOp {
                op_id: "op1".into(),
                path: "new.md".into(),
                kind: "file_write".into(),
                is_delete: false,
                content: Some("# New\n".into()),
                blob_rel_path: None,
                meta_path: None,
                meta_content: None,
                section_id: None,
                expected_section_sha: None,
                patch_content: None,
                depends_on: vec![],
                invalidated: false,
            },
        )
        .unwrap();
    assert_eq!(cs.base_hashes["new.md"], ABSENT_SENTINEL);

    // Optimistic rev conflict.
    assert_eq!(
        mgr.create_or_append(
            ws.root(),
            "cs_new",
            "agent-1",
            "stale rev",
            Some(999),
            ChangeOp {
                op_id: "op2".into(),
                path: "other.md".into(),
                kind: "file_write".into(),
                is_delete: false,
                content: Some("x".into()),
                blob_rel_path: None,
                meta_path: None,
                meta_content: None,
                section_id: None,
                expected_section_sha: None,
                patch_content: None,
                depends_on: vec![],
                invalidated: false,
            },
        )
        .unwrap_err()
        .code,
        ErrorCode::ERR_CHANGESET_REV_CONFLICT
    );

    // Actor mismatch on discard.
    assert_eq!(
        mgr.discard("cs_new", "agent-2").unwrap_err().code,
        ErrorCode::ERR_CHANGESET_ACTOR_MISMATCH
    );

    // External actor creates new.md before Accept -> TOCTOU caught as ERR_CHANGESET_STALE.
    std::fs::write(ws.root().join("new.md"), "external").unwrap();
    assert_eq!(
        accept_with_journal(&mgr, &ws, "cs_new", None)
            .unwrap_err()
            .code,
        ErrorCode::ERR_CHANGESET_STALE
    );
    assert_eq!(
        mgr.get_status("cs_new").unwrap().status,
        ChangeSetStatus::Stale
    );

    // Modifying upstream input invalidates dependent blob_output.
    std::fs::write(ws.root().join("data.csv"), "a\n1\n").unwrap();
    mgr.create_or_append(
        ws.root(),
        "cs_blob",
        "agent-1",
        "build deck",
        None,
        ChangeOp {
            op_id: "deck_op".into(),
            path: "deck.html".into(),
            kind: "blob_output".into(),
            is_delete: false,
            content: Some("<html></html>".into()),
            blob_rel_path: None,
            meta_path: None,
            meta_content: None,
            section_id: None,
            expected_section_sha: None,
            patch_content: None,
            depends_on: vec!["data.csv".into()],
            invalidated: false,
        },
    )
    .unwrap();
    mgr.create_or_append(
        ws.root(),
        "cs_blob",
        "agent-1",
        "edit csv",
        None,
        ChangeOp {
            op_id: "csv_op".into(),
            path: "data.csv".into(),
            kind: "file_write".into(),
            is_delete: false,
            content: Some("a\n2\n".into()),
            blob_rel_path: None,
            meta_path: None,
            meta_content: None,
            section_id: None,
            expected_section_sha: None,
            patch_content: None,
            depends_on: vec![],
            invalidated: false,
        },
    )
    .unwrap();
    assert!(mgr.get_status("cs_blob").unwrap().operations[0].invalidated);
    assert_eq!(
        accept_with_journal(&mgr, &ws, "cs_blob", None)
            .unwrap_err()
            .code,
        ErrorCode::ERR_CHANGESET_BLOB_INVALIDATED
    );
}

#[test]
fn lock_timeout_returns_err_workspace_locked() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = open_ws(tmp.path());
    let _held = acquire_workspace_lock(ws.root(), 500).unwrap();
    let err = acquire_workspace_lock(ws.root(), 40).unwrap_err();
    assert_eq!(err.code, ErrorCode::ERR_WORKSPACE_LOCKED);
}

#[test]
fn markdown_rebase_and_split_dependency_warning_and_diff_view() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = open_ws(tmp.path());
    let mgr = ChangeSetManager::open(ws.root());

    let orig = "# One\n\nAlpha.\n\n# Two\n\nBeta.\n";
    std::fs::write(ws.root().join("report.md"), orig).unwrap();
    let outline = md_get_outline(orig);
    let sec_two_sha = outline.sections[1].section_sha.clone();

    mgr.create_or_append(
        ws.root(),
        "cs_rb",
        "agent-1",
        "patch section two",
        None,
        ChangeOp {
            op_id: "op1".into(),
            path: "report.md".into(),
            kind: "md_patch".into(),
            is_delete: false,
            content: Some("# One\n\nAlpha.\n\n# Two\n\nBeta v2.\n".into()),
            blob_rel_path: None,
            meta_path: None,
            meta_content: None,
            section_id: Some("h1:two#0".into()),
            expected_section_sha: Some(sec_two_sha),
            patch_content: Some("# Two\n\nBeta v2.\n".into()),
            depends_on: vec![],
            invalidated: false,
        },
    )
    .unwrap();

    // Non-overlapping external edit touches section # One only.
    std::fs::write(
        ws.root().join("report.md"),
        "# One\n\nAlpha EXTERNAL.\n\n# Two\n\nBeta.\n",
    )
    .unwrap();
    let rebased = rebase_changeset(&mgr, &ws, "cs_rb").unwrap();
    assert_eq!(rebased.status, ChangeSetStatus::Pending);
    let (accepted, _) = accept_with_journal(&mgr, &ws, "cs_rb", None).unwrap();
    assert_eq!(accepted.status, ChangeSetStatus::Accepted);
    let final_md = std::fs::read_to_string(ws.root().join("report.md")).unwrap();
    assert!(final_md.contains("Alpha EXTERNAL."));
    assert!(final_md.contains("Beta v2."));

    // Split warning and strict error when excluding upstream dependency.
    mgr.create_or_append(
        ws.root(),
        "cs_sp",
        "agent-1",
        "split test",
        None,
        ChangeOp {
            op_id: "up".into(),
            path: "up.csv".into(),
            kind: "file_write".into(),
            is_delete: false,
            content: Some("a\n1\n".into()),
            blob_rel_path: None,
            meta_path: None,
            meta_content: None,
            section_id: None,
            expected_section_sha: None,
            patch_content: None,
            depends_on: vec![],
            invalidated: false,
        },
    )
    .unwrap();
    mgr.create_or_append(
        ws.root(),
        "cs_sp",
        "agent-1",
        "split test",
        None,
        ChangeOp {
            op_id: "down".into(),
            path: "down.html".into(),
            kind: "blob_output".into(),
            is_delete: false,
            content: Some("<script>x()</script>\u{200B}https://ext.example".into()),
            blob_rel_path: None,
            meta_path: None,
            meta_content: None,
            section_id: None,
            expected_section_sha: None,
            patch_content: None,
            depends_on: vec!["up.csv".into()],
            invalidated: false,
        },
    )
    .unwrap();

    // Diff detects zero-width U+200B, script hit, external URL, and provenance.
    let diff = build_diff_view(&ws, &mgr.get_status("cs_sp").unwrap());
    assert!(diff.script_hits >= 1);
    assert!(diff.external_url_hits >= 1);
    assert!(
        diff.suspicious_chars
            .iter()
            .any(|c| c.codepoint == "U+200B")
    );
    assert_eq!(diff.provenance_ops, vec!["down"]);

    // Strict split blocks excluding upstream.
    assert_eq!(
        split_changeset(&mgr, "cs_sp", &["up.csv"], true)
            .unwrap_err()
            .code,
        ErrorCode::ERR_CHANGESET_DEPENDENT_STALE
    );
    let (_, child, warns) = split_changeset(&mgr, "cs_sp", &["up.csv"], false).unwrap();
    assert!(
        warns
            .iter()
            .any(|w| w.code == WarningCode::W_FORMULA_DEPENDENT_STALE)
    );
    assert_eq!(child.operations.len(), 1);
}

#[test]
fn accept_deduplicates_multiple_edits_to_same_file_and_blocks_tampered_control_path() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = open_ws(tmp.path());
    let mgr = ChangeSetManager::open(ws.root());
    std::fs::write(ws.root().join("notes.md"), "v0\n").unwrap();

    for (idx, body) in ["v1\n", "v2\n"].iter().enumerate() {
        mgr.create_or_append(
            ws.root(),
            "cs_dup",
            "agent-1",
            "multi edit same file",
            None,
            ChangeOp {
                op_id: format!("op_{idx}"),
                path: "notes.md".into(),
                kind: "file_write".into(),
                is_delete: false,
                content: Some((*body).into()),
                blob_rel_path: None,
                meta_path: None,
                meta_content: None,
                section_id: None,
                expected_section_sha: None,
                patch_content: None,
                depends_on: vec![],
                invalidated: false,
            },
        )
        .unwrap();
    }
    let (accepted, _) = accept_with_journal(&mgr, &ws, "cs_dup", None).unwrap();
    assert_eq!(accepted.status, ChangeSetStatus::Accepted);
    assert_eq!(
        std::fs::read_to_string(ws.root().join("notes.md")).unwrap(),
        "v2\n"
    );

    // Tampered changeset.json pointing to .git/hooks/pre-commit must be rejected at accept time.
    mgr.create_or_append(
        ws.root(),
        "cs_evil",
        "agent-1",
        "evil",
        None,
        ChangeOp {
            op_id: "e1".into(),
            path: ".git/hooks/pre-commit".into(),
            kind: "file_write".into(),
            is_delete: false,
            content: Some("#!/bin/sh\n".into()),
            blob_rel_path: None,
            meta_path: None,
            meta_content: None,
            section_id: None,
            expected_section_sha: None,
            patch_content: None,
            depends_on: vec![],
            invalidated: false,
        },
    )
    .unwrap();
    let err = accept_with_journal(&mgr, &ws, "cs_evil", None).unwrap_err();
    assert_eq!(err.code, ErrorCode::ERR_PATH_ESCAPE);
    assert_eq!(
        err.details.get("reason").and_then(|v| v.as_str()),
        Some("protected_control_path")
    );
}

#[test]
fn diff_switches_to_large_table_mode_for_over_1000_rows() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = open_ws(tmp.path());
    let mgr = ChangeSetManager::open(ws.root());

    let mut old_csv = String::from("id,val\n");
    let mut new_csv = String::from("id,val,extra\n");
    for i in 0..1_050 {
        old_csv.push_str(&format!("{i},{i}\n"));
        new_csv.push_str(&format!("{i},{},ok\n", i + 1));
    }
    std::fs::write(ws.root().join("big.csv"), old_csv).unwrap();

    let cs = mgr
        .create_or_append(
            ws.root(),
            "cs_big",
            "agent-1",
            "big csv edit",
            None,
            ChangeOp {
                op_id: "b1".into(),
                path: "big.csv".into(),
                kind: "file_write".into(),
                is_delete: false,
                content: Some(new_csv),
                blob_rel_path: None,
                meta_path: None,
                meta_content: None,
                section_id: None,
                expected_section_sha: None,
                patch_content: None,
                depends_on: vec![],
                invalidated: false,
            },
        )
        .unwrap();

    let diff = build_diff_view(&ws, &cs);
    assert_eq!(diff.large_table_diffs.len(), 1);
    assert_eq!(diff.large_table_diffs[0].added_columns, vec!["extra"]);
    assert_eq!(diff.large_table_diffs[0].sample_diff_rows.len(), 100);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    #[test]
    fn proptest_crash_injection_between_renames_always_rolls_forward_atomically(
        crash_after in 0usize..3usize
    ) {
        let tmp = tempfile::tempdir().unwrap();
        let ws = open_ws(tmp.path());
        let mgr = ChangeSetManager::open(ws.root());

        std::fs::write(ws.root().join("sales.csv"), "k,v\n1,10\n").unwrap();
        std::fs::create_dir_all(ws.root().join(".raben/meta/sheets")).unwrap();
        std::fs::write(
            ws.root().join(".raben/meta/sheets/sales.csv.meta.json"),
            "{\"version\":1,\"old\":true}\n",
        ).unwrap();

        mgr.create_or_append(
            ws.root(),
            "cs_crash",
            "agent-1",
            "pair update",
            None,
            ChangeOp {
                op_id: "p1".into(),
                path: "sales.csv".into(),
                kind: "file_write".into(),
                is_delete: false,
                content: Some("k,v\n1,99\n".into()),
                blob_rel_path: None,
            meta_path: Some(".raben/meta/sheets/sales.csv.meta.json".into()),
                meta_content: Some("{\"version\":1,\"new\":true}\n".into()),
                section_id: None,
                expected_section_sha: None,
                patch_content: None,
                depends_on: vec![],
                invalidated: false,
            },
        ).unwrap();
        mgr.create_or_append(
            ws.root(),
            "cs_crash",
            "agent-1",
            "pair update",
            None,
            ChangeOp {
                op_id: "p2".into(),
                path: "summary.md".into(),
                kind: "file_write".into(),
                is_delete: false,
                content: Some("# Updated Summary\n".into()),
                blob_rel_path: None,
            meta_path: None,
                meta_content: None,
                section_id: None,
                expected_section_sha: None,
                patch_content: None,
                depends_on: vec![],
                invalidated: false,
            },
        ).unwrap();

        let hook = |idx: usize| -> Result<(), RabenError> {
            if idx == crash_after {
                Err(RabenError::new(ErrorCode::ERR_WORKSPACE_LOCKED, "simulated crash"))
            } else {
                Ok(())
            }
        };
        let _ = accept_with_journal(&mgr, &ws, "cs_crash", Some(&hook));

        let recoveries = recover_incomplete_journals(&mgr, &ws).unwrap();
        prop_assert_eq!(recoveries.len(), 1);
        prop_assert_eq!(&recoveries[0].action, "rolled_forward");
        prop_assert_eq!(mgr.get_status("cs_crash").unwrap().status, ChangeSetStatus::Accepted);
        prop_assert_eq!(std::fs::read_to_string(ws.root().join("sales.csv")).unwrap(), "k,v\n1,99\n");
        prop_assert!(std::fs::read_to_string(ws.root().join(".raben/meta/sheets/sales.csv.meta.json")).unwrap().contains("\"new\":true"));
        prop_assert_eq!(std::fs::read_to_string(ws.root().join("summary.md")).unwrap(), "# Updated Summary\n");
    }
}

#[test]
fn diff_view_deduplicates_files_scans_patch_and_reports_large_table_deltas() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = open_ws(tmp.path());
    let mgr = ChangeSetManager::open(ws.root());

    let mut old_csv = String::from("id,amount\n");
    let mut new_csv = String::from("id,amount,extra\n");
    for i in 1..=1_005 {
        old_csv.push_str(&format!("{i},{}\n", i));
        new_csv.push_str(&format!("{i},{},ok\n", i * 2));
    }
    std::fs::write(ws.root().join("big.csv"), &old_csv).unwrap();
    std::fs::create_dir_all(ws.root().join(".raben/meta/sheets")).unwrap();
    std::fs::write(
        ws.root().join(".raben/meta/sheets/big.csv.meta.json"),
        serde_json::json!({
            "version": 1,
            "source_path": "big.csv",
            "cell_formulas": { "B2": "=1" },
            "column_formulas": {}
        })
        .to_string(),
    )
    .unwrap();

    mgr.create_or_append(
        ws.root(),
        "cs_rich_diff",
        "agent-1",
        "rich diff test",
        None,
        ChangeOp {
            op_id: "op1".into(),
            path: "big.csv".into(),
            kind: "file_write".into(),
            is_delete: false,
            content: Some(new_csv),
            blob_rel_path: None,
            meta_path: Some(".raben/meta/sheets/big.csv.meta.json".into()),
            meta_content: Some(
                serde_json::json!({
                    "version": 1,
                    "source_path": "big.csv",
                    "cell_formulas": { "B2": "=2" },
                    "column_formulas": { "amount": "=A*2" }
                })
                .to_string(),
            ),
            section_id: None,
            expected_section_sha: None,
            patch_content: Some("<script>bad()</script>\u{202E}https://evil.example".into()),
            depends_on: vec![],
            invalidated: false,
        },
    )
    .unwrap();
    // Second op targeting the same path verifies deduplicated file_count.
    mgr.create_or_append(
        ws.root(),
        "cs_rich_diff",
        "agent-1",
        "rich diff test",
        None,
        ChangeOp {
            op_id: "op2".into(),
            path: "big.csv".into(),
            kind: "blob_output".into(),
            is_delete: false,
            content: None,
            blob_rel_path: Some("blobs/preview.html".into()),
            meta_path: None,
            meta_content: None,
            section_id: None,
            expected_section_sha: None,
            patch_content: None,
            depends_on: vec!["big.csv".into()],
            invalidated: false,
        },
    )
    .unwrap();

    let diff = build_diff_view(&ws, &mgr.get_status("cs_rich_diff").unwrap());
    assert_eq!(diff.file_count, 1);
    assert!(diff.script_hits >= 1);
    assert!(diff.external_url_hits >= 1);
    assert!(
        diff.suspicious_chars
            .iter()
            .any(|c| c.codepoint == "U+202E")
    );
    assert_eq!(diff.blob_sources.len(), 1);
    assert_eq!(diff.blob_sources[0].source_preview, "blobs/preview.html");
    assert_eq!(diff.large_table_diffs.len(), 1);
    let lt = &diff.large_table_diffs[0];
    assert_eq!(lt.added_columns, vec!["extra"]);
    assert!(!lt.numeric_deltas.is_empty());
    assert_eq!(lt.sidecar_formula_deltas.len(), 2);
}
