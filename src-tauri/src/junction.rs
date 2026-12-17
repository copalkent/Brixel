use std::fs;
use std::path::{Path, PathBuf};

/// Creates or updates a Windows NTFS directory junction at `link_path` pointing to `target_dir`.
/// Does not require Administrator privileges on Windows and uses no shell invocations.
pub fn set_directory_junction(link_path: &Path, target_dir: &Path) -> Result<(), String> {
    if !target_dir.exists() || !target_dir.is_dir() {
        return Err(format!(
            "Junction target does not exist or is not a directory: {}",
            target_dir.display()
        ));
    }

    if let Some(parent) = link_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create parent directory {}: {e}", parent.display()))?;
    }

    // Remove existing junction or empty directory safely before re-creating.
    if link_path.exists() || junction::exists(link_path).unwrap_or(false) {
        if junction::exists(link_path).unwrap_or(false) {
            junction::delete(link_path).map_err(|e| {
                format!(
                    "Failed to remove existing junction {}: {e}",
                    link_path.display()
                )
            })?;
            // Wait/remove directory entry if delete left an empty directory stub.
            if link_path.exists() {
                let _ = fs::remove_dir(link_path);
            }
        } else if link_path.is_dir() {
            fs::remove_dir(link_path).map_err(|e| {
                format!(
                    "Cannot replace non-junction directory {}: {e}",
                    link_path.display()
                )
            })?;
        } else {
            fs::remove_file(link_path).map_err(|e| {
                format!(
                    "Cannot replace existing file {}: {e}",
                    link_path.display()
                )
            })?;
        }
    }

    junction::create(target_dir, link_path).map_err(|e| {
        format!(
            "Failed to create directory junction {} -> {}: {e}",
            link_path.display(),
            target_dir.display()
        )
    })?;

    Ok(())
}

/// Reads the current target of the directory junction at `link_path`, if present.
pub fn get_junction_target(link_path: &Path) -> Option<PathBuf> {
    if junction::exists(link_path).unwrap_or(false) {
        junction::get_target(link_path).ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn creates_and_updates_junction_without_admin() {
        let dir = tempdir().expect("tempdir");
        let target_a = dir.path().join("php-8.3");
        let target_b = dir.path().join("php-8.4");
        fs::create_dir_all(&target_a).unwrap();
        fs::create_dir_all(&target_b).unwrap();
        fs::write(target_a.join("php.exe"), b"a").unwrap();
        fs::write(target_b.join("php.exe"), b"b").unwrap();

        let link = dir.path().join("active-php");
        set_directory_junction(&link, &target_a).expect("create junction A");
        assert!(link.join("php.exe").is_file());

        set_directory_junction(&link, &target_b).expect("switch junction B");
        let current = get_junction_target(&link).expect("read junction target");
        let current_norm = current.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();
        assert!(current_norm.ends_with("php-8.4"));
    }
}

