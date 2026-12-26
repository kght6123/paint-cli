use crate::names::is_test_fn;
// BTreeSet は、重複しない値を、並べ替えて持つ集まり。2つの集まりの差（difference）を取れる。
use std::collections::BTreeSet;
use std::io;
use std::path::Path;
// Command は、外のプログラム（ここでは git）を動かす。paint-check は検査ツールなので、git を呼んでよい（domain ではない）。
use std::process::Command;
use syn::visit::Visit;
use syn::{Attribute, parse_file};
use toml::{Table, Value};

// 検査の設定ファイルの名前（空白で区切る）。どの場所にあっても、この名前なら設定として数える。
const CONFIG_FILES: &str = "clippy.toml .clippy.toml rustfmt.toml .rustfmt.toml rust-toolchain.toml rust-toolchain check.sh deny.toml";
// PR の追加行の上限。ハーネス設計の「PR 300行」。
const GUARDED_TABLES: [&str; 4] = ["lints", "patch", "replace", "profile"];
const DEPENDENCY_TABLES: [&str; 5] = [
    "dependencies",
    "dev-dependencies",
    "build-dependencies",
    "dev_dependencies",
    "build_dependencies",
];
const MAX_ADDED_LINES: usize = 300;

// 見つけたもの1件。message は説明、label は通すために人が付けるラベル名。'static は、プログラムの最後まで生きる文字（直接書いた文字）。
pub struct Finding {
    pub message: String,
    pub label: &'static str,
}

// 結果。failed はラベルが無くて赤になるもの、labeled はラベルがあって通したもの。
pub struct PrReport {
    pub failed: Vec<Finding>,
    pub labeled: Vec<Finding>,
}

// git を呼ぶための入れ物。repo は git を動かす場所、base は比べる元（merge-base の commit）。'a は、repo を借りている間の名前（ライフタイム）。
struct Git<'a> {
    repo: &'a Path,
    base: String,
}

// <'_> は、ライフタイムを書かずに省く書き方。
impl Git<'_> {
    // git に引数を渡して動かし、標準出力の文字を返す。失敗（終了コードが 0 でない）なら、git のエラー文を持つ Err。
    // output() は、終わるまで待って、出力をまとめて返す。from_utf8_lossy は、文字として読めない部分があっても止まらず読む。
    fn run(&self, args: &[&str]) -> io::Result<String> {
        let output = Command::new("git")
            .current_dir(self.repo)
            // -c は、この1回だけ git の設定を変える。core.quotepath=false は、日本語などのファイル名を \343\203... のような記号に直さず、そのまま出す設定（引用符で包まれると、パスの先頭や末尾の判定が合わなくなる）。
            .args(["-c", "core.quotepath=false"])
            .args(args)
            .output()?;

        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            let error = String::from_utf8_lossy(&output.stderr);
            Err(io::Error::other(format!("git {args:?} に失敗: {error}")))
        }
    }

    // ある commit の、あるファイルの中身。その commit にファイルが無ければ（新しいファイルなど）空の文字。
    fn show(&self, rev: &str, path: &str) -> io::Result<String> {
        if self
            .run(&["ls-tree", "--name-only", rev, "--", path])?
            .is_empty()
        {
            return Ok(String::new());
        }

        self.run(&["show", &format!("{rev}:{path}")])
    }

    // ある commit にあるファイルの一覧（ls-tree）。
    fn files(&self, rev: &str) -> io::Result<Vec<String>> {
        let listed = self.run(&["ls-tree", "-r", "--name-only", "-z", rev])?;

        Ok(split_nul(&listed))
    }

    // base...HEAD の差分。option は --name-only（ファイル名だけ）か -U0（前後の行なしの差分）。base...HEAD は、2つの共通の祖先から HEAD までの変更だけを見る。
    fn diff(&self, options: &[&str]) -> io::Result<String> {
        let range = format!("{}...HEAD", self.base);
        let mut args = vec!["diff"];

        args.extend(options);
        args.extend([
            "--text",
            "--no-ext-diff",
            "--no-color",
            "--no-renames",
            &range,
        ]);

        self.run(&args)
    }
}

#[derive(Default)]
// #[test] の数を数える。derive(Default) で、count は 0 から始まる。
struct TestCounter {
    count: usize,
}

// Visit と 'ast の説明は check.rs。属性を1つずつ見て、#[test] の仲間（names.rs の is_test_fn と同じ判定）を数える。
impl<'ast> Visit<'ast> for TestCounter {
    fn visit_attribute(&mut self, node: &'ast Attribute) {
        if is_test_fn(std::slice::from_ref(node)) {
            self.count += 1;
        }
    }
}

// PR の差分を検査する。base は比べる元の ref（ブランチ名など）、labels は人が付けたラベル。
// 4つの検査を順に流し、ラベルがあるものは labeled、無いものは failed に分ける。
/// # Errors
/// git を動かせなかったとき（base が無い、git が無いなど）に返す。
pub fn check_pr(repo: &Path, base: &str, labels: &[String]) -> io::Result<PrReport> {
    // merge-base は、base と HEAD の共通の祖先。ここから HEAD までが、このPRの変更。
    // Git { ... }.run(...) は、値を作ってすぐメソッドを呼ぶ書き方。
    // - で始まる base は、git がオプションと取り違える（--independent などで差分が空になり、全部通ってしまう）ので断る。
    // InvalidInput は「渡された値が正しくない」という io エラーの種類。
    if base.starts_with('-') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "base が - で始まっています",
        ));
    }
    let merge_base = Git {
        repo,
        base: String::new(),
    }
    // --end-of-options は、これより後ろを全部 ref として読ませる git の印（守りの二重化）。
    .run(&["merge-base", "--end-of-options", base, "HEAD"])?;
    let git = Git {
        repo,
        base: merge_base.trim().to_string(),
    };
    let changed = split_nul(&git.diff(&["--name-only", "-z"])?);
    let mut findings = Vec::new();

    findings.extend(config_finding(&git, &changed)?);
    findings.extend(size_finding(&git)?);
    findings.extend(test_count_finding(&git)?);
    findings.extend(dependency_finding(&git, &changed)?);

    // partition は、条件に合うものと合わないものの2つの Vec に分ける。条件は「その検査のラベルを人が付けているか」。
    let (labeled, failed) = findings
        .into_iter()
        .partition(|finding| labels.iter().any(|label| label == finding.label));

    Ok(PrReport { failed, labeled })
}

// 検査の設定を触っていないか。設定ファイルの名前、.cargo/config、すべての Cargo.toml の [lints] など、acceptance.json の passes 以外。
// then(|| ...) は、条件が true のときだけ Some(値) にする。|| は引数なしのクロージャ。
fn config_finding(git: &Git, changed: &[String]) -> io::Result<Option<Finding>> {
    let mut hits: Vec<String> = changed
        .iter()
        .filter(|path| is_config_path(path))
        .cloned()
        .collect();

    // Cargo.toml はすべて、acceptance.json は passes 以外を、base と HEAD で比べる。
    for path in changed {
        let (touched, note) = if is_cargo_toml(path) {
            (
                guarded_part(&manifest(git, &git.base, path)?)
                    != guarded_part(&manifest(git, "HEAD", path)?),
                "[lints]・[patch]・[replace]・[profile]",
            )
        } else if path == "acceptance.json" {
            (
                criteria_lines(&git.show(&git.base, path)?)
                    != criteria_lines(&git.show("HEAD", path)?),
                "passes 以外",
            )
        } else {
            continue;
        };
        if touched {
            hits.push(format!("{path}（{note}）"));
        }
    }

    Ok((!hits.is_empty()).then(|| Finding {
        message: format!("検査の設定を触っています: {}", hits.join("、")),
        label: "allow-config",
    }))
}

// PR が大きすぎないか。
fn size_finding(git: &Git) -> io::Result<Option<Finding>> {
    let added = count_added(&git.diff(&["-U0"])?);

    Ok((added > MAX_ADDED_LINES).then(|| Finding {
        message: format!(
            "PR が大きすぎます: コメント・空行・テスト・docs などを除いて追加 {added} 行（上限 {MAX_ADDED_LINES} 行）"
        ),
        label: "allow-large-pr",
    }))
}

// テストの数が減っていないか。
fn test_count_finding(git: &Git) -> io::Result<Option<Finding>> {
    let before = count_tests(git, &git.base)?;
    let after = count_tests(git, "HEAD")?;

    Ok((after < before).then(|| Finding {
        message: format!("テストの数が減っています: {before} 件 → {after} 件"),
        label: "allow-test-decrease",
    }))
}

// 新しい依存を足していないか。Cargo.toml が変わっていなければ、調べずに None。
// difference は、after にあって before に無い名前。
fn dependency_finding(git: &Git, changed: &[String]) -> io::Result<Option<Finding>> {
    if !changed.iter().any(|path| is_cargo_toml(path)) {
        return Ok(None);
    }
    let before = dependency_names(git, &git.base)?;
    let after = dependency_names(git, "HEAD")?;
    let added: Vec<&str> = after.difference(&before).map(String::as_str).collect();

    Ok((!added.is_empty()).then(|| Finding {
        message: format!("新しい依存を足しています: {}", added.join("、")),
        label: "allow-new-dependency",
    }))
}

fn split_nul(text: &str) -> Vec<String> {
    text.split('\0')
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect()
}

// このパスが、検査の設定ファイルか。rsplit('/').next() は、最後の / の後ろ（ファイル名）。
fn is_config_path(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);

    CONFIG_FILES.split(' ').any(|file| file == name)
        || path.starts_with(".github/")
        || path.starts_with("tests/golden/")
        || path.contains("/tests/golden/")
        // 自作の検査のテスト（tools/paint-check/tests/）も設定として扱う。テストを消す・弱めると、検査が緩むため。
        || path.starts_with("tools/paint-check/tests/")
        || path.ends_with(".cargo/config.toml")
        || path.ends_with(".cargo/config")
}

// ファイル名が Cargo.toml か。
fn is_cargo_toml(path: &str) -> bool {
    path.rsplit('/').next() == Some("Cargo.toml")
}

fn manifest(git: &Git, rev: &str, path: &str) -> io::Result<Table> {
    let text = git.show(rev, path)?;

    text.parse::<Table>().map_err(|error| {
        io::Error::other(format!("{rev} の {path} を TOML として読めません: {error}"))
    })
}

fn guarded_part(manifest: &Table) -> Table {
    let mut part = Table::new();

    for name in GUARDED_TABLES {
        if let Some(value) = manifest.get(name) {
            part.insert(name.to_string(), value.clone());
        }
    }
    if let Some(lints) = manifest
        .get("workspace")
        .and_then(Value::as_table)
        .and_then(|workspace| workspace.get("lints"))
    {
        part.insert("workspace.lints".to_string(), lints.clone());
    }

    part
}

// acceptance.json の行。"passes": true/false を同じ印に置き換えるので、passes だけの変更では base と HEAD が同じになる。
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

// -U0 の差分から、数える対象の追加行を数える。+++ b/パス の行でファイル名を覚え、+ で始まる行を数える。
fn count_added(diff: &str) -> usize {
    let mut path = "";
    let mut added = 0;

    for line in diff.lines() {
        if let Some(name) = line.strip_prefix("+++ b/") {
            path = name;
        } else if line.starts_with("+++ \"") {
            path = "";
        } else if let Some(text) = line.strip_prefix('+')
            && !line.starts_with("+++")
            && is_counted(path, text)
        {
            added += 1;
        }
    }

    added
}

// 数える行か。tests/ と docs/・Cargo.lock・.md・.json のファイルは数えない。空行と、コメントだけの行（.rs は //、ほかは #）も数えない。
// #[cfg(test)] や #[test] の中の行は、見分けにくいので数えている。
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

// ある commit の #[test] の数。crates/ と tools/paint-check/ の .rs を、syn で木にして数える（文字列の中の #[test] は数えない）。
// 読めないファイルは数えない。
fn count_tests(git: &Git, rev: &str) -> io::Result<usize> {
    let mut counter = TestCounter::default();

    for path in git.files(rev)? {
        let in_scope = path.starts_with("crates/") || path.starts_with("tools/paint-check/");
        if in_scope
            && path.ends_with(".rs")
            // tests/data は、検査自身の見本（わざと違反したコードや #[test] を含む）なので、テストの数には入れない。
            && !path.starts_with("tools/paint-check/tests/data/")
            && let Ok(syntax) = parse_file(&git.show(rev, &path)?)
        {
            counter.visit_file(&syntax);
        }
    }

    Ok(counter.count)
}

// ある commit の、すべての Cargo.toml に出てくる依存の名前。
fn dependency_names(git: &Git, rev: &str) -> io::Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();

    for path in git.files(rev)? {
        if is_cargo_toml(&path) {
            names.extend(names_in(&manifest(git, rev, &path)?));
        }
    }

    Ok(names)
}

fn names_in(manifest: &Table) -> Vec<String> {
    let mut scopes = vec![manifest];
    scopes.extend(manifest.get("workspace").and_then(Value::as_table));
    scopes.extend(
        manifest
            .get("target")
            .and_then(Value::as_table)
            .into_iter()
            .flat_map(|targets| targets.values().filter_map(Value::as_table)),
    );

    let mut names = Vec::new();
    for scope in scopes {
        for table in DEPENDENCY_TABLES {
            let deps = scope.get(table).and_then(Value::as_table);
            for (key, value) in deps.into_iter().flatten() {
                names.push(key.clone());
                names.extend(
                    value
                        .get("package")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                );
            }
        }
    }

    names
}
