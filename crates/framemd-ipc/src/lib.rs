use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::FromRawHandle;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, BOOL, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL,
    INVALID_HANDLE_VALUE,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
    TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

pub const PIPE_NAME: &str = r"\\.\pipe\framemd-v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: serde_json::Value,
    pub method: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
}

impl JsonRpcResponse {
    pub fn ok(id: serde_json::Value, result: serde_json::Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: serde_json::Value, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
            }),
        }
    }
}

/// RAII wrapper ensuring Win32 `LocalFree` is called on allocated `SECURITY_DESCRIPTOR`s.
pub struct OwnedSecurityDescriptor {
    raw: PSECURITY_DESCRIPTOR,
}

impl OwnedSecurityDescriptor {
    /// Builds a Protected DACL granting `GENERIC_ALL` exclusively to the current process's user SID.
    /// Rejects all other local user accounts and pairs with `PIPE_REJECT_REMOTE_CLIENTS`.
    pub fn current_user_only() -> Result<Self, String> {
        let sddl = build_owner_only_sddl()?;
        let wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(wide.as_ptr()),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
            .map_err(|e| format!("ConvertStringSecurityDescriptor failed: {e}"))?;
        }
        if sd.0.is_null() {
            return Err("Win32 returned null SECURITY_DESCRIPTOR".to_string());
        }
        Ok(Self { raw: sd })
    }

    fn as_security_attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.raw.0,
            bInheritHandle: BOOL(0),
        }
    }
}

impl Drop for OwnedSecurityDescriptor {
    fn drop(&mut self) {
        if !self.raw.0.is_null() {
            unsafe {
                let _ = LocalFree(HLOCAL(self.raw.0));
            }
            self.raw.0 = std::ptr::null_mut();
        }
    }
}

/// Queries the current process token's User SID and formats a Protected Owner-Only SDDL string
/// (`D:P(A;;GA;;;<USER_SID>)`).
pub fn build_owner_only_sddl() -> Result<String, String> {
    let sid_str = current_user_sid_string()?;
    Ok(format!("D:P(A;;GA;;;{sid_str})"))
}

fn current_user_sid_string() -> Result<String, String> {
    let mut token = HANDLE::default();
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)
            .map_err(|e| format!("OpenProcessToken failed: {e}"))?;
    }

    let result = (|| -> Result<String, String> {
        let mut needed: u32 = 0;
        let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut needed) };
        if needed == 0 {
            return Err("GetTokenInformation(TokenUser) returned 0 length".to_string());
        }
        let mut buf = vec![0u8; needed as usize];
        unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
                needed,
                &mut needed,
            )
            .map_err(|e| format!("GetTokenInformation failed: {e}"))?;
        }
        if buf.len() < std::mem::size_of::<TOKEN_USER>() {
            return Err("TOKEN_USER buffer smaller than struct".to_string());
        }
        // SAFETY: `buf` is freshly allocated with size `needed >= size_of::<TOKEN_USER>()`
        // and populated by `GetTokenInformation(TokenUser)`.
        let token_user = unsafe { &*(buf.as_ptr() as *const TOKEN_USER) };
        let mut sid_pwstr = PWSTR::null();
        unsafe {
            ConvertSidToStringSidW(token_user.User.Sid, &mut sid_pwstr)
                .map_err(|e| format!("ConvertSidToStringSidW failed: {e}"))?;
        }
        if sid_pwstr.0.is_null() {
            return Err("ConvertSidToStringSidW returned null".to_string());
        }
        let sid_res =
            unsafe { sid_pwstr.to_string() }.map_err(|e| format!("SID UTF-16 error: {e}"));
        unsafe {
            let _ = LocalFree(HLOCAL(sid_pwstr.0 as *mut std::ffi::c_void));
        }
        sid_res
    })();

    unsafe {
        let _ = CloseHandle(token);
    }
    result
}

/// Sends a single newline-delimited JSON-RPC 2.0 request to `\\.\pipe\framemd-v1`.
pub fn call_named_pipe(
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    call_named_pipe_on(PIPE_NAME, method, params)
}

/// Sends a single newline-delimited JSON-RPC 2.0 request to the specified Win32 Named Pipe.
pub fn call_named_pipe_on(
    pipe_name: &str,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut file_opt = None;
    let mut last_err = String::new();
    for attempt in 0..5 {
        match OpenOptions::new().read(true).write(true).open(pipe_name) {
            Ok(f) => {
                file_opt = Some(f);
                break;
            }
            Err(e) => {
                last_err = format!("Named pipe unavailable: {e}");
                // Retry briefly on ERROR_PIPE_BUSY (231) or transient handoff (2)
                if attempt < 4 && matches!(e.raw_os_error(), Some(231) | Some(2)) {
                    std::thread::sleep(std::time::Duration::from_millis(12));
                    continue;
                }
                break;
            }
        }
    }
    let mut file = file_opt.ok_or(last_err)?;

    let req = JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: serde_json::json!(1),
        method: method.to_string(),
        params,
    };
    let mut line = serde_json::to_string(&req).map_err(|e| e.to_string())?;
    line.push('\n');
    file.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;

    let mut reader = BufReader::new(file);
    let mut resp_line = String::new();
    reader
        .read_line(&mut resp_line)
        .map_err(|e| e.to_string())?;
    let resp: JsonRpcResponse = serde_json::from_str(&resp_line).map_err(|e| e.to_string())?;
    if let Some(err) = resp.error {
        return Err(err.message);
    }
    Ok(resp.result.unwrap_or(serde_json::Value::Null))
}

/// Checks whether the FrameMD Named Pipe server is currently listening.
pub fn is_pipe_alive() -> bool {
    call_named_pipe("service.ping", serde_json::json!({})).is_ok()
}

/// Runs a blocking hardened Named Pipe JSON-RPC server loop on `\\.\pipe\framemd-v1`.
pub fn serve_named_pipe<F>(handler: F) -> Result<(), String>
where
    F: Fn(&JsonRpcRequest) -> JsonRpcResponse + Send + Sync + 'static,
{
    let shutdown = Arc::new(AtomicBool::new(false));
    serve_named_pipe_on(PIPE_NAME, shutdown, handler)
}

fn create_hardened_pipe_instance(
    pipe_wide: &[u16],
    sd: &OwnedSecurityDescriptor,
) -> Result<HANDLE, String> {
    let pipe_mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    let sa = sd.as_security_attributes();
    let handle = unsafe {
        CreateNamedPipeW(
            PCWSTR(pipe_wide.as_ptr()),
            PIPE_ACCESS_DUPLEX,
            pipe_mode,
            8,
            65536,
            65536,
            0,
            Some(&sa),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_invalid() {
        return Err("Failed to create hardened Named Pipe".to_string());
    }
    Ok(handle)
}

/// Runs a hardened Named Pipe JSON-RPC server on `pipe_name` with:
/// - `PIPE_REJECT_REMOTE_CLIENTS` (blocks all SMB/network pipe connections)
/// - Protected owner-only Win32 DACL (`D:P(A;;GA;;;<CURRENT_USER_SID>)`)
/// - Pre-allocated overlapping pipe instances (zero availability gap between requests)
/// - Graceful shutdown via `shutdown` flag
pub fn serve_named_pipe_on<F>(
    pipe_name: &str,
    shutdown: Arc<AtomicBool>,
    handler: F,
) -> Result<(), String>
where
    F: Fn(&JsonRpcRequest) -> JsonRpcResponse + Send + Sync + 'static,
{
    let pipe_wide: Vec<u16> = pipe_name.encode_utf16().chain(std::iter::once(0)).collect();
    let sd = OwnedSecurityDescriptor::current_user_only()?;
    let mut current_handle = create_hardened_pipe_instance(&pipe_wide, &sd)?;

    loop {
        if shutdown.load(Ordering::SeqCst) {
            unsafe {
                let _ = CloseHandle(current_handle);
            }
            break;
        }

        let connected = unsafe { ConnectNamedPipe(current_handle, None) };
        let client_ready = connected.is_ok() || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;

        // Pre-create next listening instance BEFORE closing the served handle so fast back-to-back
        // clients never encounter a transient 0-instance gap (`ERROR_FILE_NOT_FOUND`).
        let next_handle = if !shutdown.load(Ordering::SeqCst) {
            create_hardened_pipe_instance(&pipe_wide, &sd).ok()
        } else {
            None
        };

        if client_ready {
            // SAFETY: `current_handle` is a valid owned pipe handle; `File` closes it on drop.
            let mut file = unsafe { std::fs::File::from_raw_handle(current_handle.0) };
            if let Ok(cloned) = file.try_clone() {
                let mut reader = BufReader::new(cloned);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok() && !line.trim().is_empty() {
                    let resp = match serde_json::from_str::<JsonRpcRequest>(&line) {
                        Ok(req) => handler(&req),
                        Err(e) => {
                            JsonRpcResponse::err(serde_json::json!(null), -32700, e.to_string())
                        }
                    };
                    if let Ok(mut out) = serde_json::to_string(&resp) {
                        out.push('\n');
                        let _ = file.write_all(out.as_bytes());
                        let _ = file.flush();
                    }
                }
            }
            unsafe {
                let _ = DisconnectNamedPipe(current_handle);
            }
        } else {
            unsafe {
                let _ = CloseHandle(current_handle);
            }
        }

        if shutdown.load(Ordering::SeqCst) {
            if let Some(h) = next_handle {
                unsafe {
                    let _ = CloseHandle(h);
                }
            }
            break;
        }
        match next_handle {
            Some(h) => current_handle = h,
            None => current_handle = create_hardened_pipe_instance(&pipe_wide, &sd)?,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn owner_only_sddl_contains_current_user_sid_and_builds_sd() {
        let sddl = build_owner_only_sddl().expect("must resolve current user SID");
        assert!(
            sddl.starts_with("D:P(A;;GA;;;S-1-"),
            "expected protected owner-only DACL SDDL, got: {sddl}"
        );
        let _sd = OwnedSecurityDescriptor::current_user_only()
            .expect("must compile valid Win32 SECURITY_DESCRIPTOR");
    }

    #[test]
    fn hardened_named_pipe_roundtrip_unknown_method_and_invalid_json() {
        let pipe = format!(r"\\.\pipe\framemd-ipc-test-{}", std::process::id());
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_srv = Arc::clone(&shutdown);
        let pipe_srv = pipe.clone();

        let server = std::thread::spawn(move || {
            serve_named_pipe_on(&pipe_srv, shutdown_srv, |req| match req.method.as_str() {
                "service.ping" => {
                    JsonRpcResponse::ok(req.id.clone(), serde_json::json!({ "ok": true }))
                }
                "echo" => JsonRpcResponse::ok(req.id.clone(), req.params.clone()),
                _ => JsonRpcResponse::err(req.id.clone(), -32601, "Method not found"),
            })
        });

        // Wait briefly for server pipe instance to initialize
        let mut ping_res = Err("not ready".to_string());
        for _ in 0..30 {
            ping_res = call_named_pipe_on(&pipe, "service.ping", serde_json::json!({}));
            if ping_res.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(
            ping_res.expect("ping must succeed"),
            serde_json::json!({ "ok": true })
        );

        // Echo payload roundtrip
        let echoed = call_named_pipe_on(&pipe, "echo", serde_json::json!({ "fps": 144.5 }))
            .expect("echo must succeed");
        assert_eq!(echoed, serde_json::json!({ "fps": 144.5 }));

        // Unknown method returns JSON-RPC error
        let unknown = call_named_pipe_on(&pipe, "no.such.method", serde_json::json!({}));
        assert!(unknown.is_err());
        assert!(unknown.unwrap_err().contains("Method not found"));

        // Malformed JSON returns -32700 parse error without crashing server
        {
            let mut f = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&pipe)
                .expect("open pipe for raw test");
            f.write_all(b"{invalid-json\n").expect("write malformed");
            f.flush().expect("flush");
            let mut reader = BufReader::new(f);
            let mut resp_line = String::new();
            reader.read_line(&mut resp_line).expect("read error resp");
            let resp: JsonRpcResponse =
                serde_json::from_str(&resp_line).expect("valid error jsonrpc");
            assert_eq!(resp.error.expect("must have error").code, -32700);
        }

        // Clean shutdown: set flag and send one final ping to wake ConnectNamedPipe
        shutdown.store(true, Ordering::SeqCst);
        let _ = call_named_pipe_on(&pipe, "service.ping", serde_json::json!({}));
        let join_res = server.join().expect("server thread must not panic");
        assert!(join_res.is_ok(), "server must exit cleanly: {join_res:?}");
    }
}
