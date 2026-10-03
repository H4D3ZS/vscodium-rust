use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct ExplorerCreateState {
    pub is_dir: bool,
    pub name: String,
    pub parent_dir: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct FileNode {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_expanded: bool,
    pub children: Vec<FileNode>,
}

impl FileNode {
    pub fn populate_tree(dir: &Path, out: &mut Vec<FileNode>, depth_limit: usize) {
        if depth_limit == 0 || !dir.is_dir() {
            return;
        }
        if let Ok(entries) = std::fs::read_dir(dir) {
            let mut items = Vec::new();
            for entry in entries.flatten() {
                // Prevent infinite recursion on Windows directory junctions and symlinks
                if let Ok(ft) = entry.file_type() {
                    if ft.is_symlink() {
                        continue;
                    }
                }
                let p = entry.path();
                let name = p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                if name == ".git" || name == "target" || name == "node_modules" {
                    continue;
                }
                let is_dir = p.is_dir();
                let mut children = Vec::new();
                if is_dir && depth_limit > 1 {
                    Self::populate_tree(&p, &mut children, depth_limit - 1);
                }
                items.push(FileNode {
                    name,
                    path: p.to_string_lossy().to_string(),
                    is_dir,
                    is_expanded: false,
                    children,
                });
            }
            items.sort_by(|a, b| {
                if a.is_dir == b.is_dir {
                    a.name.cmp(&b.name)
                } else if a.is_dir {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                }
            });
            *out = items;
        }
    }

    pub fn toggle_in_nodes(nodes: &mut [FileNode], path: &str) -> bool {
        for node in nodes.iter_mut() {
            if node.path == path {
                node.is_expanded = !node.is_expanded;
                if node.is_dir && node.is_expanded && node.children.is_empty() {
                    Self::populate_tree(Path::new(&node.path), &mut node.children, 1);
                }
                return true;
            }
            if node.is_dir && Self::toggle_in_nodes(&mut node.children, path) {
                return true;
            }
        }
        false
    }

    /// Recursively expand a directory and all its parent directories down to `target_path`.
    /// Automatically populates children if the node was not yet expanded.
    pub fn expand_path(nodes: &mut [FileNode], target_path: &Path) -> bool {
        let norm_target = target_path
            .canonicalize()
            .unwrap_or_else(|_| target_path.to_path_buf());
        let target_str = if cfg!(windows) {
            norm_target.to_string_lossy().to_lowercase().replace('/', "\\")
        } else {
            norm_target.to_string_lossy().to_string()
        };

        let mut matched_any = false;
        for node in nodes.iter_mut() {
            if node.is_dir {
                let node_p = Path::new(&node.path);
                let norm_node = node_p
                    .canonicalize()
                    .unwrap_or_else(|_| node_p.to_path_buf());
                let node_str = if cfg!(windows) {
                    norm_node.to_string_lossy().to_lowercase().replace('/', "\\")
                } else {
                    norm_node.to_string_lossy().to_string()
                };

                let is_exact = node_str == target_str;
                let is_parent_of_target = target_str.starts_with(&node_str)
                    && (target_str.len() == node_str.len()
                        || target_str[node_str.len()..].starts_with(std::path::MAIN_SEPARATOR)
                        || target_str[node_str.len()..].starts_with('/')
                        || target_str[node_str.len()..].starts_with('\\'));

                if is_exact || is_parent_of_target {
                    node.is_expanded = true;
                    if node.children.is_empty() {
                        Self::populate_tree(node_p, &mut node.children, 1);
                    }
                    matched_any = true;
                    if !is_exact {
                        Self::expand_path(&mut node.children, target_path);
                    }
                }
            }
        }
        matched_any
    }
}

/// Case-insensitive on Windows and slash-normalized comparison of two filesystem paths.
pub fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    let norm_a = a.canonicalize().unwrap_or_else(|_| a.to_path_buf());
    let norm_b = b.canonicalize().unwrap_or_else(|_| b.to_path_buf());
    if norm_a == norm_b {
        return true;
    }
    if cfg!(windows) {
        norm_a.to_string_lossy().to_lowercase().replace('/', "\\")
            == norm_b.to_string_lossy().to_lowercase().replace('/', "\\")
    } else {
        false
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_explorer_create_state_default() {
        let state = ExplorerCreateState::default();
        assert!(!state.is_dir);
        assert!(state.name.is_empty());
        assert!(state.parent_dir.is_none());
    }

    #[test]
    fn test_populate_tree_sorting_directories_first() {
        let dir = std::env::temp_dir().join(format!(
            "vscodium_tree_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::create_dir_all(dir.join("src"));
        let _ = std::fs::create_dir_all(dir.join("docs"));
        let _ = std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"test\"");
        let _ = std::fs::write(dir.join("README.md"), "# Test");

        let mut nodes = Vec::new();
        FileNode::populate_tree(&dir, &mut nodes, 2);

        assert_eq!(nodes.len(), 4);
        // Directories first, alphabetically sorted: docs, src
        assert!(nodes[0].is_dir);
        assert_eq!(nodes[0].name, "docs");
        assert!(nodes[1].is_dir);
        assert_eq!(nodes[1].name, "src");
        // Then files, alphabetically sorted: Cargo.toml, README.md
        assert!(!nodes[2].is_dir);
        assert_eq!(nodes[2].name, "Cargo.toml");
        assert!(!nodes[3].is_dir);
        assert_eq!(nodes[3].name, "README.md");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_populate_tree_filters_ignored_dirs() {
        let dir = std::env::temp_dir().join(format!(
            "vscodium_ignore_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::create_dir_all(dir.join(".git"));
        let _ = std::fs::create_dir_all(dir.join("target"));
        let _ = std::fs::create_dir_all(dir.join("node_modules"));
        let _ = std::fs::create_dir_all(dir.join("valid_folder"));

        let mut nodes = Vec::new();
        FileNode::populate_tree(&dir, &mut nodes, 2);

        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].name, "valid_folder");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_toggle_in_nodes_expand_and_collapse() {
        let mut nodes = vec![FileNode {
            name: "test_dir".to_string(),
            path: "/fake/test_dir".to_string(),
            is_dir: true,
            is_expanded: false,
            children: Vec::new(),
        }];

        // Toggle expand
        let toggled = FileNode::toggle_in_nodes(&mut nodes, "/fake/test_dir");
        assert!(toggled);
        assert!(nodes[0].is_expanded);

        // Toggle collapse
        let toggled_again = FileNode::toggle_in_nodes(&mut nodes, "/fake/test_dir");
        assert!(toggled_again);
        assert!(!nodes[0].is_expanded);

        // Non-existent path returns false
        assert!(!FileNode::toggle_in_nodes(&mut nodes, "/nonexistent"));
    }

    #[test]
    fn test_expand_path_nested_and_ancestors() {
        let dir = std::env::temp_dir().join(format!(
            "vscodium_expand_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let nested = dir.join("parent").join("child");
        let _ = std::fs::create_dir_all(&nested);
        let _ = std::fs::write(nested.join("file.txt"), "hello");

        let mut nodes = Vec::new();
        FileNode::populate_tree(&dir, &mut nodes, 1);

        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].name, "parent");
        assert!(!nodes[0].is_expanded);

        // Expand nested child
        let expanded = FileNode::expand_path(&mut nodes, &nested);
        assert!(expanded);
        assert!(nodes[0].is_expanded);
        assert_eq!(nodes[0].children.len(), 1);
        assert_eq!(nodes[0].children[0].name, "child");
        assert!(nodes[0].children[0].is_expanded);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_paths_match() {
        let p1 = Path::new("src/main.rs");
        let p2 = Path::new("src/main.rs");
        assert!(paths_match(p1, p2));

        let p3 = Path::new("src/other.rs");
        assert!(!paths_match(p1, p3));
    }
}

