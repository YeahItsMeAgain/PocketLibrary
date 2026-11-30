//! The library folder as a download destination.
//!
//! `AppDownloadSink` is declared in `lib.rs` beside the app's state, but its
//! `DownloadSink` implementation lives here so the Tauri entry point stays setup
//! only. The structure guard budgets `lib.rs` for wiring, and the streaming copy
//! added a third method to this implementation.

use crate::AppDownloadSink;
use pocketlibrary_core::DownloadSink;

#[cfg(target_os = "android")]
use crate::{android_library_uri, saf::SafDownloadSink};
#[cfg(target_os = "android")]
use tauri_plugin_android_fs::AndroidFsExt;

#[cfg(target_os = "android")]
fn sink(app: &tauri::AppHandle) -> pocketlibrary_core::Result<SafDownloadSink<'_, tauri::Wry>> {
    let uri = android_library_uri(app)?;
    let fs = app.android_fs();
    Ok(SafDownloadSink::new(fs, uri))
}

impl DownloadSink for AppDownloadSink {
    fn list_root(&self) -> pocketlibrary_core::Result<Vec<String>> {
        #[cfg(target_os = "android")]
        {
            sink(&self.app)?.list_root()
        }
        #[cfg(not(target_os = "android"))]
        {
            Err(unsupported())
        }
    }

    fn write_file(&self, name: &str, bytes: &[u8]) -> pocketlibrary_core::Result<()> {
        #[cfg(target_os = "android")]
        {
            sink(&self.app)?.write_file(name, bytes)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (name, bytes);
            Err(unsupported())
        }
    }

    fn write_file_from_path(
        &self,
        name: &str,
        source: &std::path::Path,
    ) -> pocketlibrary_core::Result<()> {
        #[cfg(target_os = "android")]
        {
            sink(&self.app)?.write_file_from_path(name, source)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (name, source);
            Err(unsupported())
        }
    }

    fn write_file_at(&self, name: &str, bytes: &[u8]) -> pocketlibrary_core::Result<String> {
        #[cfg(target_os = "android")]
        {
            sink(&self.app)?.write_file_at(name, bytes)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (name, bytes);
            Err(unsupported())
        }
    }

    fn write_file_from_path_at(
        &self,
        name: &str,
        source: &std::path::Path,
    ) -> pocketlibrary_core::Result<String> {
        #[cfg(target_os = "android")]
        {
            sink(&self.app)?.write_file_from_path_at(name, source)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (name, source);
            Err(unsupported())
        }
    }

    fn list_dir(&self, dir: &str) -> pocketlibrary_core::Result<Vec<String>> {
        #[cfg(target_os = "android")]
        {
            sink(&self.app)?.list_dir(dir)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = dir;
            Err(unsupported())
        }
    }

    fn create_dir(&self, dir: &str) -> pocketlibrary_core::Result<()> {
        #[cfg(target_os = "android")]
        {
            sink(&self.app)?.create_dir(dir)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = dir;
            Err(unsupported())
        }
    }

    fn move_file(&self, from: &str, to: &str) -> pocketlibrary_core::Result<String> {
        #[cfg(target_os = "android")]
        {
            sink(&self.app)?.move_file(from, to)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (from, to);
            Err(unsupported())
        }
    }

    fn exists(&self, path: &str) -> pocketlibrary_core::Result<bool> {
        #[cfg(target_os = "android")]
        {
            sink(&self.app)?.exists(path)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = path;
            Err(unsupported())
        }
    }

    fn remove_empty_dir(&self, dir: &str) -> pocketlibrary_core::Result<()> {
        #[cfg(target_os = "android")]
        {
            sink(&self.app)?.remove_empty_dir(dir)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = dir;
            Err(unsupported())
        }
    }
}

#[cfg(not(target_os = "android"))]
fn unsupported() -> pocketlibrary_core::Error {
    pocketlibrary_core::Error::SourceUnavailable {
        message: "Downloads need the Android build.".to_owned(),
    }
}
