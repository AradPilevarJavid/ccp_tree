use crate::file::{
    ContentOptions, FileInspectionCache, FileMetadata, InspectedFile, MimeDetection,
};
use crate::git::{detect_git_metadata, GitMetadata};
use crate::stats::{compute_stats_with_cache, estimate_tokens, ProjectStats};
use crate::tree::{collect_files, root_display_name, Entry, Snapshot};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
struct JsonDocument {
    project: String,
    statistics: JsonStatistics,
    #[serde(skip_serializing_if = "Option::is_none")]
    git: Option<JsonGit>,
    tree: Vec<JsonEntry>,
    files: Vec<JsonFile>,
}

#[derive(Serialize)]
struct JsonStatistics {
    files: usize,
    directories: usize,
    lines: usize,
    size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    tokens: Option<usize>,
}

#[derive(Serialize)]
struct JsonGit {
    #[serde(skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote: Option<String>,
}

#[derive(Serialize)]
struct JsonEntry {
    name: String,
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    children: Vec<JsonEntry>,
}

#[derive(Serialize)]
struct JsonFile {
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    binary: bool,
    #[serde(rename = "too-large", skip_serializing_if = "is_false")]
    too_large: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    mime: Option<String>,
    #[serde(rename = "detected-by", skip_serializing_if = "Option::is_none")]
    detected_by: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    extension: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u64>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}

fn entries_to_json(entries: &BTreeMap<String, Entry>) -> Vec<JsonEntry> {
    entries
        .values()
        .map(|entry| JsonEntry {
            name: entry.name.clone(),
            kind: if entry.is_dir { "directory" } else { "file" },
            children: entries_to_json(&entry.children),
        })
        .collect()
}

fn mime_detection_label(detection: MimeDetection) -> &'static str {
    match detection {
        MimeDetection::Content => "content signature",
        MimeDetection::Extension => "file extension",
        MimeDetection::Fallback => "fallback",
    }
}

fn metadata_fields(metadata: &FileMetadata) -> (String, &'static str, u64, Option<String>) {
    (
        metadata.mime_type.clone(),
        mime_detection_label(metadata.mime_detection),
        metadata.size,
        metadata.extension.clone(),
    )
}

fn statistics_to_json(stats: &ProjectStats, include_tokens: bool) -> JsonStatistics {
    JsonStatistics {
        files: stats.files,
        directories: stats.dirs,
        lines: stats.lines,
        size: stats.size,
        tokens: include_tokens.then_some(stats.estimated_tokens),
    }
}

fn git_to_json(metadata: Option<&GitMetadata>) -> Option<JsonGit> {
    metadata.map(|metadata| JsonGit {
        branch: metadata.branch.clone(),
        commit: metadata.commit_hash.clone(),
        remote: metadata.remote_url.clone(),
    })
}

fn render_document(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    stats: &ProjectStats,
    include_tokens: bool,
    cache: &mut FileInspectionCache,
    git_metadata: Option<&GitMetadata>,
) -> String {
    let mut files = Vec::new();

    for path in collect_files(&snapshot.tree, &snapshot.root) {
        let relative = path.strip_prefix(&snapshot.root).unwrap_or(&path);
        let relative = relative.display().to_string().replace('\\', "/");
        files.push(match cache.inspect(&path, max_size, options) {
            Ok(InspectedFile::Text(content)) => JsonFile {
                path: relative,
                content: Some(content.clone()),
                error: None,
                binary: false,
                too_large: false,
                mime: None,
                detected_by: None,
                size: None,
                extension: None,
                limit: None,
            },
            Ok(InspectedFile::Binary(metadata)) => {
                let (mime, detected_by, size, extension) = metadata_fields(metadata);
                JsonFile {
                    path: relative,
                    content: None,
                    error: None,
                    binary: true,
                    too_large: false,
                    mime: Some(mime),
                    detected_by: Some(detected_by),
                    size: Some(size),
                    extension,
                    limit: None,
                }
            }
            Ok(InspectedFile::TooLarge { metadata, limit }) => {
                let (mime, detected_by, size, extension) = metadata_fields(metadata);
                JsonFile {
                    path: relative,
                    content: None,
                    error: None,
                    binary: false,
                    too_large: true,
                    mime: Some(mime),
                    detected_by: Some(detected_by),
                    size: Some(size),
                    extension,
                    limit: Some(*limit),
                }
            }
            Err(error) => JsonFile {
                path: relative,
                content: None,
                error: Some(error.to_string()),
                binary: false,
                too_large: false,
                mime: None,
                detected_by: None,
                size: None,
                extension: None,
                limit: None,
            },
        });
    }

    let document = JsonDocument {
        project: root_display_name(&snapshot.root),
        statistics: statistics_to_json(stats, include_tokens),
        git: git_to_json(git_metadata),
        tree: entries_to_json(&snapshot.tree),
        files,
    };

    let mut document =
        serde_json::to_string_pretty(&document).expect("JSON serialization should succeed");
    document.push('\n');
    document
}

pub fn render_json(snapshot: &Snapshot, max_size: u64, max_chars: Option<u64>) -> String {
    render_json_with_options(
        snapshot,
        max_size,
        &ContentOptions {
            max_chars,
            ..ContentOptions::default()
        },
    )
}

pub fn render_json_with_options(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
) -> String {
    render_json_with_options_and_tokens(snapshot, max_size, options, false)
}

pub fn render_json_with_options_and_tokens(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    include_tokens: bool,
) -> String {
    render_json_with_cache(
        snapshot,
        max_size,
        options,
        include_tokens,
        &mut FileInspectionCache::new(),
    )
}

pub fn render_json_with_cache(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    include_tokens: bool,
    cache: &mut FileInspectionCache,
) -> String {
    let git = detect_git_metadata(&snapshot.root);
    render_json_with_metadata(
        snapshot,
        max_size,
        options,
        include_tokens,
        cache,
        git.as_ref(),
    )
}

pub(crate) fn render_json_with_metadata(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    include_tokens: bool,
    cache: &mut FileInspectionCache,
    git_metadata: Option<&GitMetadata>,
) -> String {
    let mut stats = compute_stats_with_cache(snapshot, max_size, options, cache);
    let mut document = render_document(
        snapshot,
        max_size,
        options,
        &stats,
        include_tokens,
        cache,
        git_metadata,
    );

    if include_tokens {
        for _ in 0..10 {
            let estimated_tokens = estimate_tokens(&document);
            if estimated_tokens == stats.estimated_tokens {
                break;
            }
            stats.estimated_tokens = estimated_tokens;
            document = render_document(
                snapshot,
                max_size,
                options,
                &stats,
                include_tokens,
                cache,
                git_metadata,
            );
        }
    }

    document
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::insert_entry;
    use std::fs;

    fn test_root(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("ccp-json-{name}-{}", std::process::id()))
    }

    #[test]
    fn json_render_includes_tree_statistics_and_contents() {
        let root = test_root("contents");
        let src_dir = root.join("src");
        let readme_path = root.join("README.md");
        let main_path = src_dir.join("main.rs");

        fs::create_dir_all(&src_dir).expect("test src dir should be created");
        fs::write(&readme_path, "# A & B <tag>\n").expect("readme should be written");
        fs::write(&main_path, "fn main() {}\n").expect("main should be written");

        let mut tree = BTreeMap::new();
        insert_entry(
            &mut tree,
            &[String::from("src"), String::from("main.rs")],
            false,
        );
        insert_entry(&mut tree, &[String::from("README.md")], false);
        let snapshot = Snapshot {
            root: root.clone(),
            tree,
        };

        let output = render_json(&snapshot, 10_000, None);
        let document: serde_json::Value =
            serde_json::from_str(&output).expect("output should be valid JSON");

        assert_eq!(
            document["project"],
            root.file_name().unwrap().to_string_lossy().as_ref()
        );
        assert_eq!(document["statistics"]["files"], 2);
        assert_eq!(document["statistics"]["directories"], 1);
        assert_eq!(document["statistics"]["lines"], 2);
        assert_eq!(document["statistics"]["size"], 27);
        assert!(document["statistics"].get("tokens").is_none());

        let tree = document["tree"]
            .as_array()
            .expect("tree should be an array");
        assert_eq!(tree[0]["name"], "README.md");
        assert_eq!(tree[0]["type"], "file");
        assert_eq!(tree[1]["name"], "src");
        assert_eq!(tree[1]["type"], "directory");
        assert_eq!(tree[1]["children"][0]["name"], "main.rs");

        assert_eq!(document["files"][0]["path"], "README.md");
        assert_eq!(document["files"][0]["content"], "# A & B <tag>\n");
        assert_eq!(document["files"][1]["path"], "src/main.rs");
        assert_eq!(document["files"][1]["content"], "fn main() {}\n");

        fs::remove_dir_all(root).expect("test root should be removed");
    }

    #[test]
    fn json_render_includes_git_metadata_when_available() {
        let root = test_root("git");

        fs::create_dir_all(&root).expect("test root should be created");
        fs::write(root.join("README.md"), "# Hi\n").expect("readme should be written");

        let initialize = |args: &[&str]| {
            std::process::Command::new("git")
                .args(args)
                .current_dir(&root)
                .output()
                .expect("git should run");
        };
        initialize(&["init"]);
        initialize(&["config", "user.email", "test@example.com"]);
        initialize(&["config", "user.name", "Test"]);
        initialize(&["add", "."]);
        initialize(&["commit", "-m", "init"]);

        let mut tree = BTreeMap::new();
        insert_entry(&mut tree, &[String::from("README.md")], false);
        let snapshot = Snapshot {
            root: root.clone(),
            tree,
        };

        let output = render_json(&snapshot, 10_000, None);
        let document: serde_json::Value =
            serde_json::from_str(&output).expect("output should be valid JSON");

        assert!(document["git"]["branch"].is_string());
        assert_eq!(
            document["git"]["commit"]
                .as_str()
                .map(str::len)
                .expect("commit should be a string"),
            40
        );

        fs::remove_dir_all(root).expect("test root should be removed");
    }

    #[test]
    fn json_render_marks_binary_and_oversized_files() {
        let root = test_root("binary");
        let image_path = root.join("image.png");
        let png = [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
            b'D', b'R',
        ];

        fs::create_dir_all(&root).expect("test root should be created");
        fs::write(&image_path, png).expect("test image should be written");

        let mut tree = BTreeMap::new();
        insert_entry(&mut tree, &[String::from("image.png")], false);
        let snapshot = Snapshot {
            root: root.clone(),
            tree,
        };

        let output = render_json(&snapshot, 1_000, None);
        let document: serde_json::Value =
            serde_json::from_str(&output).expect("output should be valid JSON");
        let file = &document["files"][0];
        assert_eq!(file["binary"], true);
        assert_eq!(file["mime"], "image/png");
        assert_eq!(file["detected-by"], "content signature");
        assert_eq!(file["size"], 16);
        assert_eq!(file["extension"], "png");
        assert!(file.get("content").is_none());

        let output = render_json(&snapshot, 8, None);
        let document: serde_json::Value =
            serde_json::from_str(&output).expect("output should be valid JSON");
        let file = &document["files"][0];
        assert_eq!(file["too-large"], true);
        assert_eq!(file["limit"], 8);

        fs::remove_dir_all(root).expect("test root should be removed");
    }

    #[test]
    fn json_tokens_field_matches_document_token_count() {
        let root = test_root("tokens");
        let readme_path = root.join("README.md");

        fs::create_dir_all(&root).expect("test root should be created");
        fs::write(&readme_path, "# Hello\n").expect("readme should be written");

        let mut tree = BTreeMap::new();
        insert_entry(&mut tree, &[String::from("README.md")], false);
        let snapshot = Snapshot {
            root: root.clone(),
            tree,
        };

        let output = render_json_with_options_and_tokens(
            &snapshot,
            10_000,
            &ContentOptions::default(),
            true,
        );
        let document: serde_json::Value =
            serde_json::from_str(&output).expect("output should be valid JSON");
        let tokens = document["statistics"]["tokens"]
            .as_u64()
            .expect("tokens should be a number") as usize;

        assert_eq!(tokens, estimate_tokens(&output));

        let without_tokens = render_json(&snapshot, 10_000, None);
        let document: serde_json::Value =
            serde_json::from_str(&without_tokens).expect("output should be valid JSON");
        assert!(document["statistics"].get("tokens").is_none());

        fs::remove_dir_all(root).expect("test root should be removed");
    }
}
