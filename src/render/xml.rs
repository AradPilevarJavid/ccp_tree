use crate::file::{
    ContentOptions, FileInspectionCache, FileMetadata, InspectedFile, MimeDetection,
};
use crate::git::{detect_git_metadata, GitMetadata};
use crate::stats::{compute_stats_with_cache, estimate_tokens, ProjectStats};
use crate::tree::{collect_files, root_display_name, Entry, Snapshot};
use std::collections::BTreeMap;

fn escape(text: &str, attribute: bool) -> String {
    let mut output = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' if attribute => output.push_str("&quot;"),
            '\'' if attribute => output.push_str("&apos;"),
            '\n' | '\r' | '\t' => output.push(character),
            // XML 1.0 cannot represent other control characters, not even as
            // character references, so replace them instead of emitting
            // documents that cannot be parsed.
            character if character.is_control() => output.push('\u{fffd}'),
            character => output.push(character),
        }
    }
    output
}

fn write_tree_entries(output: &mut String, entries: &BTreeMap<String, Entry>, depth: usize) {
    let indent = "  ".repeat(depth);
    for entry in entries.values() {
        let name = escape(&entry.name, true);
        if entry.is_dir {
            if entry.children.is_empty() {
                output.push_str(&format!("{indent}<directory name=\"{name}\"/>\n"));
            } else {
                output.push_str(&format!("{indent}<directory name=\"{name}\">\n"));
                write_tree_entries(output, &entry.children, depth + 1);
                output.push_str(&format!("{indent}</directory>\n"));
            }
        } else {
            output.push_str(&format!("{indent}<file name=\"{name}\"/>\n"));
        }
    }
}

fn mime_detection_label(detection: MimeDetection) -> &'static str {
    match detection {
        MimeDetection::Content => "content signature",
        MimeDetection::Extension => "file extension",
        MimeDetection::Fallback => "fallback",
    }
}

fn metadata_attributes(metadata: &FileMetadata) -> String {
    let mut attributes = format!(
        " mime=\"{}\" detected-by=\"{}\" size=\"{}\"",
        escape(&metadata.mime_type, true),
        mime_detection_label(metadata.mime_detection),
        metadata.size
    );
    if let Some(extension) = &metadata.extension {
        attributes.push_str(&format!(" extension=\"{}\"", escape(extension, true)));
    }
    attributes
}

fn render_statistics(
    stats: &ProjectStats,
    git_metadata: Option<&GitMetadata>,
    include_tokens: bool,
) -> String {
    let mut output = format!(
        "  <statistics files=\"{}\" directories=\"{}\" lines=\"{}\" size=\"{}\"",
        stats.files, stats.dirs, stats.lines, stats.size
    );
    if include_tokens {
        output.push_str(&format!(" tokens=\"{}\"", stats.estimated_tokens));
    }
    output.push_str("/>\n");

    if let Some(metadata) = git_metadata {
        output.push_str("  <git");
        if let Some(branch) = &metadata.branch {
            output.push_str(&format!(" branch=\"{}\"", escape(branch, true)));
        }
        if let Some(commit_hash) = &metadata.commit_hash {
            output.push_str(&format!(" commit=\"{}\"", escape(commit_hash, true)));
        }
        if let Some(remote_url) = &metadata.remote_url {
            output.push_str(&format!(" remote=\"{}\"", escape(remote_url, true)));
        }
        output.push_str("/>\n");
    }
    output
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
    let mut output = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    output.push_str(&format!(
        "<project name=\"{}\">\n",
        escape(&root_display_name(&snapshot.root), true)
    ));
    output.push_str(&render_statistics(stats, git_metadata, include_tokens));

    output.push_str("  <tree>\n");
    write_tree_entries(&mut output, &snapshot.tree, 2);
    output.push_str("  </tree>\n");

    output.push_str("  <files>\n");
    for path in collect_files(&snapshot.tree, &snapshot.root) {
        let relative = path.strip_prefix(&snapshot.root).unwrap_or(&path);
        let relative = escape(&relative.display().to_string().replace('\\', "/"), true);
        match cache.inspect(&path, max_size, options) {
            Ok(InspectedFile::Text(content)) => {
                output.push_str(&format!(
                    "    <file path=\"{relative}\"><content>{}</content></file>\n",
                    escape(content, false)
                ));
            }
            Ok(InspectedFile::Binary(metadata)) => {
                output.push_str(&format!(
                    "    <file path=\"{relative}\" binary=\"true\"{}/>\n",
                    metadata_attributes(metadata)
                ));
            }
            Ok(InspectedFile::TooLarge { metadata, limit }) => {
                output.push_str(&format!(
                    "    <file path=\"{relative}\" too-large=\"true\"{} limit=\"{limit}\"/>\n",
                    metadata_attributes(metadata)
                ));
            }
            Err(error) => {
                output.push_str(&format!(
                    "    <file path=\"{relative}\" error=\"{}\"/>\n",
                    escape(&error.to_string(), true)
                ));
            }
        }
    }
    output.push_str("  </files>\n");
    output.push_str("</project>\n");
    output
}

pub fn render_xml(snapshot: &Snapshot, max_size: u64, max_chars: Option<u64>) -> String {
    render_xml_with_options(
        snapshot,
        max_size,
        &ContentOptions {
            max_chars,
            ..ContentOptions::default()
        },
    )
}

pub fn render_xml_with_options(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
) -> String {
    render_xml_with_options_and_tokens(snapshot, max_size, options, false)
}

pub fn render_xml_with_options_and_tokens(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    include_tokens: bool,
) -> String {
    render_xml_with_cache(
        snapshot,
        max_size,
        options,
        include_tokens,
        &mut FileInspectionCache::new(),
    )
}

pub fn render_xml_with_cache(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    include_tokens: bool,
    cache: &mut FileInspectionCache,
) -> String {
    let git = detect_git_metadata(&snapshot.root);
    render_xml_with_metadata(
        snapshot,
        max_size,
        options,
        include_tokens,
        cache,
        git.as_ref(),
    )
}

pub(crate) fn render_xml_with_metadata(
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
        std::env::temp_dir().join(format!("ccp-xml-{name}-{}", std::process::id()))
    }

    #[test]
    fn xml_render_includes_tree_statistics_and_escaped_contents() {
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

        let output = render_xml(&snapshot, 10_000, None);

        assert!(output.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
        assert!(output.contains(&format!(
            "<project name=\"{}\">",
            root.file_name().unwrap().to_string_lossy()
        )));
        assert!(
            output.contains("<statistics files=\"2\" directories=\"1\" lines=\"2\" size=\"27\"/>")
        );
        assert!(output.contains(
            "    <directory name=\"src\">\n      <file name=\"main.rs\"/>\n    </directory>\n"
        ));
        assert!(output.contains("<file name=\"README.md\"/>"));
        assert!(output.contains(
            "<file path=\"README.md\"><content># A &amp; B &lt;tag&gt;\n</content></file>"
        ));
        assert!(
            output.contains("<file path=\"src/main.rs\"><content>fn main() {}\n</content></file>")
        );

        fs::remove_dir_all(root).expect("test root should be removed");
    }

    #[test]
    fn xml_render_marks_binary_and_oversized_files() {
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

        let output = render_xml(&snapshot, 1_000, None);
        assert!(output.contains(
            "<file path=\"image.png\" binary=\"true\" mime=\"image/png\" \
             detected-by=\"content signature\" size=\"16\" extension=\"png\"/>"
        ));

        let output = render_xml(&snapshot, 8, None);
        assert!(output.contains(
            "<file path=\"image.png\" too-large=\"true\" mime=\"image/png\" \
             detected-by=\"content signature\" size=\"16\" extension=\"png\" limit=\"8\"/>"
        ));

        fs::remove_dir_all(root).expect("test root should be removed");
    }

    #[test]
    fn xml_render_replaces_control_characters() {
        let root = test_root("control");
        let file_path = root.join("data.txt");

        fs::create_dir_all(&root).expect("test root should be created");
        fs::write(&file_path, "before\u{1}after").expect("test file should be written");

        let mut tree = BTreeMap::new();
        insert_entry(&mut tree, &[String::from("data.txt")], false);
        let snapshot = Snapshot {
            root: root.clone(),
            tree,
        };

        let output = render_xml(&snapshot, 1_000, None);

        assert!(output.contains("<content>before\u{fffd}after</content>"));
        assert!(!output.contains('\u{1}'));

        fs::remove_dir_all(root).expect("test root should be removed");
    }

    #[test]
    fn xml_tokens_attribute_matches_document_token_count() {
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

        let output =
            render_xml_with_options_and_tokens(&snapshot, 10_000, &ContentOptions::default(), true);
        let tokens = output
            .lines()
            .find_map(|line| line.split_once(" tokens=\""))
            .and_then(|(_, rest)| rest.split('"').next())
            .expect("statistics should contain a token count")
            .parse::<usize>()
            .expect("token count should be a number");

        assert_eq!(tokens, estimate_tokens(&output));
        assert!(!render_xml(&snapshot, 10_000, None).contains(" tokens=\""));

        fs::remove_dir_all(root).expect("test root should be removed");
    }
}
