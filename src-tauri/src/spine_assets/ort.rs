#[cfg(any(target_os = "android", test))]
use std::path::Path;
use std::path::PathBuf;

#[cfg(target_os = "android")]
use crate::asset_copy::panic_text;

/// Environment variable consumed by `ort`'s `load-dynamic` mode.
pub const ORT_DYLIB_ENV: &str = "ORT_DYLIB_PATH";

/// ONNX Runtime shared object, shipped only in `jniLibs`. The Android path
/// comes from `nativeLibraryDir`; the name/size/SHA pin is shared with the
/// staging script that verifies the AAR member before placing it there.
const ORT_DYLIB: (&str, u64, &str) = (
    "libonnxruntime.so",
    36_307_784,
    "cdb41e8b7d0e3cb5e000c705e9904979c3b11de6e4614d2e4398e04ae8dcb1bb",
);

/// Locate the ONNX Runtime shared library and point `ORT_DYLIB_PATH` at it:
/// Android's `nativeLibraryDir` lookup plus the environment only, with no
/// spine status or model call involved. Alignment calls this independently
/// of any spine resolution, so it never depends on the spine status call
/// having run first. An absent runtime is a hard, intelligible error.
///
/// On host builds there is no jniLibs slot to consult: the conventional
/// library name is returned without requiring a file, matching the host
/// model path's existing behaviour.
pub(crate) fn ensure_ort_dylib() -> Result<PathBuf, String> {
    #[cfg(target_os = "android")]
    {
        // `ndk_context::android_context()` panics when the runtime never
        // initialised it; callers outside spine's catch-unwind wrapper
        // (alignment) must see an error, not a panic.
        std::panic::catch_unwind(|| -> Result<PathBuf, String> {
            let dir = native_library_dir().map_err(|error| {
                format!(
                    "ONNX Runtime native library directory is missing: {error}; \
                     libonnxruntime.so is required to run models on this device — \
                     reinstall PocketLibrary, and if it persists export diagnostics"
                )
            })?;
            ensure_ort_dylib_in(&dir)
        })
        .unwrap_or_else(|payload| {
            Err(format!(
                "ONNX Runtime lookup panicked: {}",
                panic_text(payload.as_ref())
            ))
        })
    }
    #[cfg(not(target_os = "android"))]
    {
        Ok(PathBuf::from(ORT_DYLIB.0))
    }
}

/// The testable core of `ensure_ort_dylib`: require the pinned library
/// inside the given native library directory and (on Android) set
/// `ORT_DYLIB_PATH` to it.
#[cfg(any(target_os = "android", test))]
pub(crate) fn ensure_ort_dylib_in(native_library_dir: &Path) -> Result<PathBuf, String> {
    let candidate = require_native_ort(native_library_dir)?;
    #[cfg(target_os = "android")]
    set_ort_dylib(&candidate);
    Ok(candidate)
}

/// Resolve the ONNX Runtime library Android installed from `jniLibs` into
/// `nativeLibraryDir`. An absent file is a hard, intelligible error (surfaced
/// in diagnostics via `spine.log`); there is deliberately no fallback copy.
#[cfg(any(target_os = "android", test))]
fn require_native_ort(native_library_dir: &Path) -> Result<PathBuf, String> {
    let candidate = native_library_dir.join(ORT_DYLIB.0);
    if candidate.is_file() {
        Ok(candidate)
    } else {
        Err(format!(
            "ONNX Runtime library {} is missing from the APK native library \
             directory ({}); it is required to run models on this device — \
             reinstall PocketLibrary, and if it persists export diagnostics",
            ORT_DYLIB.0,
            candidate.display()
        ))
    }
}

#[cfg(target_os = "android")]
fn set_ort_dylib(path: &Path) {
    // Edition 2024 requires an unsafe block for environment mutation. The
    // value is process-wide and stable for the lifetime of the app.
    unsafe {
        std::env::set_var(ORT_DYLIB_ENV, path);
    }
}

/// Resolve `applicationInfo.nativeLibraryDir`, the directory Android installs
/// jniLibs shared objects into.
#[cfg(target_os = "android")]
fn native_library_dir() -> Result<PathBuf, String> {
    use crate::asset_copy::{android_context, jni_failure};
    use jni::JavaVM;
    use jni::objects::{JObject, JString};

    let ctx = android_context()?;
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|err| format!("JNI JavaVM::from_raw: {err}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|err| format!("JNI attach_current_thread: {err}"))?;

    // `ndk-context` holds a global reference to the app Context.
    let context = unsafe { JObject::from_raw(ctx.context() as jni::sys::jobject) };
    let app_info = env
        .call_method(
            &context,
            "getApplicationInfo",
            "()Landroid/content/pm/ApplicationInfo;",
            &[],
        )
        .and_then(|value| value.l())
        .map_err(|err| jni_failure(&mut env, "Context.getApplicationInfo", err))?;
    let dir_obj = env
        .get_field(&app_info, "nativeLibraryDir", "Ljava/lang/String;")
        .and_then(|value| value.l())
        .map_err(|err| jni_failure(&mut env, "ApplicationInfo.nativeLibraryDir", err))?;
    let dir = JString::from(dir_obj);
    let dir: String = env
        .get_string(&dir)
        .map_err(|err| jni_failure(&mut env, "read nativeLibraryDir", err))?
        .into();
    Ok(PathBuf::from(dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn absent_native_runtime_is_a_hard_error_not_a_fallback() {
        let temp = tempfile::tempdir().expect("tempdir");
        let error = require_native_ort(temp.path()).expect_err("absent native runtime must fail");
        assert!(
            error.contains("libonnxruntime.so"),
            "error must name the missing library: {error}"
        );
        assert!(
            error.contains("missing"),
            "error must say the library is missing: {error}"
        );
        assert!(
            error.contains("native library"),
            "error must name the native library directory: {error}"
        );

        let present = temp.path().join("libonnxruntime.so");
        fs::write(&present, b"elf").expect("write runtime");
        assert_eq!(
            require_native_ort(temp.path()).expect("present runtime resolves"),
            present
        );
    }

    #[test]
    fn ort_location_resolves_without_any_spine_model_call() {
        // The split-out runtime step alignment depends on: a directory
        // lookup plus the pinned filename, no spine models involved.
        let temp = tempfile::tempdir().expect("tempdir");
        let error =
            ensure_ort_dylib_in(temp.path()).expect_err("absent runtime must be a hard error");
        assert!(error.contains("libonnxruntime.so"), "unexpected: {error}");
        assert!(error.contains("missing"), "unexpected: {error}");
        assert!(error.contains("native library"), "unexpected: {error}");

        let present = temp.path().join("libonnxruntime.so");
        fs::write(&present, b"elf").expect("write runtime");
        assert_eq!(
            ensure_ort_dylib_in(temp.path()).expect("present runtime resolves"),
            present
        );

        // Host builds return the conventional name without a jniLibs slot.
        #[cfg(not(target_os = "android"))]
        assert_eq!(
            ensure_ort_dylib().expect("host runtime name"),
            PathBuf::from("libonnxruntime.so")
        );
    }
}
