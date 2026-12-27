#[cfg(unix)]
mod unix_tests {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    use raben_core::error::ErrorCode;
    use raben_ipc::{
        IpcClient, IpcEvent, IpcServer, load_live_session, session_file_path,
        try_notify_workspace_in_dir, workspace_hash12,
    };

    #[test]
    fn ipc_enforces_private_dir_first_frame_auth_and_event_delivery() {
        let ws_dir = tempfile::tempdir().unwrap();
        let run_dir = tempfile::tempdir().unwrap();

        let server = IpcServer::bind(ws_dir.path(), run_dir.path()).unwrap();

        // Session file lives strictly outside the workspace with 0600 mode.
        assert!(!server.session_path().starts_with(ws_dir.path()));
        let dir_mode = std::fs::metadata(run_dir.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        let sess_mode = std::fs::metadata(server.session_path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(sess_mode, 0o600);

        // Wrong token must fail with ERR_IPC_UNAUTHORIZED.
        let endpoint = std::path::PathBuf::from(&server.session().endpoint);
        let err = IpcClient::connect_with_token(&endpoint, "rk_live_wrong_token")
            .err()
            .expect("expected unauthorized error");
        assert_eq!(err.code, ErrorCode::ERR_IPC_UNAUTHORIZED);
        assert!(
            err.message.contains("invalid IPC auth token"),
            "unexpected auth err message: {}",
            err.message
        );

        // Valid token succeeds ping + event delivery.
        let mut client = IpcClient::connect_session(server.session()).unwrap();
        client.ping().unwrap();
        drop(client);
        let ev = IpcEvent::ChangesetCreated {
            changeset_id: "cs_123".to_string(),
            summary: "Update Q4 report".to_string(),
            op_count: 2,
        };
        assert!(try_notify_workspace_in_dir(
            ws_dir.path(),
            run_dir.path(),
            &ev
        ));
        let received = server
            .recv_event_timeout(Duration::from_secs(2))
            .expect("expected IPC event");
        assert_eq!(received, ev);

        let sp = server.session_path().to_path_buf();
        drop(server);
        assert!(!sp.exists(), "session file should be cleaned on drop");
    }

    #[test]
    fn ipc_cleans_stale_dead_pid_session() {
        let ws_dir = tempfile::tempdir().unwrap();
        let run_dir = tempfile::tempdir().unwrap();
        let hash = workspace_hash12(ws_dir.path());
        let stale_path = session_file_path(run_dir.path(), &hash);
        std::fs::write(
            &stale_path,
            serde_json::json!({
                "protocol_version": 1,
                "pid": 99999999u32,
                "started_at": "0",
                "workspace": ws_dir.path().to_string_lossy(),
                "endpoint": "/tmp/does-not-exist.sock",
                "auth_token": "rk_live_dead"
            })
            .to_string(),
        )
        .unwrap();

        // World-readable 0644 session file must be ignored.
        std::fs::set_permissions(&stale_path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(load_live_session(ws_dir.path(), run_dir.path()).is_none());
        assert!(stale_path.exists());

        // 0600 dead-PID session file is safely cleaned up.
        std::fs::set_permissions(&stale_path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(load_live_session(ws_dir.path(), run_dir.path()).is_none());
        assert!(!stale_path.exists());
    }
}

#[test]
fn windows_pipe_name_and_user_only_sddl_format() {
    use raben_ipc::{windows_pipe_name, windows_user_only_sddl};
    assert_eq!(
        windows_pipe_name("S-1-5-21-1000", "a91c4e02f31b"),
        r"\\.\pipe\raben-S-1-5-21-1000-a91c4e02f31b"
    );
    assert_eq!(
        windows_user_only_sddl("S-1-5-21-1000"),
        "D:P(A;;GA;;;S-1-5-21-1000)"
    );
}
