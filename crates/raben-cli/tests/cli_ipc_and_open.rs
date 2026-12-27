#[cfg(unix)]
mod cli_ipc_tests {
    use std::process::Command;
    use std::time::Duration;

    use raben_core::snapshot::SnapshotStore;
    use raben_core::workspace::{OpenMode, Workspace};
    use raben_ipc::{IpcEvent, IpcServer};

    fn raben_bin() -> &'static str {
        env!("CARGO_BIN_EXE_raben")
    }

    #[test]
    fn cli_open_sends_workspace_focus_file_over_ipc() {
        let ws_tmp = tempfile::tempdir().unwrap();
        let rt_tmp = tempfile::tempdir().unwrap();
        Workspace::init(ws_tmp.path()).unwrap();
        let report_path = ws_tmp.path().join("reports").join("q4.md");
        std::fs::create_dir_all(report_path.parent().unwrap()).unwrap();
        std::fs::write(&report_path, "# Q4\n").unwrap();

        let server = IpcServer::bind(ws_tmp.path(), rt_tmp.path()).unwrap();
        let out = Command::new(raben_bin())
            .env("RABEN_IPC_RUNTIME_DIR", rt_tmp.path())
            .args(["open", report_path.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json["notified_live_desktop"], true);
        assert_eq!(json["focus_path"], "reports/q4.md");

        let ev = server
            .recv_event_timeout(Duration::from_secs(2))
            .expect("expected WorkspaceFocusFile IPC event");
        assert_eq!(
            ev,
            IpcEvent::WorkspaceFocusFile {
                path: "reports/q4.md".to_string()
            }
        );
    }

    #[test]
    fn cli_snapshot_restore_cascade_recalc_emits_ipc_notification() {
        let ws_tmp = tempfile::tempdir().unwrap();
        let rt_tmp = tempfile::tempdir().unwrap();
        Workspace::init(ws_tmp.path()).unwrap();
        let csv_path = ws_tmp.path().join("data.csv");
        std::fs::write(&csv_path, "item,val\na,10\n").unwrap();

        let (ws, _) = Workspace::open(ws_tmp.path(), OpenMode::Cli).unwrap();
        let store = SnapshotStore::open(ws.root());
        let snap = store
            .capture_pair(&ws, "data.csv", None, "before_edit")
            .unwrap();
        std::fs::write(&csv_path, "item,val\na,99\n").unwrap();

        let server = IpcServer::bind(ws_tmp.path(), rt_tmp.path()).unwrap();
        let out = Command::new(raben_bin())
            .env("RABEN_IPC_RUNTIME_DIR", rt_tmp.path())
            .args([
                "snapshot",
                "--workspace",
                ws_tmp.path().to_str().unwrap(),
                "restore",
                &snap.snapshot_id,
                "--cascade-recalc",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            std::fs::read_to_string(&csv_path).unwrap(),
            "item,val\na,10\n"
        );

        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json["notified_live_desktop"], true);
        let ev = server
            .recv_event_timeout(Duration::from_secs(2))
            .expect("expected FileExternalChanged IPC event");
        assert!(matches!(
            ev,
            IpcEvent::FileExternalChanged { path, .. } if path == "data.csv"
        ));
    }
}
