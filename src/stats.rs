use crate::file::{ContentOptions, FileInspectionCache, InspectedFile};
use crate::tree::{collect_files, count_dirs, Snapshot};
use tiktoken_rs::o200k_base_singleton;

#[derive(Debug, Clone, serde::Serialize)]
pub struct ProjectStats {
    pub files: usize,
    pub dirs: usize,
    pub lines: usize,
    pub size: u64,
    pub estimated_tokens: usize,
}

pub fn compute_stats(snapshot: &Snapshot, max_size: u64, max_chars: Option<u64>) -> ProjectStats {
    compute_stats_with_options(
        snapshot,
        max_size,
        &ContentOptions {
            max_chars,
            ..ContentOptions::default()
        },
    )
}

pub fn compute_stats_with_options(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
) -> ProjectStats {
    compute_stats_with_cache(snapshot, max_size, options, &mut FileInspectionCache::new())
}

pub fn compute_stats_with_cache(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    cache: &mut FileInspectionCache,
) -> ProjectStats {
    let file_paths = collect_files(&snapshot.tree, &snapshot.root);
    let mut lines = 0;
    let mut size = 0;

    for path in &file_paths {
        if let Ok((inspection, file_size)) = cache.inspect_with_size(path, max_size, options) {
            size += file_size;
            if let InspectedFile::Text(text) = inspection {
                lines += text.lines().count();
            }
        }
    }

    ProjectStats {
        files: file_paths.len(),
        dirs: count_dirs(&snapshot.tree),
        lines,
        size,
        estimated_tokens: 0,
    }
}

pub fn estimate_tokens(text: &str) -> usize {
    o200k_base_singleton().count_ordinary(text)
}

pub(crate) fn format_count<T: std::fmt::Display>(value: T) -> String {
    let digits = value.to_string();
    let mut formatted = String::new();
    for (index, character) in digits.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            formatted.push(',');
        }
        formatted.push(character);
    }
    formatted.chars().rev().collect()
}

pub(crate) fn format_size(size: u64) -> String {
    if size < 1024 {
        let unit = if size == 1 { "byte" } else { "bytes" };
        return format!("{} {}", format_count(size), unit);
    }

    let units = ["KB", "MB", "GB", "TB"];
    let mut value = size as f64;
    let mut unit = units[0];
    for next_unit in units {
        value /= 1024.0;
        unit = next_unit;
        if value < 1024.0 {
            break;
        }
    }

    format!("{value:.1} {unit} ({} bytes)", format_count(size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{insert_entry, Snapshot};
    use std::collections::BTreeMap;
    use std::fs;

    #[test]
    fn compute_stats_counts_files_directories_text_lines_and_size() {
        let root = std::env::temp_dir().join(format!("ccp-stats-test-{}", std::process::id()));
        let src_dir = root.join("src");
        let readme_path = root.join("README.md");
        let main_path = src_dir.join("main.rs");
        let image_path = root.join("image.bin");

        fs::create_dir_all(&src_dir).expect("test src dir should be created");
        fs::write(&readme_path, "one\ntwo\n").expect("readme should be written");
        fs::write(&main_path, "fn main() {}").expect("main should be written");
        fs::write(&image_path, [0, 159, 146, 150]).expect("binary should be written");

        let mut tree = BTreeMap::new();
        insert_entry(&mut tree, &[String::from("README.md")], false);
        insert_entry(&mut tree, &[String::from("image.bin")], false);
        insert_entry(
            &mut tree,
            &[String::from("src"), String::from("main.rs")],
            false,
        );
        let snapshot = Snapshot { root, tree };

        let stats = compute_stats(&snapshot, 1_000, None);

        assert_eq!(stats.files, 3);
        assert_eq!(stats.dirs, 1);
        assert_eq!(stats.lines, 3);
        assert_eq!(stats.size, 24);
        assert_eq!(stats.estimated_tokens, 0);

        fs::remove_dir_all(&snapshot.root).expect("test root should be removed");
    }

    #[test]
    fn estimate_tokens_uses_o200k_tokenization() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("hello"), 1);
        assert_eq!(estimate_tokens("hello world"), 2);
        assert_eq!(estimate_tokens("fn main() { println!(\"hello\"); }"), 9);
    }

    #[test]
    fn estimate_tokens_handles_unicode_and_special_token_literals() {
        let text = "سلام 👋 <|endoftext|>";

        assert!(estimate_tokens(text) > 0);
        assert_eq!(estimate_tokens(text), estimate_tokens(text));
    }

    #[test]
    fn skills_directories_are_excluded_from_default_snapshot_and_line_total() {
        use crate::tree::{snapshot, WalkOptions};

        let root =
            std::env::temp_dir().join(format!("ccp-skills-stats-test-{}", std::process::id()));
        for (path, content) in [
            ("skills/SKILL.md", "top skill\nsecond line\n"),
            ("tools/skills/SKILL.md", "nested skill\n"),
            ("docs/skills", "same-name file\n"),
            ("my-skills/README.md", "similar-name folder\n"),
            ("main.rs", "fn main() {}\n"),
        ] {
            let path = root.join(path);
            fs::create_dir_all(path.parent().expect("fixture should have a parent"))
                .expect("fixture directory should be created");
            fs::write(path, content).expect("fixture file should be written");
        }

        let options = WalkOptions {
            include_hidden: false,
            no_ignore: false,
            include_useless: false,
            exclude: Vec::new(),
            mktree_ignore: true,
            max_size: 1_000,
            file_type: None,
        };
        let filtered = snapshot(&root, &options).expect("default snapshot should succeed");
        assert!(!filtered.tree.contains_key("skills"));
        assert!(!filtered.tree["tools"].children.contains_key("skills"));
        assert!(filtered.tree["docs"].children.contains_key("skills"));
        assert!(filtered.tree["my-skills"]
            .children
            .contains_key("README.md"));
        let stats = compute_stats(&filtered, 1_000, None);
        assert_eq!((stats.files, stats.lines), (3, 3));

        let all = snapshot(
            &root,
            &WalkOptions {
                include_useless: true,
                no_ignore: true,
                ..options
            },
        )
        .expect("unfiltered snapshot should succeed");
        assert!(all.tree["skills"].children.contains_key("SKILL.md"));
        assert!(all.tree["tools"].children["skills"]
            .children
            .contains_key("SKILL.md"));
        let stats = compute_stats(&all, 1_000, None);
        assert_eq!((stats.files, stats.lines), (5, 6));

        fs::remove_dir_all(root).expect("test root should be removed");
    }

    #[test]
    fn filtered_snapshot_statistics_count_only_matching_files() {
        let root =
            std::env::temp_dir().join(format!("ccp-filtered-stats-test-{}", std::process::id()));
        let source_dir = root.join("src");
        fs::create_dir_all(&source_dir).expect("source directory should be created");
        let rust_file = source_dir.join("main.rs");
        fs::write(&rust_file, "fn main() {}\n").expect("Rust file should be written");
        fs::write(source_dir.join("script.py"), "print('not Rust')\n")
            .expect("Python file should be written");
        fs::write(root.join("README.md"), "not Rust\n").expect("README should be written");

        let snapshot = crate::tree::snapshot(
            &root,
            &crate::tree::WalkOptions {
                include_hidden: false,
                no_ignore: true,
                include_useless: true,
                exclude: Vec::new(),
                mktree_ignore: false,
                max_size: 1_000,
                file_type: Some("rs".to_string()),
            },
        )
        .expect("filtered snapshot should succeed");
        let stats = compute_stats(&snapshot, 1_000, None);

        assert_eq!(stats.files, 1);
        assert_eq!(stats.dirs, 1);
        assert_eq!(stats.lines, 1);
        assert_eq!(
            stats.size,
            fs::metadata(&rust_file)
                .expect("Rust file metadata should exist")
                .len()
        );

        fs::remove_dir_all(root).expect("test root should be removed");
    }
}
