// Wired into routes.rs during integration.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AutomationScript {
    pub name: String,
    pub path: String,
    pub executable: bool,
    pub size_bytes: u64,
}

fn is_executable(path: &Path, meta: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        let _ = path;
        (meta.permissions().mode() & 0o111) != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        path.extension()
            .and_then(|e| e.to_str())
            .map(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "exe" | "bat" | "cmd" | "ps1" | "sh"
                )
            })
            .unwrap_or(false)
    }
}

/// Safely scans `<workspace_dir>/automations/` for persona-owned automation scripts.
/// Skips `README.md`, dotfiles, symlinks, and subdirectories, returning entries sorted by name.
pub fn list_workspace_automations(workspace_dir: &Path) -> Vec<AutomationScript> {
    let automations_dir = workspace_dir.join("automations");

    // Never follow a symlinked automations directory.
    let Ok(dir_meta) = fs::symlink_metadata(&automations_dir) else {
        return Vec::new();
    };
    if dir_meta.file_type().is_symlink() || !dir_meta.file_type().is_dir() {
        return Vec::new();
    }

    let Ok(entries) = fs::read_dir(&automations_dir) else {
        return Vec::new();
    };

    let mut scripts = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "README.md" || name.starts_with('.') {
            continue;
        }

        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let ft = meta.file_type();
        if ft.is_symlink() || !ft.is_file() {
            continue;
        }

        scripts.push(AutomationScript {
            name,
            path: path.to_string_lossy().to_string(),
            executable: is_executable(&path, &meta),
            size_bytes: meta.len(),
        });
    }

    scripts.sort_by(|a, b| a.name.cmp(&b.name));
    scripts
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn temp_workspace(prefix: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("clankers-auto-test-{prefix}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_list_workspace_automations_missing_and_empty_dir() {
        let ws = temp_workspace("empty");

        // Missing automations/ dir -> empty vec
        assert!(list_workspace_automations(&ws).is_empty());

        // Empty automations/ dir -> empty vec
        fs::create_dir_all(ws.join("automations")).unwrap();
        assert!(list_workspace_automations(&ws).is_empty());

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn test_list_workspace_automations_lists_sorted_and_skips_readme_dotfiles_and_subdirs() {
        let ws = temp_workspace("listing");
        let auto_dir = ws.join("automations");
        fs::create_dir_all(&auto_dir).unwrap();

        fs::write(auto_dir.join("README.md"), "# Automations\n").unwrap();
        fs::write(auto_dir.join(".hidden.sh"), "#!/bin/sh\n").unwrap();
        fs::create_dir_all(auto_dir.join("nested_dir")).unwrap();

        let b_path = auto_dir.join("zeta_poll.sh");
        let a_path = auto_dir.join("alpha_check.py");
        fs::write(&b_path, "#!/bin/sh\necho hi\n").unwrap();
        fs::write(&a_path, "print('ok')\n").unwrap();

        #[cfg(unix)]
        {
            fs::set_permissions(&b_path, fs::Permissions::from_mode(0o755)).unwrap();
            fs::set_permissions(&a_path, fs::Permissions::from_mode(0o644)).unwrap();
        }

        let scripts = list_workspace_automations(&ws);
        assert_eq!(scripts.len(), 2);
        assert_eq!(scripts[0].name, "alpha_check.py");
        assert_eq!(scripts[0].path, a_path.to_string_lossy());
        assert_eq!(scripts[0].size_bytes, "print('ok')\n".len() as u64);

        assert_eq!(scripts[1].name, "zeta_poll.sh");
        assert_eq!(scripts[1].path, b_path.to_string_lossy());
        assert_eq!(scripts[1].size_bytes, "#!/bin/sh\necho hi\n".len() as u64);

        let serialized = serde_json::to_value(&scripts[1]).unwrap();
        assert_eq!(serialized["name"], "zeta_poll.sh");
        assert_eq!(serialized["path"], b_path.to_string_lossy().as_ref());
        assert_eq!(serialized["size_bytes"], "#!/bin/sh\necho hi\n".len() as u64);

        #[cfg(unix)]
        {
            assert!(!scripts[0].executable);
            assert!(scripts[1].executable);
        }

        let _ = fs::remove_dir_all(&ws);
    }

    #[cfg(unix)]
    #[test]
    fn test_list_workspace_automations_skips_symlinks() {
        use std::os::unix::fs::symlink;

        let ws = temp_workspace("symlinks");
        let outside = temp_workspace("outside");
        let auto_dir = ws.join("automations");
        fs::create_dir_all(&auto_dir).unwrap();

        let real_script = auto_dir.join("real.sh");
        fs::write(&real_script, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&real_script, fs::Permissions::from_mode(0o755)).unwrap();

        let external_target = outside.join("secret.sh");
        fs::write(&external_target, "secret").unwrap();

        symlink(&external_target, auto_dir.join("linked.sh")).unwrap();
        symlink(outside.join("does-not-exist"), auto_dir.join("dangling.sh")).unwrap();

        let scripts = list_workspace_automations(&ws);
        assert_eq!(scripts.len(), 1);
        assert_eq!(scripts[0].name, "real.sh");
        assert!(scripts[0].executable);

        // If automations/ itself is a symlink to another dir, return empty
        let ws_sym_dir = temp_workspace("symdir");
        symlink(&outside, ws_sym_dir.join("automations")).unwrap();
        assert!(list_workspace_automations(&ws_sym_dir).is_empty());

        let _ = fs::remove_dir_all(&ws);
        let _ = fs::remove_dir_all(&outside);
        let _ = fs::remove_dir_all(&ws_sym_dir);
    }
}
