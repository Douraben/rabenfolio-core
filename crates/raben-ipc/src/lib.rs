//! Local `raben-ipc` NDJSON event bridge between `raben` CLI/MCP and desktop workbench
//! (Contract 02 §4; ADR-0010).
//!
//! Security invariants:
//! - Session files and auth tokens NEVER live inside the user workspace.
//! - Private runtime directories enforce `0700`, `st_uid == geteuid()`, and symlink rejection.
//! - Session files write via `O_CREAT | O_EXCL | O_NOFOLLOW` (`0600`) + atomic `rename`.
//! - First-frame `auth` is mandatory within `1 s`; invalid tokens return `ERR_IPC_UNAUTHORIZED`.

use std::io::Write;
#[cfg(unix)]
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use raben_core::error::{ErrorCode, RabenError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const IPC_PROTOCOL_VERSION: u32 = 1;
pub const AUTH_TIMEOUT: Duration = Duration::from_secs(1);
#[cfg(target_os = "macos")]
const MAX_SUN_PATH_BYTES: usize = 100;

/// Compute the 12-char lowercase hex SHA-256 prefix of a canonical workspace path.
pub fn workspace_hash12(ws_root: &Path) -> String {
    let canonical = std::fs::canonicalize(ws_root).unwrap_or_else(|_| ws_root.to_path_buf());
    let mut hasher = Sha256::new();
    hasher.update(canonical.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    hex[..12].to_string()
}

/// Generate a cryptographically random 32-byte auth token hex string (fails closed on RNG error).
pub fn generate_auth_token() -> Result<String, RabenError> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_IPC_UNAUTHORIZED,
            format!("OS CSPRNG unavailable for IPC token: {e}"),
        )
    })?;
    let hex: String = buf.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("rk_live_{hex}"))
}

fn current_iso_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

/// All 6 Contract 02 §4.3 IPC event types pushed over NDJSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum IpcEvent {
    #[serde(rename = "changeset.created")]
    ChangesetCreated {
        changeset_id: String,
        summary: String,
        op_count: usize,
    },
    #[serde(rename = "changeset.updated")]
    ChangesetUpdated {
        changeset_id: String,
        op_count: usize,
        rev: u64,
    },
    #[serde(rename = "changeset.resolved")]
    ChangesetResolved {
        changeset_id: String,
        status: String,
        rev: u64,
        resolved_by: String,
    },
    #[serde(rename = "changeset.recovered")]
    ChangesetRecovered {
        changeset_id: String,
        action: String,
    },
    #[serde(rename = "file.external_changed")]
    FileExternalChanged { path: String, sha256: String },
    #[serde(rename = "workspace.focus_file")]
    WorkspaceFocusFile { path: String },
}

/// NDJSON wire frame envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcFrame {
    Auth {
        token: String,
        protocol_version: u32,
    },
    AuthOk {
        protocol_version: u32,
    },
    AuthError {
        code: String,
        message: String,
    },
    Ping,
    Pong,
    Event {
        #[serde(flatten)]
        payload: IpcEvent,
    },
}

/// Machine-local runtime session descriptor stored OUTSIDE the workspace (`0600`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub protocol_version: u32,
    pub pid: u32,
    pub started_at: String,
    pub workspace: String,
    pub endpoint: String,
    pub auth_token: String,
}

/// Resolve the default user-private runtime directory (Contract 02 §4.1–§4.2).
pub fn default_runtime_dir() -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        if let Some(xdg) = std::env::var_os("XDG_RUNTIME_DIR") {
            return PathBuf::from(xdg).join("raben");
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        home.join(".cache").join("raben").join("run")
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        home.join("Library")
            .join("Caches")
            .join("dev.rabenfolio")
            .join("run")
    }
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("RabenFolio").join("run")
    }
}

/// Ensure `dir` exists as a real non-symlink directory owned by the current user with mode `0700`.
pub fn ensure_private_dir(dir: &Path) -> Result<(), RabenError> {
    if let Ok(meta) = std::fs::symlink_metadata(dir)
        && meta.file_type().is_symlink()
    {
        return Err(RabenError::new(
            ErrorCode::ERR_IPC_UNAUTHORIZED,
            format!("refusing symlinked IPC runtime dir: {}", dir.display()),
        ));
    }
    std::fs::create_dir_all(dir).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_IPC_UNAUTHORIZED,
            format!("failed to create IPC runtime dir {}: {e}", dir.display()),
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let meta = std::fs::symlink_metadata(dir).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_IPC_UNAUTHORIZED,
                format!("failed to stat IPC runtime dir: {e}"),
            )
        })?;
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            return Err(RabenError::new(
                ErrorCode::ERR_IPC_UNAUTHORIZED,
                "IPC runtime path is not a regular directory",
            ));
        }
        let euid = unsafe { libc::geteuid() };
        if meta.uid() != euid {
            return Err(RabenError::new(
                ErrorCode::ERR_IPC_UNAUTHORIZED,
                "IPC runtime directory owner does not match current euid",
            ));
        }
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_IPC_UNAUTHORIZED,
                format!("failed to set 0700 permissions on IPC runtime dir: {e}"),
            )
        })?;
    }
    Ok(())
}

/// Return session JSON path for a workspace in `runtime_dir`.
pub fn session_file_path(runtime_dir: &Path, ws_hash12: &str) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        runtime_dir.join(format!("rf-{ws_hash12}.json"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        runtime_dir.join(format!("{ws_hash12}.json"))
    }
}

/// Atomically write session JSON with `O_CREAT | O_EXCL | O_NOFOLLOW` (`0600`) + `rename`.
fn write_session_atomic(path: &Path, session: &SessionInfo) -> Result<(), RabenError> {
    let json = serde_json::to_string_pretty(session).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_IPC_UNAUTHORIZED,
            format!("failed to serialize IPC session: {e}"),
        )
    })?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let mut rand_suf = [0u8; 8];
    getrandom::fill(&mut rand_suf).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_IPC_UNAUTHORIZED,
            format!("OS CSPRNG error creating IPC temp file: {e}"),
        )
    })?;
    let rand_hex: String = rand_suf.iter().map(|b| format!("{b:02x}")).collect();
    let tmp = parent.join(format!(".tmp-{}-{rand_hex}", std::process::id()));

    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&tmp)
            .map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_IPC_UNAUTHORIZED,
                    format!("failed to create IPC session temp file: {e}"),
                )
            })?
    };
    #[cfg(not(unix))]
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_IPC_UNAUTHORIZED,
                format!("failed to create IPC session temp file: {e}"),
            )
        })?;

    file.write_all(json.as_bytes()).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        RabenError::new(
            ErrorCode::ERR_IPC_UNAUTHORIZED,
            format!("failed to write IPC session temp file: {e}"),
        )
    })?;
    let _ = file.sync_all();
    drop(file);
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        RabenError::new(
            ErrorCode::ERR_IPC_UNAUTHORIZED,
            format!("failed to rename IPC session file: {e}"),
        )
    })
}

/// Construct the Windows Named Pipe path for a workspace (`Contract 02 §4.1`).
pub fn windows_pipe_name(user_sid: &str, ws_hash12: &str) -> String {
    format!(r"\\.\pipe\raben-{user_sid}-{ws_hash12}")
}

/// Protected DACL granting Generic All exclusively to the specified user SID (`Contract 02 §4.1`).
pub fn windows_user_only_sddl(user_sid: &str) -> String {
    format!("D:P(A;;GA;;;{user_sid})")
}

/// Best-effort check whether `pid` is currently alive.
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        let rc = unsafe { libc::kill(pid as i32, 0) };
        if rc == 0 {
            return true;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        windows_bridge::is_pid_alive_win32(pid)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        true
    }
}

/// Constant-time string comparison for IPC auth tokens.
fn ct_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(unix)]
mod unix_bridge {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};

    fn socket_path_for(runtime_dir: &Path, ws_hash12: &str) -> Result<PathBuf, RabenError> {
        #[cfg(target_os = "macos")]
        let primary = runtime_dir.join(format!("rf-{ws_hash12}.sock"));
        #[cfg(not(target_os = "macos"))]
        let primary = runtime_dir.join(format!("{ws_hash12}.sock"));

        #[cfg(target_os = "macos")]
        if primary.to_string_lossy().len() > MAX_SUN_PATH_BYTES {
            let euid = unsafe { libc::geteuid() };
            let fallback_dir = std::env::temp_dir().join(format!("raben-{euid}"));
            ensure_private_dir(&fallback_dir)?;
            return Ok(fallback_dir.join(format!("rf-{ws_hash12}.sock")));
        }

        Ok(primary)
    }

    pub struct IpcServer {
        session: SessionInfo,
        session_path: PathBuf,
        socket_path: PathBuf,
        stop: Arc<AtomicBool>,
        events_rx: Mutex<mpsc::Receiver<IpcEvent>>,
        thread: Option<JoinHandle<()>>,
    }

    impl IpcServer {
        pub fn bind(ws_root: &Path, runtime_dir: &Path) -> Result<Self, RabenError> {
            ensure_private_dir(runtime_dir)?;
            let canonical_ws =
                std::fs::canonicalize(ws_root).unwrap_or_else(|_| ws_root.to_path_buf());
            let ws_hash = workspace_hash12(&canonical_ws);
            let socket_path = socket_path_for(runtime_dir, &ws_hash)?;
            let session_path = session_file_path(runtime_dir, &ws_hash);

            let _ = std::fs::remove_file(&socket_path);
            let listener = UnixListener::bind(&socket_path).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_IPC_UNAUTHORIZED,
                    format!("failed to bind IPC socket {}: {e}", socket_path.display()),
                )
            })?;
            let _ = std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o600));
            let _ = listener.set_nonblocking(true);

            let token = generate_auth_token()?;
            let session = SessionInfo {
                protocol_version: IPC_PROTOCOL_VERSION,
                pid: std::process::id(),
                started_at: current_iso_timestamp(),
                workspace: canonical_ws.to_string_lossy().to_string(),
                endpoint: socket_path.to_string_lossy().to_string(),
                auth_token: token.clone(),
            };
            write_session_atomic(&session_path, &session)?;

            let stop = Arc::new(AtomicBool::new(false));
            let stop_bg = Arc::clone(&stop);
            let (tx, rx) = mpsc::channel();

            let handle = thread::spawn(move || {
                while !stop_bg.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            let expected = token.clone();
                            let tx_conn = tx.clone();
                            thread::spawn(move || {
                                handle_client(stream, &expected, tx_conn);
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(15));
                        }
                        Err(_) => break,
                    }
                }
            });

            Ok(Self {
                session,
                session_path,
                socket_path,
                stop,
                events_rx: Mutex::new(rx),
                thread: Some(handle),
            })
        }

        pub fn session(&self) -> &SessionInfo {
            &self.session
        }

        pub fn session_path(&self) -> &Path {
            &self.session_path
        }

        pub fn recv_event_timeout(&self, timeout: Duration) -> Option<IpcEvent> {
            self.events_rx.lock().ok()?.recv_timeout(timeout).ok()
        }

        pub fn try_recv_event(&self) -> Option<IpcEvent> {
            self.events_rx.lock().ok()?.try_recv().ok()
        }
    }

    impl Drop for IpcServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
            let _ = std::fs::remove_file(&self.socket_path);
            let _ = std::fs::remove_file(&self.session_path);
        }
    }

    fn send_frame(stream: &mut UnixStream, frame: &IpcFrame) -> std::io::Result<()> {
        let line = serde_json::to_string(frame)?;
        stream.write_all(line.as_bytes())?;
        stream.write_all(b"\n")?;
        stream.flush()
    }

    fn handle_client(mut stream: UnixStream, expected_token: &str, tx: mpsc::Sender<IpcEvent>) {
        let _ = stream.set_read_timeout(Some(AUTH_TIMEOUT));
        let Ok(cloned) = stream.try_clone() else {
            return;
        };
        let mut reader = BufReader::new(cloned);
        let mut first_line = String::new();
        if reader.read_line(&mut first_line).unwrap_or(0) == 0 {
            let _ = send_frame(
                &mut stream,
                &IpcFrame::AuthError {
                    code: ErrorCode::ERR_IPC_UNAUTHORIZED.as_str().to_string(),
                    message: "missing first-frame auth".to_string(),
                },
            );
            return;
        }
        let parsed = serde_json::from_str::<IpcFrame>(first_line.trim());
        match parsed {
            Ok(IpcFrame::Auth {
                token,
                protocol_version,
            }) if protocol_version == IPC_PROTOCOL_VERSION && ct_eq(&token, expected_token) => {
                let _ = send_frame(
                    &mut stream,
                    &IpcFrame::AuthOk {
                        protocol_version: IPC_PROTOCOL_VERSION,
                    },
                );
            }
            _ => {
                let _ = send_frame(
                    &mut stream,
                    &IpcFrame::AuthError {
                        code: ErrorCode::ERR_IPC_UNAUTHORIZED.as_str().to_string(),
                        message: "invalid IPC auth token or protocol version".to_string(),
                    },
                );
                return;
            }
        }

        // Subsequent frames allow longer idle reads.
        let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if let Ok(frame) = serde_json::from_str::<IpcFrame>(line.trim()) {
                        match frame {
                            IpcFrame::Ping => {
                                let _ = send_frame(&mut stream, &IpcFrame::Pong);
                            }
                            IpcFrame::Event { payload } => {
                                let _ = tx.send(payload);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    pub struct IpcClient {
        stream: UnixStream,
        reader: BufReader<UnixStream>,
    }

    impl IpcClient {
        pub fn connect_session(session: &SessionInfo) -> Result<Self, RabenError> {
            Self::connect_with_token(&PathBuf::from(&session.endpoint), &session.auth_token)
        }

        pub fn connect_with_token(endpoint: &Path, token: &str) -> Result<Self, RabenError> {
            let mut stream = UnixStream::connect(endpoint).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_IPC_UNAUTHORIZED,
                    format!("failed to connect IPC endpoint {}: {e}", endpoint.display()),
                )
            })?;
            let _ = stream.set_read_timeout(Some(AUTH_TIMEOUT));
            send_frame(
                &mut stream,
                &IpcFrame::Auth {
                    token: token.to_string(),
                    protocol_version: IPC_PROTOCOL_VERSION,
                },
            )
            .map_err(|e| RabenError::new(ErrorCode::ERR_IPC_UNAUTHORIZED, format!("{e}")))?;

            let cloned = stream
                .try_clone()
                .map_err(|e| RabenError::new(ErrorCode::ERR_IPC_UNAUTHORIZED, format!("{e}")))?;
            let mut reader = BufReader::new(cloned);
            let mut line = String::new();
            let read = reader.read_line(&mut line).unwrap_or(0);
            if read == 0 {
                return Err(RabenError::new(
                    ErrorCode::ERR_IPC_UNAUTHORIZED,
                    "IPC server closed connection during auth",
                ));
            }
            match serde_json::from_str::<IpcFrame>(line.trim()) {
                Ok(IpcFrame::AuthOk { .. }) => Ok(Self { stream, reader }),
                Ok(IpcFrame::AuthError { message, .. }) => {
                    Err(RabenError::new(ErrorCode::ERR_IPC_UNAUTHORIZED, message))
                }
                _ => Err(RabenError::new(
                    ErrorCode::ERR_IPC_UNAUTHORIZED,
                    "unexpected IPC auth response",
                )),
            }
        }

        pub fn ping(&mut self) -> Result<(), RabenError> {
            send_frame(&mut self.stream, &IpcFrame::Ping)
                .map_err(|e| RabenError::new(ErrorCode::ERR_IPC_UNAUTHORIZED, format!("{e}")))?;
            let mut line = String::new();
            self.reader
                .read_line(&mut line)
                .map_err(|e| RabenError::new(ErrorCode::ERR_IPC_UNAUTHORIZED, format!("{e}")))?;
            match serde_json::from_str::<IpcFrame>(line.trim()) {
                Ok(IpcFrame::Pong) => Ok(()),
                _ => Err(RabenError::new(
                    ErrorCode::ERR_IPC_UNAUTHORIZED,
                    "IPC ping failed",
                )),
            }
        }

        pub fn send_event(&mut self, event: &IpcEvent) -> Result<(), RabenError> {
            send_frame(
                &mut self.stream,
                &IpcFrame::Event {
                    payload: event.clone(),
                },
            )
            .map_err(|e| RabenError::new(ErrorCode::ERR_IPC_UNAUTHORIZED, format!("{e}")))
        }
    }
}

#[cfg(unix)]
pub use unix_bridge::{IpcClient, IpcServer};

#[cfg(windows)]
mod windows_bridge {
    use super::*;
    use std::ffi::c_void;
    use std::fs::OpenOptions;
    use std::io::{Read, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{FromRawHandle, RawHandle};
    use std::ptr;

    type Handle = *mut c_void;
    const INVALID_HANDLE_VALUE: Handle = (-1isize) as Handle;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_USER: u32 = 1;
    const STILL_ACTIVE: u32 = 259;
    const SDDL_REVISION_1: u32 = 1;
    const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
    const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
    const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
    const PIPE_WAIT: u32 = 0x0000_0000;
    const PIPE_UNLIMITED_INSTANCES: u32 = 255;
    const ERROR_PIPE_CONNECTED: u32 = 535;
    const PIPE_BUFFER_SIZE: u32 = 64 * 1024;

    #[repr(C)]
    struct SecurityAttributes {
        n_length: u32,
        lp_security_descriptor: *mut c_void,
        b_inherit_handle: i32,
    }

    #[repr(C)]
    struct SidAndAttributes {
        sid: *mut c_void,
        attributes: u32,
    }

    #[repr(C)]
    struct TokenUser {
        user: SidAndAttributes,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> Handle;
        fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> Handle;
        fn GetExitCodeProcess(process: Handle, exit_code: *mut u32) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
        fn LocalFree(mem: *mut c_void) -> *mut c_void;
        fn GetLastError() -> u32;
        fn CreateNamedPipeW(
            name: *const u16,
            open_mode: u32,
            pipe_mode: u32,
            max_instances: u32,
            out_buffer_size: u32,
            in_buffer_size: u32,
            default_timeout: u32,
            security_attributes: *const SecurityAttributes,
        ) -> Handle;
        fn ConnectNamedPipe(named_pipe: Handle, overlapped: *mut c_void) -> i32;
        fn DisconnectNamedPipe(named_pipe: Handle) -> i32;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenProcessToken(
            process_handle: Handle,
            desired_access: u32,
            token_handle: *mut Handle,
        ) -> i32;
        fn GetTokenInformation(
            token_handle: Handle,
            token_information_class: u32,
            token_information: *mut c_void,
            token_information_length: u32,
            return_length: *mut u32,
        ) -> i32;
        fn ConvertSidToStringSidW(sid: *mut c_void, string_sid: *mut *mut u16) -> i32;
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            string_security_descriptor: *const u16,
            string_sd_revision: u32,
            security_descriptor: *mut *mut c_void,
            security_descriptor_size: *mut u32,
        ) -> i32;
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub(crate) fn is_pid_alive_win32(pid: u32) -> bool {
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return false;
        }
        let mut exit_code: u32 = 0;
        let ok = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
        unsafe { CloseHandle(handle) };
        ok != 0 && exit_code == STILL_ACTIVE
    }

    fn current_user_sid_string() -> Result<String, RabenError> {
        let mut token: Handle = ptr::null_mut();
        let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
        if ok == 0 || token.is_null() {
            return Err(RabenError::new(
                ErrorCode::ERR_IPC_UNAUTHORIZED,
                "failed to open current process token for Windows IPC SID",
            ));
        }

        let mut needed: u32 = 0;
        unsafe { GetTokenInformation(token, TOKEN_USER, ptr::null_mut(), 0, &mut needed) };
        if needed == 0 {
            unsafe { CloseHandle(token) };
            return Err(RabenError::new(
                ErrorCode::ERR_IPC_UNAUTHORIZED,
                "failed to query Windows token user buffer size",
            ));
        }

        let mut buf = vec![0u8; needed as usize];
        let ok = unsafe {
            GetTokenInformation(
                token,
                TOKEN_USER,
                buf.as_mut_ptr() as *mut c_void,
                needed,
                &mut needed,
            )
        };
        unsafe { CloseHandle(token) };
        if ok == 0 {
            return Err(RabenError::new(
                ErrorCode::ERR_IPC_UNAUTHORIZED,
                "failed to read Windows token user SID",
            ));
        }

        let token_user = unsafe { &*(buf.as_ptr() as *const TokenUser) };
        let mut wide_ptr: *mut u16 = ptr::null_mut();
        let ok = unsafe { ConvertSidToStringSidW(token_user.user.sid, &mut wide_ptr) };
        if ok == 0 || wide_ptr.is_null() {
            return Err(RabenError::new(
                ErrorCode::ERR_IPC_UNAUTHORIZED,
                "failed to convert Windows user SID to string",
            ));
        }

        let mut len = 0usize;
        unsafe {
            while *wide_ptr.add(len) != 0 {
                len += 1;
            }
        }
        let slice = unsafe { std::slice::from_raw_parts(wide_ptr, len) };
        let sid_str = String::from_utf16_lossy(slice);
        unsafe { LocalFree(wide_ptr as *mut c_void) };
        Ok(sid_str)
    }

    fn create_pipe_with_user_dacl(pipe_name: &str, user_sid: &str) -> Result<Handle, RabenError> {
        let sddl = windows_user_only_sddl(user_sid);
        let sddl_w = to_wide_null(&sddl);
        let mut sd: *mut c_void = ptr::null_mut();
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl_w.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                ptr::null_mut(),
            )
        };
        if ok == 0 || sd.is_null() {
            return Err(RabenError::new(
                ErrorCode::ERR_IPC_UNAUTHORIZED,
                "failed to build Windows SID-restricted DACL for IPC pipe",
            ));
        }

        let sa = SecurityAttributes {
            n_length: std::mem::size_of::<SecurityAttributes>() as u32,
            lp_security_descriptor: sd,
            b_inherit_handle: 0,
        };
        let name_w = to_wide_null(pipe_name);
        let handle = unsafe {
            CreateNamedPipeW(
                name_w.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                PIPE_BUFFER_SIZE,
                PIPE_BUFFER_SIZE,
                0,
                &sa,
            )
        };
        unsafe { LocalFree(sd) };

        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            return Err(RabenError::new(
                ErrorCode::ERR_IPC_UNAUTHORIZED,
                format!("failed to create Windows named pipe {pipe_name}"),
            ));
        }
        Ok(handle)
    }

    fn read_line_from_file(file: &mut std::fs::File) -> std::io::Result<String> {
        let mut out = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            let n = file.read(&mut byte)?;
            if n == 0 {
                break;
            }
            if byte[0] == b'\n' {
                break;
            }
            out.push(byte[0]);
            if out.len() > 256 * 1024 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "IPC frame exceeded 256 KiB limit",
                ));
            }
        }
        Ok(String::from_utf8_lossy(&out).to_string())
    }

    fn send_frame_file(file: &mut std::fs::File, frame: &IpcFrame) -> std::io::Result<()> {
        let line = serde_json::to_string(frame)?;
        file.write_all(line.as_bytes())?;
        file.write_all(b"\n")?;
        file.flush()
    }

    fn handle_pipe_client(
        mut stream: std::fs::File,
        expected_token: &str,
        tx: mpsc::Sender<IpcEvent>,
    ) {
        let first_line = read_line_from_file(&mut stream).unwrap_or_default();
        if first_line.trim().is_empty() {
            let _ = send_frame_file(
                &mut stream,
                &IpcFrame::AuthError {
                    code: ErrorCode::ERR_IPC_UNAUTHORIZED.as_str().to_string(),
                    message: "missing first-frame auth".to_string(),
                },
            );
            return;
        }
        match serde_json::from_str::<IpcFrame>(first_line.trim()) {
            Ok(IpcFrame::Auth {
                token,
                protocol_version,
            }) if protocol_version == IPC_PROTOCOL_VERSION && ct_eq(&token, expected_token) => {
                let _ = send_frame_file(
                    &mut stream,
                    &IpcFrame::AuthOk {
                        protocol_version: IPC_PROTOCOL_VERSION,
                    },
                );
            }
            _ => {
                let _ = send_frame_file(
                    &mut stream,
                    &IpcFrame::AuthError {
                        code: ErrorCode::ERR_IPC_UNAUTHORIZED.as_str().to_string(),
                        message: "invalid IPC auth token or protocol version".to_string(),
                    },
                );
                return;
            }
        }

        loop {
            match read_line_from_file(&mut stream) {
                Ok(line) if !line.is_empty() => {
                    if let Ok(frame) = serde_json::from_str::<IpcFrame>(line.trim()) {
                        match frame {
                            IpcFrame::Ping => {
                                let _ = send_frame_file(&mut stream, &IpcFrame::Pong);
                            }
                            IpcFrame::Event { payload } => {
                                let _ = tx.send(payload);
                            }
                            _ => {}
                        }
                    }
                }
                _ => break,
            }
        }
    }

    pub struct IpcServer {
        session: SessionInfo,
        session_path: PathBuf,
        stop: Arc<AtomicBool>,
        events_rx: Mutex<mpsc::Receiver<IpcEvent>>,
        thread: Option<JoinHandle<()>>,
    }

    impl IpcServer {
        pub fn bind(ws_root: &Path, runtime_dir: &Path) -> Result<Self, RabenError> {
            ensure_private_dir(runtime_dir)?;
            let canonical_ws =
                std::fs::canonicalize(ws_root).unwrap_or_else(|_| ws_root.to_path_buf());
            let ws_hash = workspace_hash12(&canonical_ws);
            let user_sid = current_user_sid_string()?;
            let pipe_name = windows_pipe_name(&user_sid, &ws_hash);
            let session_path = session_file_path(runtime_dir, &ws_hash);

            let token = generate_auth_token()?;
            let session = SessionInfo {
                protocol_version: IPC_PROTOCOL_VERSION,
                pid: std::process::id(),
                started_at: current_iso_timestamp(),
                workspace: canonical_ws.to_string_lossy().to_string(),
                endpoint: pipe_name.clone(),
                auth_token: token.clone(),
            };
            write_session_atomic(&session_path, &session)?;

            let stop = Arc::new(AtomicBool::new(false));
            let stop_bg = Arc::clone(&stop);
            let (tx, rx) = mpsc::channel();

            let handle = thread::spawn(move || {
                while !stop_bg.load(Ordering::Relaxed) {
                    let Ok(pipe_handle) = create_pipe_with_user_dacl(&pipe_name, &user_sid) else {
                        break;
                    };
                    let connected = unsafe { ConnectNamedPipe(pipe_handle, ptr::null_mut()) };
                    let last_err = unsafe { GetLastError() };
                    if connected == 0 && last_err != ERROR_PIPE_CONNECTED {
                        unsafe { CloseHandle(pipe_handle) };
                        continue;
                    }
                    if stop_bg.load(Ordering::Relaxed) {
                        unsafe {
                            DisconnectNamedPipe(pipe_handle);
                            CloseHandle(pipe_handle);
                        }
                        break;
                    }
                    let file = unsafe { std::fs::File::from_raw_handle(pipe_handle as RawHandle) };
                    let expected = token.clone();
                    let tx_conn = tx.clone();
                    thread::spawn(move || {
                        handle_pipe_client(file, &expected, tx_conn);
                    });
                }
            });

            Ok(Self {
                session,
                session_path,
                stop,
                events_rx: Mutex::new(rx),
                thread: Some(handle),
            })
        }

        pub fn session(&self) -> &SessionInfo {
            &self.session
        }

        pub fn session_path(&self) -> &Path {
            &self.session_path
        }

        pub fn recv_event_timeout(&self, timeout: Duration) -> Option<IpcEvent> {
            self.events_rx.lock().ok()?.recv_timeout(timeout).ok()
        }

        pub fn try_recv_event(&self) -> Option<IpcEvent> {
            self.events_rx.lock().ok()?.try_recv().ok()
        }
    }

    impl Drop for IpcServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            // Retry waking `ConnectNamedPipe` until the worker exits to avoid a startup race
            // where `drop()` opens the pipe before the background thread calls `CreateNamedPipeW`.
            if let Some(handle) = self.thread.take() {
                for _ in 0..50 {
                    if handle.is_finished() {
                        break;
                    }
                    let _ = OpenOptions::new()
                        .read(true)
                        .write(true)
                        .open(&self.session.endpoint);
                    if handle.is_finished() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                if handle.is_finished() {
                    let _ = handle.join();
                }
            }
            let _ = std::fs::remove_file(&self.session_path);
        }
    }

    pub struct IpcClient {
        file: std::fs::File,
    }

    impl IpcClient {
        pub fn connect_session(session: &SessionInfo) -> Result<Self, RabenError> {
            Self::connect_with_token(Path::new(&session.endpoint), &session.auth_token)
        }

        pub fn connect_with_token(endpoint: &Path, token: &str) -> Result<Self, RabenError> {
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(endpoint)
                .map_err(|e| {
                    RabenError::new(
                        ErrorCode::ERR_IPC_UNAUTHORIZED,
                        format!("failed to connect IPC pipe {}: {e}", endpoint.display()),
                    )
                })?;
            send_frame_file(
                &mut file,
                &IpcFrame::Auth {
                    token: token.to_string(),
                    protocol_version: IPC_PROTOCOL_VERSION,
                },
            )
            .map_err(|e| RabenError::new(ErrorCode::ERR_IPC_UNAUTHORIZED, format!("{e}")))?;

            let line = read_line_from_file(&mut file)
                .map_err(|e| RabenError::new(ErrorCode::ERR_IPC_UNAUTHORIZED, format!("{e}")))?;
            match serde_json::from_str::<IpcFrame>(line.trim()) {
                Ok(IpcFrame::AuthOk { .. }) => Ok(Self { file }),
                Ok(IpcFrame::AuthError { message, .. }) => {
                    Err(RabenError::new(ErrorCode::ERR_IPC_UNAUTHORIZED, message))
                }
                _ => Err(RabenError::new(
                    ErrorCode::ERR_IPC_UNAUTHORIZED,
                    "unexpected IPC auth response",
                )),
            }
        }

        pub fn ping(&mut self) -> Result<(), RabenError> {
            send_frame_file(&mut self.file, &IpcFrame::Ping)
                .map_err(|e| RabenError::new(ErrorCode::ERR_IPC_UNAUTHORIZED, format!("{e}")))?;
            let line = read_line_from_file(&mut self.file)
                .map_err(|e| RabenError::new(ErrorCode::ERR_IPC_UNAUTHORIZED, format!("{e}")))?;
            match serde_json::from_str::<IpcFrame>(line.trim()) {
                Ok(IpcFrame::Pong) => Ok(()),
                _ => Err(RabenError::new(
                    ErrorCode::ERR_IPC_UNAUTHORIZED,
                    "IPC ping failed",
                )),
            }
        }

        pub fn send_event(&mut self, event: &IpcEvent) -> Result<(), RabenError> {
            send_frame_file(
                &mut self.file,
                &IpcFrame::Event {
                    payload: event.clone(),
                },
            )
            .map_err(|e| RabenError::new(ErrorCode::ERR_IPC_UNAUTHORIZED, format!("{e}")))
        }
    }
}

#[cfg(windows)]
pub use windows_bridge::{IpcClient, IpcServer};

/// Read the session JSON for `ws_root` inside `runtime_dir` using `O_NOFOLLOW`, owner,
/// and `0600` mode verification, cleaning up stale dead-PID entries only.
pub fn load_live_session(ws_root: &Path, runtime_dir: &Path) -> Option<SessionInfo> {
    let ws_hash = workspace_hash12(ws_root);
    let path = session_file_path(runtime_dir, &ws_hash);
    if !path.exists() {
        return None;
    }
    #[cfg(unix)]
    let raw = {
        use std::io::Read;
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return None;
        }
        let euid = unsafe { libc::geteuid() };
        if meta.uid() != euid || (meta.mode() & 0o077) != 0 {
            return None;
        }
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
            .ok()?;
        let mut s = String::new();
        f.read_to_string(&mut s).ok()?;
        s
    };
    #[cfg(not(unix))]
    let raw = std::fs::read_to_string(&path).ok()?;

    let Ok(session) = serde_json::from_str::<SessionInfo>(&raw) else {
        let _ = std::fs::remove_file(&path);
        return None;
    };
    if !is_pid_alive(session.pid) {
        let _ = std::fs::remove_file(&path);
        return None;
    }
    Some(session)
}

/// Best-effort non-blocking notification sent by CLI/MCP to a live desktop workbench.
/// Safely cleans stale dead-PID session files and returns `false` when no GUI listener is active.
pub fn try_notify_workspace(ws_root: &Path, event: &IpcEvent) -> bool {
    try_notify_workspace_in_dir(ws_root, &default_runtime_dir(), event)
}

pub fn try_notify_workspace_in_dir(ws_root: &Path, runtime_dir: &Path, event: &IpcEvent) -> bool {
    #[cfg(any(unix, windows))]
    {
        let Some(session) = load_live_session(ws_root, runtime_dir) else {
            return false;
        };
        let Ok(mut client) = IpcClient::connect_session(&session) else {
            if !is_pid_alive(session.pid) {
                let ws_hash = workspace_hash12(ws_root);
                let _ = std::fs::remove_file(session_file_path(runtime_dir, &ws_hash));
            }
            return false;
        };
        if client.ping().is_err() {
            return false;
        }
        client.send_event(event).is_ok()
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (ws_root, runtime_dir, event);
        false
    }
}
