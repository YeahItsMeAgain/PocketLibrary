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

impl DownloadSink for AppDownloadSink {
    fn list_root(&self) -> pocketlibrary_core::Result<Vec<String>> {
        #[cfg(target_os = "android")]
        {
            let uri = android_library_uri(&self.app)?;
            let fs = self.app.android_fs();
            SafDownloadSink::new(fs, uri).list_root()
        }
        #[cfg(not(target_os = "android"))]
        {
            Err(pocketlibrary_core::Error::SourceUnavailable {
                message: "Downloads need the Android build.".to_owned(),
            })
        }
    }

    fn write_file(&self, name: &str, bytes: &[u8]) -> pocketlibrary_core::Result<()> {
        #[cfg(target_os = "android")]
        {
            let uri = android_library_uri(&self.app)?;
            let fs = self.app.android_fs();
            SafDownloadSink::new(fs, uri).write_file(name, bytes)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (name, bytes);
            Err(pocketlibrary_core::Error::SourceUnavailable {
                message: "Downloads need the Android build.".to_owned(),
            })
        }
    }

    fn write_file_from_path(
        &self,
        name: &str,
        source: &std::path::Path,
    ) -> pocketlibrary_core::Result<()> {
        #[cfg(target_os = "android")]
        {
            let uri = android_library_uri(&self.app)?;
            let fs = self.app.android_fs();
            SafDownloadSink::new(fs, uri).write_file_from_path(name, source)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (name, source);
            Err(pocketlibrary_core::Error::SourceUnavailable {
                message: "Downloads need the Android build.".to_owned(),
            })
        }
    }
}
