use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::asset_copy::panic_text;

/// The dedicated spine log. It is also copied into the diagnostics export.
pub fn log_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("spine").join("spine.log")
}

/// Append one line to `<app_data>/spine/spine.log`. Logging must never fail the
/// caller: every error is ignored.
pub fn log(app_data_dir: &Path, message: &str) {
    let path = log_path(app_data_dir);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let line = message.replace('\r', "").replace('\n', "\\n");
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{millis} {line}");
    }
}

/// Chain a hook that writes the panic message and location to `spine.log`
/// before the previous hook runs.
pub fn install_panic_hook(app_data_dir: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|location| format!("{}:{}", location.file(), location.line()))
            .unwrap_or_else(|| "unknown location".to_owned());
        log(
            &app_data_dir,
            &format!("panic: {} at {location}", panic_text(info.payload())),
        );
        previous(info);
    }));
}

/// Copy the panic logs into the app's own external files directory so they can
/// be read without a computer.
///
/// The panic hooks write to app-private storage, which nothing but a debug
/// bridge can reach. On a device whose app dies during page boot, the reader
/// has no way to send the message this file exists to carry. Mirroring at the
/// earliest point of every launch — before any IPC can panic — puts the
/// previous launch's panic text into the device's shared Download folder under
/// `PocketLibrary-logs/`, which any file manager opens from its front page.
///
/// Every failure is ignored: this must never be the thing that breaks a boot.
pub fn mirror_logs_to_external(app: &tauri::AppHandle, data_dir: &Path) {
    // The user's shared Download folder via MediaStore: a file manager shows it
    // on the front page, which is the point when the reader has no computer.
    // No permission is needed on API 30+ for files the app creates itself.
    use tauri_plugin_android_fs::{AndroidFsExt, PublicDir};
    let storage = app.android_fs().public_storage();
    for name in ["spine.log", "diagnostics.log"] {
        let source = if name == "spine.log" {
            log_path(data_dir)
        } else {
            data_dir.join(name)
        };
        let Ok(text) = fs::read_to_string(&source) else {
            continue;
        };
        let _ = storage.write_new(
            None,
            PublicDir::GeneralPurpose(tauri_plugin_android_fs::PublicGeneralPurposeDir::Download),
            format!("PocketLibrary-logs/{name}"),
            Some("text/plain"),
            text,
        );
    }
}
