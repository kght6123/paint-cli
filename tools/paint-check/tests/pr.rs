use paint_check::pr::{PrReport, check_pr};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const ROOT_CARGO: &str = "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nserde = \"1\"\n\n[workspace.lints.clippy]\ndbg_macro = \"deny\"\n";
const ACCEPTANCE: &str =
    "{\n  \"criteria\": [\n    {\"id\": \"A1\", \"text\": \"x\", \"passes\": false}\n  ]\n}\n";

struct TempRepo(PathBuf);

impl TempRepo {
    fn new(label: &str, base: &[(&str, &str)], head: &[(&str, &str)]) -> Self {
        let root =
            std::env::temp_dir().join(format!("paint-check-pr-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap_or_else(|error| panic!("作れません: {error}"));
        let repo = Self(root);

        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["config", "user.email", "t@example.com"]);
        repo.git(&["config", "user.name", "t"]);
        repo.git(&["config", "commit.gpgsign", "false"]);
        repo.commit(base, "base");
        repo.git(&["checkout", "-q", "-b", "feature"]);
        repo.commit(head, "head");
        repo
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn git(&self, args: &[&str]) {
        let status = Command::new("git")
            .current_dir(&self.0)
            .args(args)
            .status()
            .unwrap_or_else(|error| panic!("git を動かせません: {error}"));
        assert!(status.success(), "git {args:?} に失敗");
    }

    fn commit(&self, files: &[(&str, &str)], message: &str) {
        for (name, text) in files {
            let path = self.0.join(name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap_or_else(|error| panic!("作れません: {error}"));
            }
            fs::write(&path, text).unwrap_or_else(|error| panic!("書けません: {error}"));
        }
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(repo: &TempRepo, labels: &[&str]) -> PrReport {
    let labels: Vec<String> = labels.iter().map(ToString::to_string).collect();

    check_pr(repo.path(), "main", &labels).unwrap_or_else(|error| panic!("検査できません: {error}"))
}

fn labels_of(report: &PrReport) -> Vec<&str> {
    report.failed.iter().map(|finding| finding.label).collect()
}

fn lines(count: usize, text: &str) -> String {
    format!("{}\n", vec![text; count].join("\n"))
}

#[test]
fn 何も触らなければ通る() {
    let repo = TempRepo::new(
        "clean",
        &[("src/a.rs", "fn a() {}\n")],
        &[("src/a.rs", "fn a() {}\nfn b() {}\n")],
    );

    let report = run(&repo, &[]);

    assert!(report.failed.is_empty());
    assert!(report.labeled.is_empty());
}

#[test]
fn 検査の設定ファイルを触ると赤() {
    for name in [
        "clippy.toml",
        "crates/x/clippy.toml",
        "rustfmt.toml",
        "rust-toolchain.toml",
        "check.sh",
        "deny.toml",
        ".github/workflows/ci.yml",
        "tests/golden/a.txt",
    ] {
        let repo = TempRepo::new("config", &[("a.txt", "1\n")], &[(name, "a = 1\n")]);

        let report = run(&repo, &[]);

        assert_eq!(labels_of(&report), ["allow-config"], "{name}");
        assert!(report.failed[0].message.contains(name));
    }
}

#[test]
fn 設定の変更はラベルで通り_通したことが分かる() {
    let repo = TempRepo::new(
        "config-label",
        &[("a.txt", "1\n")],
        &[("clippy.toml", "a = 1\n")],
    );

    let report = run(&repo, &["allow-config"]);

    assert!(report.failed.is_empty());
    assert_eq!(report.labeled.len(), 1);
    assert_eq!(report.labeled[0].label, "allow-config");
}

#[test]
fn 別のラベルでは通らない() {
    let repo = TempRepo::new(
        "wrong-label",
        &[("a.txt", "1\n")],
        &[("clippy.toml", "a = 1\n")],
    );

    let report = run(&repo, &["allow-large-pr"]);

    assert_eq!(labels_of(&report), ["allow-config"]);
}

#[test]
fn ルートの_cargo_toml_の_workspace_lints_を変えると赤() {
    let changed = ROOT_CARGO.replace("deny", "allow");
    let repo = TempRepo::new(
        "lints",
        &[("Cargo.toml", ROOT_CARGO)],
        &[("Cargo.toml", &changed)],
    );

    let report = run(&repo, &[]);

    assert_eq!(labels_of(&report), ["allow-config"]);
}

#[test]
fn ルートの_cargo_toml_の_lints_以外やコメントの変更は通る() {
    let changed = ROOT_CARGO.replace(
        "members = [\"crates/*\"]",
        "# 説明\nmembers = [\"crates/*\", \"tools/*\"]",
    );
    let repo = TempRepo::new(
        "lints-other",
        &[("Cargo.toml", ROOT_CARGO)],
        &[("Cargo.toml", &changed)],
    );

    let report = run(&repo, &[]);

    assert!(report.failed.is_empty());
}

#[test]
fn acceptance_の_passes_だけの変更は通り_ほかの変更は赤() {
    let passed = ACCEPTANCE.replace("false", "true");
    let reworded = ACCEPTANCE.replace("\"text\": \"x\"", "\"text\": \"y\"");
    let only_passes = TempRepo::new(
        "acc-passes",
        &[("acceptance.json", ACCEPTANCE)],
        &[("acceptance.json", &passed)],
    );
    let other = TempRepo::new(
        "acc-other",
        &[("acceptance.json", ACCEPTANCE)],
        &[("acceptance.json", &reworded)],
    );

    assert!(run(&only_passes, &[]).failed.is_empty());
    assert_eq!(labels_of(&run(&other, &[])), ["allow-config"]);
}

#[test]
fn 追加が300行を超えると赤で_300行ちょうどは通る() {
    let over = TempRepo::new(
        "large",
        &[("a.txt", "1\n")],
        &[("src/big.rs", &lines(301, "let x = 1;"))],
    );
    let exact = TempRepo::new(
        "exact",
        &[("a.txt", "1\n")],
        &[("src/big.rs", &lines(300, "let x = 1;"))],
    );

    let report = run(&over, &[]);

    assert_eq!(labels_of(&report), ["allow-large-pr"]);
    assert!(report.failed[0].message.contains("301"));
    assert!(run(&exact, &[]).failed.is_empty());
}

#[test]
fn コメントと空行とテストとドキュメントは大きさに数えない() {
    let comments = lines(400, "// 説明");
    let blanks = "\n".repeat(400);
    let repo = TempRepo::new(
        "not-counted",
        &[("a.txt", "1\n")],
        &[
            ("src/a.rs", &format!("{comments}{blanks}")),
            ("tests/big.rs", &lines(400, "let x = 1;")),
            ("crates/a/tests/big.rs", &lines(400, "let x = 1;")),
            ("docs/a.txt", &lines(400, "x")),
            ("README.md", &lines(400, "x")),
            ("data.json", &lines(400, "x")),
            ("Cargo.lock", &lines(400, "x")),
        ],
    );

    let report = run(&repo, &[]);

    assert!(report.failed.is_empty());
}

#[test]
fn 大きい_pr_はラベルで通る() {
    let repo = TempRepo::new(
        "large-label",
        &[("a.txt", "1\n")],
        &[("src/big.rs", &lines(301, "let x = 1;"))],
    );

    let report = run(&repo, &["allow-large-pr"]);

    assert!(report.failed.is_empty());
    assert_eq!(report.labeled[0].label, "allow-large-pr");
}

#[test]
fn テストの数が減ると赤で_増えたり同じなら通る() {
    let two = "#[test]\nfn a() {}\n#[test]\nfn b() {}\nconst S: &str = \"#[test]\";\n";
    let one = "#[test]\nfn a() {}\n";
    let three = "#[test]\nfn a() {}\n#[test]\nfn b() {}\n#[test]\nfn c() {}\n";
    let less = TempRepo::new(
        "tests-less",
        &[("crates/a/src/lib.rs", two)],
        &[("crates/a/src/lib.rs", one)],
    );
    let more = TempRepo::new(
        "tests-more",
        &[("crates/a/src/lib.rs", two)],
        &[("crates/a/src/lib.rs", three)],
    );
    let same = TempRepo::new(
        "tests-same",
        &[("tools/paint-check/tests/t.rs", two)],
        &[("tools/paint-check/tests/t.rs", two), ("a.txt", "1\n")],
    );

    let report = run(&less, &[]);

    assert_eq!(labels_of(&report), ["allow-test-decrease"]);
    assert!(report.failed[0].message.contains("2 件 → 1 件"));
    assert!(run(&more, &[]).failed.is_empty());
    assert!(run(&same, &[]).failed.is_empty());
    assert!(run(&less, &["allow-test-decrease"]).failed.is_empty());
}

#[test]
fn 新しい依存を足すと赤() {
    let base = "[package]\nname = \"a\"\n\n[dependencies]\nserde.workspace = true\n";
    for added in [
        "[dependencies]\nserde.workspace = true\nrand = \"0.8\"\n",
        "[dependencies]\nserde.workspace = true\n\n[dev-dependencies]\ntempfile = \"3\"\n",
        "[dependencies]\nserde.workspace = true\n\n[build-dependencies]\ncc = \"1\"\n",
        "[dependencies]\nserde.workspace = true\n\n[dependencies.rand]\nversion = \"0.8\"\n",
    ] {
        let head = format!("[package]\nname = \"a\"\n\n{added}");
        let repo = TempRepo::new(
            "dep",
            &[("Cargo.toml", ROOT_CARGO), ("crates/a/Cargo.toml", base)],
            &[("crates/a/Cargo.toml", &head)],
        );

        let report = run(&repo, &[]);

        assert_eq!(labels_of(&report), ["allow-new-dependency"], "{added}");
    }
}

#[test]
fn ワークスペースの依存表に足しても赤で_ラベルなら通る() {
    let head = ROOT_CARGO.replace("serde = \"1\"\n", "serde = \"1\"\nrand = \"0.8\"\n");
    let repo = TempRepo::new(
        "dep-ws",
        &[("Cargo.toml", ROOT_CARGO)],
        &[("Cargo.toml", &head)],
    );

    let report = run(&repo, &[]);

    assert_eq!(labels_of(&report), ["allow-new-dependency"]);
    assert!(report.failed[0].message.contains("rand"));
    assert!(run(&repo, &["allow-new-dependency"]).failed.is_empty());
}

#[test]
fn すでにある依存を別のクレートが使うだけなら通る() {
    let a = "[package]\nname = \"a\"\n\n[dependencies]\nserde.workspace = true\n";
    let b = "[package]\nname = \"b\"\n\n[dependencies]\nserde.workspace = true\n";
    let repo = TempRepo::new(
        "dep-reuse",
        &[("Cargo.toml", ROOT_CARGO), ("crates/a/Cargo.toml", a)],
        &[("crates/b/Cargo.toml", b)],
    );

    let report = run(&repo, &[]);

    assert!(report.failed.is_empty());
}

#[test]
fn 複数の違反はラベルごとに分かれる() {
    let head = [
        ("clippy.toml", "a = 1\n"),
        ("src/big.rs", &*lines(301, "let x = 1;")),
    ];
    let repo = TempRepo::new("multi", &[("a.txt", "1\n")], &head);

    let report = run(&repo, &["allow-config"]);

    assert_eq!(labels_of(&report), ["allow-large-pr"]);
    assert_eq!(report.labeled[0].label, "allow-config");
}

#[test]
fn 基準の_ref_が無ければ失敗する() {
    let repo = TempRepo::new("no-base", &[("a.txt", "1\n")], &[("b.txt", "1\n")]);

    let result = check_pr(repo.path(), "no-such-ref", &[]);

    assert!(result.is_err());
}

#[test]
fn base_の指定が無い呼び出しは使い方を出して失敗する() {
    let output = Command::new(env!("CARGO_BIN_EXE_paint-check"))
        .arg("pr")
        .output()
        .unwrap_or_else(|error| panic!("動かせません: {error}"));

    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("使い方: paint-check pr --base"));
}
