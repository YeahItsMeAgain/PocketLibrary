use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Startup recovery sweep for half-renamed installs. When a process dies
/// between moving the old install aside as `.<tag>.old-<pid>` and renaming
/// the staged replacement into place, exactly one of these holds on the
/// next launch:
///
/// - `<tag>` exists: the install completed (or never started), so every
///   backup for it is stale and is removed;
/// - `<tag>` is missing: the newest backup (by modification time) is
///   renamed back to `<tag>`, restoring the previous working install, and
///   the remaining backups are removed.
///
/// Only `root`'s immediate children are enumerated, and only names matching
/// the backup pattern are touched. Returns the backup paths handled
/// (removed, or restored from), for logging.
pub(crate) fn recover_old_backups(root: &Path) -> Result<Vec<PathBuf>, String> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut groups: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let entries =
        fs::read_dir(root).map_err(|error| format!("read {}: {error}", root.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("read {}: {error}", root.display()))?;
        if !entry
            .file_type()
            .map(|file_type| file_type.is_dir())
            .unwrap_or(false)
        {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix('.') else {
            continue;
        };
        let Some(index) = rest.find(".old-") else {
            continue;
        };
        let (tag, pid) = rest.split_at(index);
        let pid = &pid[".old-".len()..];
        if tag.is_empty() || pid.is_empty() || pid.parse::<u64>().is_err() {
            continue;
        }
        groups.entry(tag.to_owned()).or_default().push(entry.path());
    }

    let mut handled = Vec::new();
    for (tag, backups) in groups {
        let target = root.join(&tag);
        if target.exists() {
            for backup in backups {
                fs::remove_dir_all(&backup)
                    .map_err(|error| format!("remove {}: {error}", backup.display()))?;
                handled.push(backup);
            }
        } else {
            let newest = backups
                .iter()
                .max_by_key(|backup| {
                    (
                        fs::metadata(backup)
                            .and_then(|meta| meta.modified())
                            .unwrap_or(UNIX_EPOCH),
                        (*backup).clone(),
                    )
                })
                .expect("a group has at least one backup")
                .clone();
            fs::rename(&newest, &target).map_err(|error| {
                format!(
                    "restore {} to {}: {error}",
                    newest.display(),
                    target.display()
                )
            })?;
            handled.push(newest.clone());
            for backup in backups {
                if backup == newest {
                    continue;
                }
                let _ = fs::remove_dir_all(&backup);
                handled.push(backup);
            }
        }
    }
    Ok(handled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_removes_stale_backups_when_the_install_is_present() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("models");
        let target = root.join("spine-v1");
        fs::create_dir_all(&target).expect("target");
        fs::write(target.join("model.bin"), b"current").expect("current sentinel");
        for pid in [111, 222] {
            let backup = root.join(format!(".spine-v1.old-{pid}"));
            fs::create_dir_all(&backup).expect("backup");
            fs::write(backup.join("model.bin"), b"stale").expect("stale sentinel");
        }
        let keep = root.join("keepme");
        fs::create_dir_all(&keep).expect("unrelated dir");

        let handled = recover_old_backups(&root).expect("sweep");

        assert_eq!(handled.len(), 2, "both stale backups handled");
        assert_eq!(fs::read(target.join("model.bin")).unwrap(), b"current");
        assert!(keep.exists(), "unrelated entries are untouched");
        assert!(
            recover_old_backups(&temp.path().join("nowhere"))
                .expect("missing root")
                .is_empty()
        );
    }

    #[test]
    fn sweep_restores_the_newest_backup_when_the_install_is_missing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("models");
        let older = root.join(".spine-v1.old-111");
        fs::create_dir_all(&older).expect("older backup");
        fs::write(older.join("model.bin"), b"older").expect("older sentinel");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let newer = root.join(".spine-v1.old-222");
        fs::create_dir_all(&newer).expect("newer backup");
        fs::write(newer.join("model.bin"), b"newer").expect("newer sentinel");

        let handled = recover_old_backups(&root).expect("sweep");

        assert_eq!(handled.len(), 2);
        assert_eq!(
            fs::read(root.join("spine-v1/model.bin")).unwrap(),
            b"newer",
            "process death mid-rename restores the newest backup"
        );
        assert!(!older.exists() && !newer.exists(), "backups were consumed");
    }
}
