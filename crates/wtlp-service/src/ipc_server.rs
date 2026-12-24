use std::ffi::c_void;
use std::io;
use std::ptr;
use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::Notify;
use windows_sys::Win32::Foundation::{BOOL, FALSE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    AllocateAndInitializeSid, CheckTokenMembership, FreeSid, PSECURITY_DESCRIPTOR,
    RevertToSelf, SECURITY_ATTRIBUTES, SECURITY_NT_AUTHORITY, TOKEN_QUERY,
};
use windows_sys::Win32::System::Pipes::ImpersonateNamedPipeClient;
use windows_sys::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};
use wtlp_core::ipc::{IpcRequest, IpcResponse, PIPE_NAME, PIPE_SDDL};

// Well-known Windows RIDs from winnt.h.
const SECURITY_BUILTIN_DOMAIN_RID: u32 = 0x0000_0020;
const DOMAIN_ALIAS_RID_ADMINS: u32 = 0x0000_0220;

use crate::service::ServiceEngine;

struct SecurityDescriptorGuard(PSECURITY_DESCRIPTOR);

impl Drop for SecurityDescriptorGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                LocalFree(self.0);
            }
        }
    }
}

fn create_pipe_instance(first_instance: bool) -> io::Result<NamedPipeServer> {
    let sddl_wide: Vec<u16> = PIPE_SDDL.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();

    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_wide.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            ptr::null_mut(),
        )
    };
    if ok == FALSE || sd.is_null() {
        return Err(io::Error::last_os_error());
    }
    let _sd_guard = SecurityDescriptorGuard(sd);

    let mut sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: FALSE,
    };

    unsafe {
        ServerOptions::new()
            .first_pipe_instance(first_instance)
            .reject_remote_clients(true)
            .max_instances(8)
            .create_with_security_attributes_raw(PIPE_NAME, (&mut sa as *mut SECURITY_ATTRIBUTES).cast::<c_void>())
    }
}

/// Checks whether the connected named-pipe client belongs to Built-in Administrators
/// or LocalSystem. Always reverts impersonation before returning.
fn client_is_admin(pipe: &NamedPipeServer) -> bool {
    use std::os::windows::io::AsRawHandle;
    let handle = pipe.as_raw_handle();

    let impersonated = unsafe { ImpersonateNamedPipeClient(handle) };
    if impersonated == FALSE {
        return false;
    }

    let is_admin = unsafe {
        let mut token = ptr::null_mut();
        let opened = OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token);
        if opened == FALSE || token.is_null() {
            false
        } else {
            let mut admin_sid = ptr::null_mut();
            let authority = SECURITY_NT_AUTHORITY;
            let sid_ok = AllocateAndInitializeSid(
                &authority,
                2,
                SECURITY_BUILTIN_DOMAIN_RID,
                DOMAIN_ALIAS_RID_ADMINS,
                0,
                0,
                0,
                0,
                0,
                0,
                &mut admin_sid,
            );
            let mut member: BOOL = FALSE;
            let checked = if sid_ok != FALSE && !admin_sid.is_null() {
                let r = CheckTokenMembership(token, admin_sid, &mut member);
                FreeSid(admin_sid);
                r != FALSE
            } else {
                false
            };
            windows_sys::Win32::Foundation::CloseHandle(token);
            checked && member != FALSE
        }
    };

    unsafe {
        RevertToSelf();
    }
    is_admin
}

pub async fn run_ipc_server(engine: Arc<ServiceEngine>, shutdown: Arc<Notify>) {
    let mut first = true;
    loop {
        let server = match create_pipe_instance(first) {
            Ok(s) => s,
            Err(e) => {
                tracing::error!(error = %e, first_instance = first, "failed to create named pipe server");
                tokio::select! {
                    _ = shutdown.notified() => return,
                    _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => continue,
                }
            }
        };
        first = false;

        tokio::select! {
            _ = shutdown.notified() => {
                tracing::info!("IPC server shutting down");
                return;
            }
            res = server.connect() => {
                if let Err(e) = res {
                    tracing::warn!(error = %e, "named pipe connect failed");
                    continue;
                }
                let engine_clone = Arc::clone(&engine);
                tokio::spawn(async move {
                    if let Err(e) = handle_client(server, engine_clone).await {
                        tracing::debug!(error = %e, "IPC client session ended with error");
                    }
                });
            }
        }
    }
}

async fn handle_client(server: NamedPipeServer, engine: Arc<ServiceEngine>) -> io::Result<()> {
    let is_admin = client_is_admin(&server);
    let (reader, mut writer) = tokio::io::split(server);
    let mut lines = BufReader::new(reader).lines();

    if let Some(line) = lines.next_line().await? {
        let response = match serde_json::from_str::<IpcRequest>(&line) {
            Ok(req) => {
                tracing::info!(cmd = ?req, is_admin, "IPC request received");
                if req.requires_admin() && !is_admin {
                    tracing::warn!(cmd = ?req, is_admin, "IPC request denied (requires admin)");
                    IpcResponse::err(
                        "access denied: this command requires an elevated Administrator session",
                    )
                } else {
                    engine.handle_request(req)
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, is_admin, "invalid IPC JSON request");
                IpcResponse::err(format!("invalid JSON request: {e}"))
            }
        };

        let mut payload = serde_json::to_vec(&response)
            .unwrap_or_else(|_| br#"{"status":"error","message":"serialization failed"}"#.to_vec());
        payload.push(b'\n');
        writer.write_all(&payload).await?;
        writer.flush().await?;
    }
    Ok(())
}
