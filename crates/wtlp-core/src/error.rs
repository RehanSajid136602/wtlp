use thiserror::Error;

pub type Result<T> = std::result::Result<T, WtlpError>;

#[derive(Debug, Error)]
pub enum WtlpError {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("snapshot error: {0}")]
    Snapshot(String),

    #[error("Win32 API `{api}` failed with error code {code} (0x{code:08x}): {message}")]
    Win32 {
        api: &'static str,
        code: u32,
        message: String,
    },

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("TOML parse error: {0}")]
    TomlDe(#[from] toml::de::Error),

    #[error("TOML serialize error: {0}")]
    TomlSer(#[from] toml::ser::Error),

    #[error("invalid GUID `{0}`")]
    InvalidGuid(String),

    #[error("access denied: {0}")]
    AccessDenied(String),

    #[error("unsupported on this platform: {0}")]
    Unsupported(String),

    #[error("IPC error: {0}")]
    Ipc(String),
}

impl WtlpError {
    pub fn win32(api: &'static str, code: u32) -> Self {
        let message = format_win32_error(code);
        Self::Win32 { api, code, message }
    }
}

#[cfg(windows)]
fn format_win32_error(code: u32) -> String {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        FormatMessageW, FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS,
    };

    let mut buf = [0u16; 512];
    let len = unsafe {
        FormatMessageW(
            FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
            std::ptr::null(),
            code,
            0,
            buf.as_mut_ptr(),
            buf.len() as u32,
            std::ptr::null(),
        )
    };
    if len == 0 {
        return "unknown Win32 error".to_string();
    }
    String::from_utf16_lossy(&buf[..len as usize])
        .trim()
        .to_string()
}

#[cfg(not(windows))]
fn format_win32_error(code: u32) -> String {
    format!("Win32 error {code}")
}
