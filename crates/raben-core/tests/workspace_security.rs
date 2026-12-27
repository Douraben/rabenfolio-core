use std::path::PathBuf;

use raben_core::error::{ErrorCode, WarningCode};
use raben_core::schema::SchemaStatus;
use raben_core::workspace::config::{RABEN_GITIGNORE_CONTENT, WritePolicy};
use raben_core::workspace::mounts::is_sensitive_root_path;
use raben_core::workspace::trust::TrustStore;
use raben_core::workspace::{OpenMode, Workspace};

#[test]
fn init_generates_gitignore_and_blocks_protected_control_paths() {
    let tmp = tempfile::tempdir().unwrap();
    Workspace::init(tmp.path()).unwrap();

    let gi = std::fs::read_to_string(tmp.path().join(".raben/.gitignore")).unwrap();
    assert_eq!(gi, RABEN_GITIGNORE_CONTENT);
    assert!(gi.contains("/changesets/"));
    assert!(gi.contains("/snapshots/"));
    assert!(gi.contains("/cache/"));

    let trust = TrustStore::empty(tmp.path().join("trust.json"));
    let (ws, warnings) =
        Workspace::open_with_trust_store(tmp.path(), OpenMode::Cli, &trust, &[]).unwrap();
    assert!(warnings.is_empty());

    // Normal business file write succeeds.
    assert!(ws.resolve_write("reports/q4.md").is_ok());

    // All 9 protected control paths must be unconditionally blocked.
    for blocked in [
        ".git/hooks/pre-commit",
        ".raben/workspace.toml",
        ".mcp.json",
        ".gitattributes",
        ".gitignore",
        ".cursor/mcp.json",
        ".claude/settings.json",
        ".vscode/tasks.json",
        ".github/workflows/ci.yml",
    ] {
        let err = ws.resolve_write(blocked).unwrap_err();
        assert_eq!(err.code, ErrorCode::ERR_PATH_ESCAPE, "path={blocked}");
        assert_eq!(
            err.details.get("reason").and_then(|v| v.as_str()),
            Some("protected_control_path"),
            "path={blocked}"
        );
    }
}

#[test]
fn blocks_parent_traversal_and_escaping_symlink() {
    let ws_dir = tempfile::tempdir().unwrap();
    let outside_dir = tempfile::tempdir().unwrap();
    let secret = outside_dir.path().join("secret.txt");
    std::fs::write(&secret, "top-secret").unwrap();

    Workspace::init(ws_dir.path()).unwrap();
    let trust = TrustStore::empty(ws_dir.path().join("trust.json"));
    let (ws, _) =
        Workspace::open_with_trust_store(ws_dir.path(), OpenMode::Cli, &trust, &[]).unwrap();

    assert_eq!(
        ws.resolve_read("../outside.txt").unwrap_err().code,
        ErrorCode::ERR_PATH_ESCAPE
    );
    assert_eq!(
        ws.resolve_write("../escape.md").unwrap_err().code,
        ErrorCode::ERR_PATH_ESCAPE
    );

    #[cfg(unix)]
    {
        let link = ws_dir.path().join("evil_link.txt");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        assert_eq!(
            ws.resolve_read("evil_link.txt").unwrap_err().code,
            ErrorCode::ERR_PATH_ESCAPE
        );
        assert_eq!(
            ws.resolve_write("evil_link.txt").unwrap_err().code,
            ErrorCode::ERR_PATH_ESCAPE
        );

        // In-workspace symlink pointing to a protected control path must also be blocked.
        let hooks_dir = ws_dir.path().join(".git/hooks");
        std::fs::create_dir_all(&hooks_dir).unwrap();
        let hook_file = hooks_dir.join("pre-commit");
        std::fs::write(&hook_file, "#!/bin/sh\n").unwrap();
        let bypass_link = ws_dir.path().join("innocent.md");
        std::os::unix::fs::symlink(&hook_file, &bypass_link).unwrap();
        let err = ws.resolve_write("innocent.md").unwrap_err();
        assert_eq!(err.code, ErrorCode::ERR_PATH_ESCAPE);
        assert_eq!(
            err.details.get("reason").and_then(|v| v.as_str()),
            Some("protected_control_path")
        );
    }
}

#[test]
fn untrusted_mcp_downgrades_auto_policy_from_config_and_cli() {
    let tmp = tempfile::tempdir().unwrap();
    let trust_dir = tempfile::tempdir().unwrap();
    let trust_file = trust_dir.path().join("trusted_workspaces.json");
    let raben_dir = tmp.path().join(".raben");
    std::fs::create_dir_all(&raben_dir).unwrap();
    std::fs::write(
        raben_dir.join("workspace.toml"),
        "version = 1\nwrite_policy = \"auto\"\n",
    )
    .unwrap();

    let mut trust = TrustStore::load(&trust_file).unwrap();
    let (ws_cfg, warn_cfg) = Workspace::open_with_trust_store(
        tmp.path(),
        OpenMode::Mcp {
            cli_write_mode: None,
        },
        &trust,
        &[],
    )
    .unwrap();
    assert_eq!(ws_cfg.effective_write_policy(), WritePolicy::Review);
    assert!(
        warn_cfg
            .iter()
            .any(|w| w.code == WarningCode::W_UNTRUSTED_AUTO_POLICY_DOWNGRADED)
    );

    let (ws_cli, warn_cli) = Workspace::open_with_trust_store(
        tmp.path(),
        OpenMode::Mcp {
            cli_write_mode: Some(WritePolicy::Auto),
        },
        &trust,
        &[],
    )
    .unwrap();
    assert_eq!(ws_cli.effective_write_policy(), WritePolicy::Review);
    assert!(
        warn_cli
            .iter()
            .any(|w| w.code == WarningCode::W_UNTRUSTED_AUTO_POLICY_DOWNGRADED)
    );

    // Trusting the workspace unlocks auto mode and writes mode 0600 on Unix.
    trust.add(tmp.path(), true).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&trust_file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let (ws_trusted, warn_trusted) = Workspace::open_with_trust_store(
        tmp.path(),
        OpenMode::Mcp {
            cli_write_mode: Some(WritePolicy::Auto),
        },
        &trust,
        &[],
    )
    .unwrap();
    assert_eq!(ws_trusted.effective_write_policy(), WritePolicy::Auto);
    assert!(warn_trusted.is_empty());
}

#[test]
fn external_mounts_require_trust_and_are_permanently_readonly() {
    let ws_dir = tempfile::tempdir().unwrap();
    let ext_dir = tempfile::tempdir().unwrap();
    let shared_csv = ext_dir.path().join("warehouse.csv");
    std::fs::write(&shared_csv, "id,val\n1,42\n").unwrap();

    let trust_dir = tempfile::tempdir().unwrap();
    let trust_file = trust_dir.path().join("trusted_workspaces.json");
    let raben_dir = ws_dir.path().join(".raben");
    std::fs::create_dir_all(&raben_dir).unwrap();
    std::fs::write(
        raben_dir.join("workspace.toml"),
        format!(
            "version = 1\n[mounts]\nshared = {:?}\n",
            ext_dir.path().to_string_lossy()
        ),
    )
    .unwrap();

    let mut trust = TrustStore::load(&trust_file).unwrap();
    let (ws_untrusted, warnings) =
        Workspace::open_with_trust_store(ws_dir.path(), OpenMode::Cli, &trust, &[]).unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w.code == WarningCode::W_UNTRUSTED_MOUNT_IGNORED)
    );
    assert_eq!(
        ws_untrusted
            .resolve_read("@shared/warehouse.csv")
            .unwrap_err()
            .code,
        ErrorCode::ERR_FILE_NOT_FOUND
    );

    // Authorize external mount.
    trust
        .allow_mount(ws_dir.path(), "shared", ext_dir.path())
        .unwrap();
    let (ws_trusted, warnings2) =
        Workspace::open_with_trust_store(ws_dir.path(), OpenMode::Cli, &trust, &[]).unwrap();
    assert!(warnings2.is_empty());
    assert!(
        ws_trusted
            .resolve_read("@shared/warehouse.csv")
            .unwrap()
            .as_path()
            .ends_with("warehouse.csv")
    );
    assert_eq!(
        ws_trusted
            .resolve_write("@shared/warehouse.csv")
            .unwrap_err()
            .code,
        ErrorCode::ERR_WRITE_MODE_READONLY
    );
}

#[test]
fn roots_list_blocks_sensitive_directories() {
    assert!(is_sensitive_root_path(&PathBuf::from("/")));
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        assert!(is_sensitive_root_path(&home));
        assert!(is_sensitive_root_path(&home.join(".ssh")));
        assert!(is_sensitive_root_path(&home.join(".aws")));
        assert!(is_sensitive_root_path(&home.join(".gnupg")));
        assert!(is_sensitive_root_path(&home.join(".config/raben")));
    }
}

#[test]
fn higher_version_workspace_toml_forces_readonly_and_preserves_extra() {
    let tmp = tempfile::tempdir().unwrap();
    let raben_dir = tmp.path().join(".raben");
    std::fs::create_dir_all(&raben_dir).unwrap();
    std::fs::write(
        raben_dir.join("workspace.toml"),
        "version = 99\nwrite_policy = \"auto\"\nfuture_flag = true\n",
    )
    .unwrap();

    let trust = TrustStore::empty(tmp.path().join("trust.json"));
    let (ws, _) = Workspace::open_with_trust_store(tmp.path(), OpenMode::Cli, &trust, &[]).unwrap();
    assert_eq!(
        ws.schema_status(),
        SchemaStatus::ReadOnlyHigherVersion {
            found: 99,
            supported: 1
        }
    );
    assert_eq!(ws.effective_write_policy(), WritePolicy::Readonly);
    assert_eq!(
        ws.config()
            .extra
            .get("future_flag")
            .and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(
        ws.resolve_write("report.md").unwrap_err().code,
        ErrorCode::ERR_WRITE_MODE_READONLY
    );
}
