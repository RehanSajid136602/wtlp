#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, WindowEvent};

const PIPE_NAME: &str = r"\\.\pipe\wtlp";

fn send_pipe(payload: serde_json::Value) -> Result<serde_json::Value, String> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(PIPE_NAME)
        .map_err(|e| format!("Cannot connect to wtlp service ({PIPE_NAME}): {e}"))?;

    let mut line = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    line.push(b'\n');
    file.write_all(&line).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;

    let mut reader = BufReader::new(file);
    let mut resp = String::new();
    reader.read_line(&mut resp).map_err(|e| e.to_string())?;
    let parsed: serde_json::Value = serde_json::from_str(&resp).map_err(|e| e.to_string())?;
    if parsed.get("status").and_then(|v| v.as_str()) == Some("error") {
        let msg = parsed
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("service returned error");
        return Err(msg.to_string());
    }
    Ok(parsed)
}

fn unwrap_data(resp: serde_json::Value) -> serde_json::Value {
    resp.get("data").cloned().unwrap_or(resp)
}

#[tauri::command]
fn ipc_status() -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "status" })).map(unwrap_data)
}

#[tauri::command]
fn ipc_stat() -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "stat" })).map(unwrap_data)
}

#[tauri::command]
fn ipc_get_config() -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "get_config" })).map(unwrap_data)
}

#[tauri::command]
fn ipc_save_config(config: serde_json::Value) -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "save_config", "config": config }))
}

#[tauri::command]
fn ipc_set_profile(profile: String) -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "set_profile", "profile": profile }))
}

#[tauri::command]
fn ipc_set_preset(name: String) -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "set_preset", "name": name }))
}

#[tauri::command]
fn ipc_set_auto_switch(enabled: bool) -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "set_auto_switch", "enabled": enabled }))
}

#[tauri::command]
fn ipc_set_exclusive_mode(enabled: bool) -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "set_exclusive_mode", "enabled": enabled }))
}

#[tauri::command]
fn ipc_set_paused(paused: bool) -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "set_paused", "paused": paused }))
}

#[tauri::command]
fn ipc_get_conflicts() -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "get_conflicts" })).map(unwrap_data)
}

#[tauri::command]
fn ipc_get_logs(tail: usize, errors_only: bool) -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "get_logs", "tail": tail, "errors_only": errors_only }))
        .map(unwrap_data)
}

#[tauri::command]
fn ipc_get_report(since: String) -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "get_report", "since": since })).map(unwrap_data)
}

#[tauri::command]
fn ipc_export_logs() -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "export_logs" }))
}

#[tauri::command]
fn ipc_revert() -> Result<serde_json::Value, String> {
    send_pipe(serde_json::json!({ "cmd": "revert" }))
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let open_item = MenuItem::with_id(app, "open", "Open Window", true, None::<&str>)?;
            let auto_item = MenuItem::with_id(app, "auto", "Auto (AC/BAT)", true, None::<&str>)?;
            let bat_max = MenuItem::with_id(app, "preset_battery_max", "Battery Max", true, None::<&str>)?;
            let balanced = MenuItem::with_id(app, "preset_balanced_dev", "Balanced Dev", true, None::<&str>)?;
            let full_perf = MenuItem::with_id(app, "preset_full_performance", "Full Performance", true, None::<&str>)?;
            let pause_item = MenuItem::with_id(app, "pause", "Pause Control", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit UI (keep service)", true, None::<&str>)?;

            let menu = Menu::with_items(
                app,
                &[&open_item, &auto_item, &bat_max, &balanced, &full_perf, &pause_item, &quit_item],
            )?;

            TrayIconBuilder::new()
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "auto" => {
                        let _ = send_pipe(serde_json::json!({ "cmd": "set_auto_switch", "enabled": true }));
                    }
                    "preset_battery_max" => {
                        let _ = send_pipe(serde_json::json!({ "cmd": "set_preset", "name": "battery-max" }));
                    }
                    "preset_balanced_dev" => {
                        let _ = send_pipe(serde_json::json!({ "cmd": "set_preset", "name": "balanced-dev" }));
                    }
                    "preset_full_performance" => {
                        let _ = send_pipe(serde_json::json!({ "cmd": "set_preset", "name": "full-performance" }));
                    }
                    "pause" => {
                        let _ = send_pipe(serde_json::json!({ "cmd": "set_paused", "paused": true }));
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            // Minimize to tray instead of closing; Rust service always keeps running.
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            ipc_status,
            ipc_stat,
            ipc_get_config,
            ipc_save_config,
            ipc_set_profile,
            ipc_set_preset,
            ipc_set_auto_switch,
            ipc_set_exclusive_mode,
            ipc_set_paused,
            ipc_get_conflicts,
            ipc_get_logs,
            ipc_get_report,
            ipc_export_logs,
            ipc_revert
        ])
        .run(tauri::generate_context!())
        .expect("error while running wtlp tray");
}
