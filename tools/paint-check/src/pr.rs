use crate::names::is_test_fn;
use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::process::Command;
use syn::visit::{self, Visit};
use syn::{Attribute, ImplItemFn, ItemFn, TraitItemFn, parse_file};

const MAX_ADDED_LINES: usize = 300;

pub struct Finding {
    pub message: String,
    pub label: &'static str,
}

pub struct PrReport {
    pub failed: Vec<Finding>,
    pub labeled: Vec<Finding>,
}

struct Git<'a> {
    repo: &'a Path,
    base: String,
}

impl Git<'_> {
    fn run(&self, args: &[&str]) -> io::Result<String> {
        let output = Command::new("git")
            .current_dir(self.repo)
            .args(args)
            .output()?;

        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            let error = String::from_utf8_lossy(&output.stderr);
            Err(io::Error::other(format!("git {args:?} に失敗: {error}")))
        }
    }

    fn show(&self, rev: &str, path: &str) -> String {
        self.run(&["show", &format!("{rev}:{path}")])
            .unwrap_or_default()
    }

    fn files(&self, rev: &str) -> io::Result<Vec<String>> {
        let listed = self.run(&["ls-tree", "-r", "--name-only", rev])?;

        Ok(listed.lines().map(str::to_string).collect())
    }

    fn changed(&self) -> io::Result<Vec<String>> {
        let range = format!("{}...HEAD", self.base);
        let listed = self.run(&["diff", "--name-only", "--no-renames", &range])?;

        Ok(listed.lines().map(str::to_string).collect())
    }
}

#[derive(Default)]
struct TestCounter {
    count: usize,
}

impl TestCounter {
    fn add(&mut self, attrs: &[Attribute]) {
        if is_test_fn(attrs) {
            self.count += 1;
        }
    }
}

impl<'ast> Visit<'ast> for TestCounter {
    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.add(&node.attrs);
        visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.add(&node.attrs);
        visit::visit_impl_item_fn(self, node);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        self.add(&node.attrs);
        visit::visit_trait_item_fn(self, node);
    }
}

/// # Errors
/// git を動かせなかったとき（base が無い、git が無いなど）に返す。
pub fn check_pr(repo: &Path, base: &str, labels: &[String]) -> io::Result<PrReport> {
    let probe = Git {
        repo,
        base: base.to_string(),
    };
    let merge_base = probe.run(&["merge-base", base, "HEAD"])?;
    let git = Git {
        repo,
        base: merge_base.trim().to_string(),
    };
    let changed = git.changed()?;
    let mut findings = Vec::new();

    findings.extend(config_finding(&git, &changed));
    findings.extend(size_finding(&git)?);
    findings.extend(test_count_finding(&git)?);
    findings.extend(dependency_finding(&git, &changed)?);

    let (labeled, failed) = findings
        .into_iter()
        .partition(|finding| labels.iter().any(|label| label == finding.label));

    Ok(PrReport { failed, labeled })
}

fn config_finding(git: &Git, changed: &[String]) -> Option<Finding> {
    let mut hits: Vec<String> = changed
        .iter()
        .filter(|path| is_config_path(path))
        .cloned()
        .collect();

    if changed.iter().any(|path| path == "Cargo.toml")
        && lints_lines(&git.show(&git.base, "Cargo.toml"))
            != lints_lines(&git.show("HEAD", "Cargo.toml"))
    {
        hits.push("Cargo.toml の [workspace.lints]".to_string());
    }
    if changed.iter().any(|path| path == "acceptance.json")
        && criteria_lines(&git.show(&git.base, "acceptance.json"))
            != criteria_lines(&git.show("HEAD", "acceptance.json"))
    {
        hits.push("acceptance.json（passes 以外）".to_string());
    }

    (!hits.is_empty()).then(|| Finding {
        message: format!("検査の設定を触っています: {}", hits.join("、")),
        label: "allow-config",
    })
}

fn size_finding(git: &Git) -> io::Result<Option<Finding>> {
    let range = format!("{}...HEAD", git.base);
    let diff = git.run(&["diff", "-U0", "--no-color", "--no-renames", &range])?;
    let added = count_added(&diff);

    Ok((added > MAX_ADDED_LINES).then(|| Finding {
        message: format!(
            "PR が大きすぎます: コメント・空行・テスト・docs などを除いて追加 {added} 行（上限 {MAX_ADDED_LINES} 行）"
        ),
        label: "allow-large-pr",
    }))
}

fn test_count_finding(git: &Git) -> io::Result<Option<Finding>> {
    let before = count_tests(git, &git.base)?;
    let after = count_tests(git, "HEAD")?;

    Ok((after < before).then(|| Finding {
        message: format!("テストの数が減っています: {before} 件 → {after} 件"),
        label: "allow-test-decrease",
    }))
}

fn dependency_finding(git: &Git, changed: &[String]) -> io::Result<Option<Finding>> {
    if !changed.iter().any(|path| is_cargo_toml(path)) {
        return Ok(None);
    }
    let before = dependency_names(git, &git.base)?;
    let after = dependency_names(git, "HEAD")?;
    let added: Vec<&String> = after.difference(&before).collect();

    Ok((!added.is_empty()).then(|| Finding {
        message: format!(
            "新しい依存を足しています: {}",
            added
                .iter()
                .map(|name| name.as_str())
                .collect::<Vec<_>>()
                .join("、")
        ),
        label: "allow-new-dependency",
    }))
}

fn is_config_path(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);

    matches!(
        name,
        "clippy.toml"
            | ".clippy.toml"
            | "rustfmt.toml"
            | ".rustfmt.toml"
            | "rust-toolchain.toml"
            | "rust-toolchain"
            | "check.sh"
            | "deny.toml"
    ) || path.starts_with(".github/")
        || path.starts_with("tests/golden/")
        || path.contains("/tests/golden/")
}

fn is_cargo_toml(path: &str) -> bool {
    path.rsplit('/').next() == Some("Cargo.toml")
}

fn lints_lines(text: &str) -> Vec<String> {
    let mut in_lints = false;
    let mut lines = Vec::new();

    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_lints = line.starts_with("[workspace.lints");
        }
        if in_lints && !line.is_empty() && !line.starts_with('#') {
            lines.push(line.to_string());
        }
    }

    lines
}

fn criteria_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| {
            line.replace("\"passes\": true", "\"passes\": X")
                .replace("\"passes\": false", "\"passes\": X")
                .trim_end()
                .to_string()
        })
        .collect()
}

fn count_added(diff: &str) -> usize {
    let mut path = "";
    let mut added = 0;

    for line in diff.lines() {
        if let Some(name) = line.strip_prefix("+++ b/") {
            path = name;
        } else if let Some(text) = line.strip_prefix('+')
            && !line.starts_with("+++")
            && is_counted(path, text)
        {
            added += 1;
        }
    }

    added
}

fn is_counted(path: &str, text: &str) -> bool {
    let trimmed = text.trim();
    let comment = if path.ends_with(".rs") { "//" } else { "#" };
    let skipped_path = path.starts_with("tests/")
        || path.contains("/tests/")
        || path.starts_with("docs/")
        || path.ends_with("Cargo.lock")
        || path.ends_with(".md")
        || path.ends_with(".json");

    !skipped_path && !trimmed.is_empty() && !trimmed.starts_with(comment)
}

fn count_tests(git: &Git, rev: &str) -> io::Result<usize> {
    let mut counter = TestCounter::default();

    for path in git.files(rev)? {
        let in_scope = path.starts_with("crates/") || path.starts_with("tools/paint-check/");
        if in_scope
            && path.ends_with(".rs")
            && let Ok(syntax) = parse_file(&git.show(rev, &path))
        {
            counter.visit_file(&syntax);
        }
    }

    Ok(counter.count)
}

fn dependency_names(git: &Git, rev: &str) -> io::Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();

    for path in git.files(rev)? {
        if is_cargo_toml(&path) {
            names.extend(names_in(&git.show(rev, &path)));
        }
    }

    Ok(names)
}

fn names_in(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_deps = false;

    for line in text.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            let header = header.trim_end_matches(']');
            in_deps = header.ends_with("dependencies");
            if let Some((_, name)) = header.split_once("dependencies.") {
                names.push(name.trim_matches('"').to_string());
            }
        } else if in_deps && !line.is_empty() && !line.starts_with('#') {
            let name = line.split(['=', '.', ' ']).next().unwrap_or_default();
            if name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                names.push(name.to_string());
            }
        }
    }

    names
}
