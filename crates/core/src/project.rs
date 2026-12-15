use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::models::{UNCATEGORIZED_PROJECT_ID, UNCATEGORIZED_PROJECT_NAME};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedProject {
    pub id: String,
    pub name: String,
    pub root_path: Option<String>,
}

impl ResolvedProject {
    pub fn uncategorized() -> Self {
        Self {
            id: UNCATEGORIZED_PROJECT_ID.to_string(),
            name: UNCATEGORIZED_PROJECT_NAME.to_string(),
            root_path: None,
        }
    }
}

/// Resolves the project root from hook metadata (`workspacePaths` and `cwd`).
///
/// Priority:
/// 1. First valid non-generic path in `workspace_paths`.
/// 2. Nearest ancestor containing `.git` starting from `cwd` (excluding `$HOME` and `/`).
/// 3. Non-generic `cwd` if provided.
/// 4. Fallback to the built-in「未归类」bucket (`root_path = None`).
pub fn resolve_project(workspace_paths: &[String], cwd: Option<&str>) -> ResolvedProject {
    let home = dirs::home_dir();

    if let Some(ws) = workspace_paths
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty() && !is_generic_path(Path::new(s), home.as_deref()))
    {
        return from_project_path(Path::new(ws));
    }

    if let Some(cwd_str) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
        let cwd_path = Path::new(cwd_str);
        if is_generic_path(cwd_path, home.as_deref()) {
            return ResolvedProject::uncategorized();
        }
        if let Some(git_root) = find_git_root(cwd_path, home.as_deref()) {
            return from_project_path(&git_root);
        }
        return from_project_path(cwd_path);
    }

    ResolvedProject::uncategorized()
}

pub fn normalize_project_path(path: &Path) -> String {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let s = canonical.to_string_lossy();
    if s == "/" {
        "/".to_string()
    } else {
        s.trim_end_matches('/').to_string()
    }
}

pub fn from_project_path(path: &Path) -> ResolvedProject {
    let path_str = normalize_project_path(path);
    let normalized_path = Path::new(&path_str);
    let name = normalized_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| path_str.clone());

    let mut hasher = Sha256::new();
    hasher.update(path_str.as_bytes());
    let hash = format!("{:x}", hasher.finalize());
    let id = format!("proj_{}", &hash[..16]);

    ResolvedProject {
        id,
        name,
        root_path: Some(path_str),
    }
}

fn find_git_root(start: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let mut current = Some(start);
    while let Some(dir) = current {
        if is_generic_path(dir, home) {
            break;
        }
        if dir.join(".git").exists() {
            return Some(dir.to_path_buf());
        }
        current = dir.parent();
    }
    None
}

fn is_generic_path(path: &Path, home: Option<&Path>) -> bool {
    let clean = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let s = clean.to_string_lossy();
    if s == "/" || s == "/tmp" || s == "/private/tmp" || s == "/var/tmp" || s == "/private/var/tmp"
    {
        return true;
    }
    if let Some(h) = home {
        let clean_h = h.canonicalize().unwrap_or_else(|_| h.to_path_buf());
        if clean == clean_h {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn resolves_workspace_path_first() {
        let dir = tempdir().unwrap();
        let ws = dir.path().join("my-service");
        fs::create_dir_all(&ws).unwrap();

        let proj = resolve_project(&[ws.to_string_lossy().to_string()], Some("/tmp"));
        assert_eq!(proj.name, "my-service");
        assert!(proj.root_path.is_some());
        assert_ne!(proj.id, UNCATEGORIZED_PROJECT_ID);
    }

    #[test]
    fn falls_back_to_git_root_from_subdir_cwd() {
        let dir = tempdir().unwrap();
        let repo = dir.path().join("awesome-repo");
        let sub = repo.join("packages/web");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(&sub).unwrap();

        let proj = resolve_project(&[], Some(&sub.to_string_lossy()));
        assert_eq!(proj.name, "awesome-repo");
        assert!(proj.root_path.unwrap().ends_with("awesome-repo"));
    }

    #[test]
    fn classifies_home_and_tmp_as_uncategorized() {
        let proj_tmp = resolve_project(&[], Some("/tmp"));
        assert_eq!(proj_tmp.id, UNCATEGORIZED_PROJECT_ID);
        assert!(proj_tmp.root_path.is_none());

        if let Some(home) = dirs::home_dir() {
            let proj_home = resolve_project(&[], Some(&home.to_string_lossy()));
            assert_eq!(proj_home.id, UNCATEGORIZED_PROJECT_ID);
        }
    }
}
