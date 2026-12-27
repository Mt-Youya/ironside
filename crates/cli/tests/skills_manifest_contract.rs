use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn parse_frontmatter(raw: &str) -> (String, String) {
    let mut lines = raw.lines();
    assert_eq!(
        lines.next(),
        Some("---"),
        "SKILL.md must start with YAML frontmatter `---`"
    );
    let mut fm_lines = Vec::new();
    let mut body_lines = Vec::new();
    let mut in_fm = true;
    for line in lines {
        if in_fm && line == "---" {
            in_fm = false;
            continue;
        }
        if in_fm {
            fm_lines.push(line);
        } else {
            body_lines.push(line);
        }
    }
    assert!(!in_fm, "SKILL.md frontmatter must be terminated with `---`");
    (fm_lines.join("\n"), body_lines.join("\n"))
}

fn extract_yaml_scalar(frontmatter: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}:");
    for line in frontmatter.lines() {
        if let Some(rest) = line.strip_prefix(&prefix) {
            let trimmed = rest.trim();
            let unquoted = trimmed
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| {
                    trimmed
                        .strip_prefix('\'')
                        .and_then(|s| s.strip_suffix('\''))
                })
                .unwrap_or(trimmed);
            return Some(unquoted.to_string());
        }
    }
    None
}

#[test]
fn public_agent_skills_satisfy_agentskills_io_specification() {
    let skills_root = repo_root().join("skills");
    assert!(
        skills_root.is_dir(),
        "expected public skills/ directory at {}",
        skills_root.display()
    );

    // Verify `.agents/skills` and `.claude/skills` point to `../skills` (works across macOS, Linux,
    // and Windows with `core.symlinks=true` or Git text-stub fallback).
    for mount in [".agents/skills", ".claude/skills"] {
        let link_path = repo_root().join(mount);
        if let Ok(target) = fs::read_link(&link_path) {
            assert_eq!(
                target.to_string_lossy().replace('\\', "/"),
                "../skills",
                "{mount} must be a relative symlink to `../skills`"
            );
        } else {
            let stub = fs::read_to_string(&link_path)
                .unwrap_or_else(|e| panic!("{mount} must be a symlink or git stub: {e}"));
            assert_eq!(stub.trim(), "../skills");
        }
    }

    let expected = [
        "ironside",
        "ironside-cli",
        "ironside-hardware",
        "ironside-protocol",
    ];
    for skill_name in expected {
        let dir = skills_root.join(skill_name);
        assert!(dir.is_dir(), "missing skill directory {}", dir.display());
        let skill_md = dir.join("SKILL.md");
        let skill_zh_md = dir.join("SKILL.zh-CN.md");
        assert!(
            skill_zh_md.is_file(),
            "missing Chinese translation {}",
            skill_zh_md.display()
        );
        let raw = fs::read_to_string(&skill_md)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", skill_md.display()));

        let total_lines = raw.lines().count();
        assert!(
            total_lines <= 500,
            "{} exceeds 500-line progressive disclosure budget ({total_lines} lines)",
            skill_md.display()
        );

        let (fm, body) = parse_frontmatter(&raw);

        // name: required, <= 64 chars, [a-z0-9-], no leading/trailing '-', no '--', matches dir name
        let name = extract_yaml_scalar(&fm, "name").expect("missing `name` in frontmatter");
        assert_eq!(name, skill_name, "`name` must match parent directory name");
        assert!(name.len() <= 64);
        assert!(!name.starts_with('-') && !name.ends_with('-') && !name.contains("--"));
        assert!(
            name.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        );

        // description: required, non-empty, <= 1024 chars
        let desc =
            extract_yaml_scalar(&fm, "description").expect("missing `description` in frontmatter");
        assert!(!desc.is_empty() && desc.len() <= 1024);

        // license: Apache-2.0
        let license = extract_yaml_scalar(&fm, "license").expect("missing `license`");
        assert_eq!(license, "Apache-2.0");

        // compatibility: optional, if present <= 500 chars
        if let Some(compat) = extract_yaml_scalar(&fm, "compatibility") {
            assert!(compat.len() <= 500);
        }

        // Verify all relative references/`*.md` links mentioned in body exist
        for token in body.split_whitespace() {
            if let Some(start) = token.find("references/") {
                let candidate: String = token[start..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
                    .collect();
                if candidate.ends_with(".md") {
                    let target = dir.join(&candidate);
                    assert!(
                        target.is_file(),
                        "{} references missing file {}",
                        skill_md.display(),
                        target.display()
                    );
                }
            }
        }
    }
}
