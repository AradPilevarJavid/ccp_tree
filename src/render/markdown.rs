use crate::file::{
    format_bytes, format_metadata, markdown_fence_for, ContentOptions, FileInspectionCache,
    InspectedFile,
};
use crate::git::{detect_git_metadata, GitMetadata};
use crate::render::notebook::render_notebook_file;
use crate::stats::{
    compute_stats_with_cache, estimate_tokens, format_count, format_size, ProjectStats,
};
use crate::tree::{collect_files, fmt_tree_with_root, Snapshot};
use std::borrow::Cow;

fn render_markdown_stats(
    stats: &ProjectStats,
    git_metadata: Option<&GitMetadata>,
    include_tokens: bool,
) -> String {
    let mut output = format!(
        "# Project Statistics\n\
         - Files: {}\n\
         - Directories: {}\n\
         - Total lines: {}\n\
         - Total size: {}\n",
        format_count(stats.files),
        format_count(stats.dirs),
        format_count(stats.lines),
        format_size(stats.size),
    );
    if include_tokens {
        output.push_str(&format!(
            "- Tokens (o200k_base): {}\n",
            format_count(stats.estimated_tokens)
        ));
    }
    if let Some(metadata) = git_metadata {
        if let Some(branch) = &metadata.branch {
            output.push_str(&format!("- Git branch: {branch}\n"));
        }
        if let Some(commit_hash) = &metadata.commit_hash {
            output.push_str(&format!("- Git commit: {commit_hash}\n"));
        }
        if let Some(remote_url) = &metadata.remote_url {
            output.push_str(&format!("- Git remote: {remote_url}\n"));
        }
    }
    output.push('\n');
    output
}

fn prepend_stats<F>(
    mut stats: ProjectStats,
    body: &str,
    include_tokens: bool,
    render_stats: F,
) -> String
where
    F: Fn(&ProjectStats) -> String,
{
    if !include_tokens {
        return format!("{}{body}", render_stats(&stats));
    }

    for _ in 0..10 {
        let summary = render_stats(&stats);
        let output = format!("{summary}{body}");
        let estimated_tokens = estimate_tokens(&output);
        if estimated_tokens == stats.estimated_tokens {
            return output;
        }
        stats.estimated_tokens = estimated_tokens;
    }

    let summary = render_stats(&stats);
    format!("{summary}{body}")
}

pub fn render_markdown(snapshot: &Snapshot, max_size: u64, max_chars: Option<u64>) -> String {
    render_markdown_with_options(
        snapshot,
        max_size,
        &ContentOptions {
            max_chars,
            ..ContentOptions::default()
        },
    )
}

pub fn render_markdown_with_options(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
) -> String {
    render_markdown_with_options_and_tokens(snapshot, max_size, options, false)
}

pub fn render_markdown_with_options_and_tokens(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    include_tokens: bool,
) -> String {
    render_markdown_with_cache(
        snapshot,
        max_size,
        options,
        include_tokens,
        &mut FileInspectionCache::new(),
    )
}

pub fn render_markdown_with_cache(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    include_tokens: bool,
    cache: &mut FileInspectionCache,
) -> String {
    let git = detect_git_metadata(&snapshot.root);
    render_markdown_with_metadata(
        snapshot,
        max_size,
        options,
        include_tokens,
        cache,
        git.as_ref(),
    )
}

pub(crate) fn render_markdown_with_metadata(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    include_tokens: bool,
    cache: &mut FileInspectionCache,
    git_metadata: Option<&GitMetadata>,
) -> String {
    let tree_str = fmt_tree_with_root(&snapshot.root, &snapshot.tree);
    let tree_fence = markdown_fence_for(&tree_str);
    let mut body = format!("# Project Structure\n\n{tree_fence}\n{tree_str}{tree_fence}\n");
    body.push_str("\n# File Contents\n");
    let file_paths = collect_files(&snapshot.tree, &snapshot.root);
    for path in &file_paths {
        let relative = path.strip_prefix(&snapshot.root).unwrap_or(path);
        let is_notebook = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("ipynb"));
        if is_notebook {
            if let Ok(Some(content)) = render_notebook_file(path, max_size, options, cache) {
                body.push_str(&format!("\n## Notebook: {}\n\n", relative.display()));
                body.push_str(&content);
                body.push('\n');
                continue;
            }
        }
        let content = match cache.inspect(path, max_size, options) {
            Ok(InspectedFile::Text(content)) => Cow::Borrowed(content.as_str()),
            Ok(InspectedFile::Binary(metadata)) => Cow::Owned(format!(
                "[Binary file not shown; {}]",
                format_metadata(metadata)
            )),
            Ok(InspectedFile::TooLarge { metadata, limit }) => Cow::Owned(format!(
                "[File too large; {}; limit: {}]",
                format_metadata(metadata),
                format_bytes(*limit)
            )),
            Err(error) => Cow::Owned(format!("[Error reading file: {}]", error)),
        };
        let fence = markdown_fence_for(&content);
        body.push_str(&format!("\n## {}\n\n{fence}\n", relative.display()));
        body.push_str(&content);
        body.push_str(&format!("\n{fence}\n"));
    }

    let stats = compute_stats_with_cache(snapshot, max_size, options, cache);
    prepend_stats(stats, &body, include_tokens, |stats| {
        render_markdown_stats(stats, git_metadata, include_tokens)
    })
}

pub fn render_raw(snapshot: &Snapshot, max_size: u64, max_chars: Option<u64>) -> String {
    render_raw_with_options(
        snapshot,
        max_size,
        &ContentOptions {
            max_chars,
            ..ContentOptions::default()
        },
    )
}

pub fn render_raw_with_options(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
) -> String {
    render_raw_with_cache(snapshot, max_size, options, &mut FileInspectionCache::new())
}

pub fn render_raw_with_cache(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    cache: &mut FileInspectionCache,
) -> String {
    let file_paths = collect_files(&snapshot.tree, &snapshot.root);
    let mut body = String::new();
    for (index, path) in file_paths.iter().enumerate() {
        let relative = path.strip_prefix(&snapshot.root).unwrap_or(path);
        let content = match cache.inspect(path, max_size, options) {
            Ok(InspectedFile::Text(content)) => Cow::Borrowed(content.as_str()),
            Ok(InspectedFile::Binary(metadata)) => Cow::Owned(format!(
                "[Binary file not shown; {}]",
                format_metadata(metadata)
            )),
            Ok(InspectedFile::TooLarge { metadata, limit }) => Cow::Owned(format!(
                "[File too large; {}; limit: {}]",
                format_metadata(metadata),
                format_bytes(*limit)
            )),
            Err(error) => Cow::Owned(format!("[Error reading file: {}]", error)),
        };
        body.push_str(&format!(
            "==== {} ====\n",
            relative.display().to_string().replace('\\', "/")
        ));
        body.push_str(&content);
        if !content.ends_with('\n') {
            body.push('\n');
        }
        if index + 1 < file_paths.len() {
            body.push('\n');
        }
    }

    body
}

pub fn render_structure(snapshot: &Snapshot, max_size: u64, max_chars: Option<u64>) -> String {
    render_structure_with_options(
        snapshot,
        max_size,
        &ContentOptions {
            max_chars,
            ..ContentOptions::default()
        },
    )
}

pub fn render_structure_with_options(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
) -> String {
    render_structure_with_options_and_tokens(snapshot, max_size, options, false)
}

pub fn render_structure_with_cache(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    include_tokens: bool,
    cache: &mut FileInspectionCache,
) -> String {
    let git = detect_git_metadata(&snapshot.root);
    render_structure_with_metadata(
        snapshot,
        max_size,
        options,
        include_tokens,
        cache,
        git.as_ref(),
    )
}

pub(crate) fn render_structure_with_metadata(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    include_tokens: bool,
    cache: &mut FileInspectionCache,
    git_metadata: Option<&GitMetadata>,
) -> String {
    let tree_str = fmt_tree_with_root(&snapshot.root, &snapshot.tree);
    let fence = markdown_fence_for(&tree_str);
    let body = format!("# Project Structure\n\n{fence}\n{tree_str}{fence}\n");
    let stats = compute_stats_with_cache(snapshot, max_size, options, cache);
    prepend_stats(stats, &body, include_tokens, |stats| {
        render_markdown_stats(stats, git_metadata, include_tokens)
    })
}

pub fn render_structure_with_options_and_tokens(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    include_tokens: bool,
) -> String {
    render_structure_with_cache(
        snapshot,
        max_size,
        options,
        include_tokens,
        &mut FileInspectionCache::new(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::GitMetadata;
    use crate::tree::{insert_entry, Snapshot};
    use std::collections::BTreeMap;
    use std::fs;

    #[test]
    fn structure_render_omits_file_contents_section() {
        let mut tree = BTreeMap::new();
        insert_entry(
            &mut tree,
            &[String::from("src"), String::from("main.rs")],
            false,
        );
        let snapshot = Snapshot {
            root: "example-project".into(),
            tree,
        };

        let output = render_structure(&snapshot, 1_000, None);

        assert!(output.starts_with("# Project Statistics"));
        assert!(output.contains("# Project Structure"));
        assert!(output.contains("example-project/\n"));
        assert!(!output.contains("# File Contents"));
    }

    #[test]
    fn markdown_stats_include_available_git_metadata() {
        let stats = ProjectStats {
            files: 1,
            dirs: 0,
            lines: 1,
            size: 4,
            estimated_tokens: 25,
        };
        let metadata = GitMetadata {
            branch: Some("main".to_string()),
            commit_hash: Some("0123456789abcdef".to_string()),
            remote_url: Some("git@example.com:owner/repo.git".to_string()),
        };

        assert_eq!(
            render_markdown_stats(&stats, Some(&metadata), true),
            "# Project Statistics\n\
             - Files: 1\n\
             - Directories: 0\n\
             - Total lines: 1\n\
             - Total size: 4 bytes\n\
             - Tokens (o200k_base): 25\n\
             - Git branch: main\n\
             - Git commit: 0123456789abcdef\n\
             - Git remote: git@example.com:owner/repo.git\n\n"
        );
    }

    #[test]
    fn markdown_stats_without_git_metadata_are_unchanged() {
        let stats = ProjectStats {
            files: 1,
            dirs: 0,
            lines: 1,
            size: 4,
            estimated_tokens: 25,
        };

        assert_eq!(
            render_markdown_stats(&stats, None, true),
            "# Project Statistics\n\
             - Files: 1\n\
             - Directories: 0\n\
             - Total lines: 1\n\
             - Total size: 4 bytes\n\
             - Tokens (o200k_base): 25\n\n"
        );
    }

    #[test]
    fn markdown_render_uses_adaptive_fences_for_file_contents() {
        let root =
            std::env::temp_dir().join(format!("ccp-markdown-fence-test-{}", std::process::id()));
        let readme_path = root.join("README.md");

        fs::create_dir_all(&root).expect("test root should be created");
        fs::write(&readme_path, "before\n```rust\nfn main() {}\n```\nafter")
            .expect("test file should be written");

        let mut tree = BTreeMap::new();
        insert_entry(&mut tree, &[String::from("README.md")], false);
        let snapshot = Snapshot { root, tree };

        let output = render_markdown_with_options_and_tokens(
            &snapshot,
            1_000,
            &ContentOptions::default(),
            true,
        );

        assert!(output.starts_with("# Project Statistics"));
        let token_count = output
            .lines()
            .find_map(|line| line.strip_prefix("- Tokens (o200k_base): "))
            .expect("statistics should contain an o200k token count")
            .replace(',', "")
            .parse::<usize>()
            .expect("token count should be a number");
        assert_eq!(token_count, estimate_tokens(&output));
        assert!(output.contains("## README.md\n\n````\nbefore\n```rust"));
        assert!(output.contains("```\nafter\n````\n"));

        fs::remove_dir_all(&snapshot.root).expect("test root should be removed");
    }

    #[test]
    fn markdown_render_omits_token_count_by_default() {
        let mut tree = BTreeMap::new();
        insert_entry(&mut tree, &[String::from("README.md")], false);
        let snapshot = Snapshot {
            root: "example-project".into(),
            tree,
        };

        let output = render_markdown(&snapshot, 1_000, None);

        assert!(!output.contains("Tokens (o200k_base)"));
    }

    #[test]
    fn raw_render_outputs_only_delimited_file_contents_in_order() {
        let root = std::env::temp_dir().join(format!("ccp-raw-test-{}", std::process::id()));
        let src_dir = root.join("src");
        let readme_path = root.join("README.md");
        let main_path = src_dir.join("main.rs");

        fs::create_dir_all(&src_dir).expect("test src dir should be created");
        fs::write(&readme_path, "readme\n").expect("readme should be written");
        fs::write(&main_path, "fn main() {}").expect("main should be written");

        let mut tree = BTreeMap::new();
        insert_entry(
            &mut tree,
            &[String::from("src"), String::from("main.rs")],
            false,
        );
        insert_entry(&mut tree, &[String::from("README.md")], false);
        let snapshot = Snapshot { root, tree };

        let output = render_raw(&snapshot, 1_000, None);

        assert_eq!(
            output,
            "==== README.md ====\nreadme\n\n==== src/main.rs ====\nfn main() {}\n"
        );
        assert!(!output.contains("Project Statistics"));
        assert!(!output.contains("# Project Structure"));
        assert!(!output.contains("```"));

        fs::remove_dir_all(&snapshot.root).expect("test root should be removed");
    }

    #[test]
    fn markdown_and_raw_render_include_binary_metadata() {
        let root =
            std::env::temp_dir().join(format!("ccp-render-binary-test-{}", std::process::id()));
        let image_path = root.join("image.data");
        let png = [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
            b'D', b'R',
        ];

        fs::create_dir_all(&root).expect("test root should be created");
        fs::write(&image_path, png).expect("test image should be written");

        let mut tree = BTreeMap::new();
        insert_entry(&mut tree, &[String::from("image.data")], false);
        let snapshot = Snapshot { root, tree };

        let marker = "[Binary file not shown; MIME: image/png; detected by: content signature; \
                      size: 16 bytes; detected extension: png]";
        assert!(render_markdown(&snapshot, 1_000, None).contains(marker));
        assert_eq!(
            render_raw(&snapshot, 1_000, None),
            format!("==== image.data ====\n{marker}\n")
        );

        fs::remove_dir_all(&snapshot.root).expect("test root should be removed");
    }

    #[test]
    fn raw_render_includes_metadata_and_limit_for_oversized_files() {
        let root =
            std::env::temp_dir().join(format!("ccp-render-large-test-{}", std::process::id()));
        let image_path = root.join("image.png");
        let png = [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
            b'D', b'R',
        ];

        fs::create_dir_all(&root).expect("test root should be created");
        fs::write(&image_path, png).expect("test image should be written");

        let mut tree = BTreeMap::new();
        insert_entry(&mut tree, &[String::from("image.png")], false);
        let snapshot = Snapshot { root, tree };

        assert_eq!(
            render_raw(&snapshot, 8, None),
            "==== image.png ====\n\
             [File too large; MIME: image/png; detected by: content signature; size: 16 bytes; detected extension: png; limit: 8 bytes]\n"
        );

        fs::remove_dir_all(&snapshot.root).expect("test root should be removed");
    }

    #[test]
    fn markdown_render_formats_notebooks_as_cells() {
        let root =
            std::env::temp_dir().join(format!("ccp-render-notebook-test-{}", std::process::id()));
        let notebook_path = root.join("analysis.ipynb");
        let notebook = r#"{
          "metadata": {"language_info": {"name": "python"}},
          "cells": [{
            "cell_type": "code",
            "source": ["print('Success')"],
            "outputs": [{"output_type": "stream", "name": "stdout", "text": "Success\n"}]
          }]
        }"#;

        fs::create_dir_all(&root).expect("test root should be created");
        fs::write(&notebook_path, notebook).expect("notebook should be written");

        let mut tree = BTreeMap::new();
        insert_entry(&mut tree, &[String::from("analysis.ipynb")], false);
        let snapshot = Snapshot { root, tree };

        let output = render_markdown(&snapshot, 10_000, None);

        assert!(output.contains("## Notebook: analysis.ipynb"));
        assert!(output.contains("### Cell 1 (code)\n\n```python"));
        assert!(output.contains("**Output:**\n\n```\nSuccess\n```"));
        assert!(!output.contains("\"cell_type\""));

        fs::remove_dir_all(&snapshot.root).expect("test root should be removed");
    }

    #[test]
    fn markdown_render_formats_a_notebook_file_root() {
        let root = std::env::temp_dir().join(format!(
            "ccp-render-notebook-file-root-test-{}",
            std::process::id()
        ));
        let notebook_path = root.join("analysis.ipynb");
        let notebook =
            "\u{feff}{\"cells\":[{\"cell_type\":\"markdown\",\"source\":[\"# Analysis\"]}]}";

        fs::create_dir_all(&root).expect("test root should be created");
        fs::write(&notebook_path, notebook).expect("notebook should be written");

        let snapshot = crate::tree::snapshot(
            &notebook_path,
            &crate::tree::WalkOptions {
                include_hidden: false,
                no_ignore: false,
                include_useless: false,
                exclude: Vec::new(),
                mktree_ignore: true,
                max_size: 10_000,
                file_type: None,
            },
        )
        .expect("file root should be accepted");
        let output = render_markdown(&snapshot, 10_000, None);

        assert!(output.contains("- Files: 1"));
        assert!(output.contains("## Notebook: analysis.ipynb"));
        assert!(output.contains("### Cell 1 (markdown)\n\n# Analysis"));

        fs::remove_dir_all(root).expect("test root should be removed");
    }
}
