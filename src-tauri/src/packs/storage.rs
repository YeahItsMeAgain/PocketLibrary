use std::path::Path;

/// Keep this much free after a pack so the first decode is safe.
pub(crate) const STORAGE_HEADROOM: u64 = 64 * 1024 * 1024;

/// Bytes a pack download must leave free: the installed bundle and the
/// incoming pack bytes coexist (the `.part`, then the staged install beside
/// any previous install), so the guard reserves both — the ~2× rule — plus
/// headroom.
pub(crate) fn required_bytes(installed_bytes: u64, incoming_bytes: u64) -> u64 {
    installed_bytes
        .saturating_add(incoming_bytes)
        .saturating_add(STORAGE_HEADROOM)
}

/// Refuse when `available` free bytes cannot cover `required`. `None` means
/// the platform could not answer, which never refuses a download.
pub(crate) fn check_storage(available: Option<u64>, required: u64) -> Result<(), String> {
    let Some(available) = available else {
        return Ok(());
    };
    if available < required {
        return Err(format!(
            "This download needs {} MB free; only {} MB is available.",
            required / (1024 * 1024),
            available / (1024 * 1024)
        ));
    }
    Ok(())
}

/// Free bytes on the volume holding `path`, when the platform can answer.
#[cfg(unix)]
pub(crate) fn available_bytes(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt as _;

    let mut probe = path.to_path_buf();
    while !probe.exists() {
        if !probe.pop() {
            return None;
        }
    }
    let c_path = CString::new(probe.as_os_str().as_bytes()).ok()?;
    // SAFETY: `statvfs` only writes into the provided struct and reads the
    // NUL-terminated path; both are valid for the duration of the call.
    unsafe {
        let mut stats: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c_path.as_ptr(), &mut stats) != 0 {
            return None;
        }
        Some((stats.f_bavail as u64).saturating_mul(stats.f_frsize as u64))
    }
}

#[cfg(not(unix))]
pub(crate) fn available_bytes(_path: &Path) -> Option<u64> {
    None
}

/// Refuse before any `.part` grows when the device cannot hold the installed
/// bundle and the incoming pack bytes side by side, plus headroom.
pub(crate) fn storage_guard(
    path: &Path,
    installed_bytes: u64,
    incoming_bytes: u64,
) -> Result<(), String> {
    check_storage(
        available_bytes(path),
        required_bytes(installed_bytes, incoming_bytes),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_guard_reserves_installed_plus_incoming_plus_headroom() {
        // 100 MB installed + 61 MB incoming: the guard needs both, not one.
        let required = required_bytes(100_000_000, 61_000_000);
        assert_eq!(required, 161_000_000 + STORAGE_HEADROOM);
        assert!(check_storage(Some(required), required).is_ok());
        assert!(check_storage(Some(required - 1), required).is_err());
        // Only room for the pack alone is not enough.
        assert!(check_storage(Some(61_000_000), required).is_err());
        // Unknown free space never refuses.
        assert!(check_storage(None, required).is_ok());
    }
}
