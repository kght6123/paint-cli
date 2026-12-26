// PR の差分の検査のテスト。一時フォルダに本物の git リポジトリを作り、base（main）と HEAD（feature）を commit して検査する。
use paint_check::pr::{PrReport, check_pr};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

// ルートの Cargo.toml の見本。依存の表（serde）と [workspace.lints] を持つ。
const ROOT_CARGO: &str = "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nserde = \"1\"\n\n[workspace.lints.clippy]\ndbg_macro = \"deny\"\n";
// acceptance.json の見本。1行に passes がある。
const ACCEPTANCE: &str =
    "{\n  \"criteria\": [\n    {\"id\": \"A1\", \"text\": \"x\", \"passes\": false}\n  ]\n}\n";

// 一時の git リポジトリ。new で、base を main に commit し、feature ブランチに head を commit する。Drop で、失敗しても消す。
struct TempRepo(PathBuf);

impl TempRepo {
    // label は、テストごとに別のフォルダにするための名前。base と head は (ファイル名, 中身) の並び。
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

    // git を動かす。失敗したら、そのテストを失敗させる（テストの補助なので、unwrap_or_else で panic!）。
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

// 検査を流して結果を返す。labels は、人が付けたことにするラベル。
fn run(repo: &TempRepo, labels: &[&str]) -> PrReport {
    let labels: Vec<String> = labels.iter().map(ToString::to_string).collect();

    check_pr(repo.path(), "main", &labels).unwrap_or_else(|error| panic!("検査できません: {error}"))
}

// 赤になったものの、付けるべきラベルの並び。
fn labels_of(report: &PrReport) -> Vec<&str> {
    report.failed.iter().map(|finding| finding.label).collect()
}

// text を count 行並べた文字。大きい差分を作るのに使う。
fn lines(count: usize, text: &str) -> String {
    format!("{}\n", vec![text; count].join("\n"))
}

#[test]
// 設定にも依存にも触れない、小さな変更。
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
// 設定ファイルの名前ごとに、1つずつ別のリポジトリで試す。
fn 検査の設定ファイルを触ると赤() {
    for name in [
        "clippy.toml",
        "crates/x/clippy.toml",
        "rustfmt.toml",
        "rust-toolchain.toml",
        "check.sh",
        "deny.toml",
        "deps-allowed.toml",
        ".github/workflows/ci.yml",
        "tests/golden/a.txt",
        ".cargo/config.toml",
        "tools/paint-check/src/pr.rs",
        "tools/paint-check/Cargo.toml",
        ".cargo/config",
    ] {
        let repo = TempRepo::new("config", &[("a.txt", "1\n")], &[(name, "a = 1\n")]);

        let report = run(&repo, &[]);

        assert_eq!(labels_of(&report), ["allow-config"], "{name}");
        assert!(report.failed[0].message.contains(name));
    }
}

#[test]
// ラベルがあれば failed は空で、labeled に入る（main が標準出力に出す）。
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
// ラベルは検査ごとに別。allow-large-pr では設定の変更は通らない。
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
// deny を allow に変える。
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
// [workspace] の members とコメントだけの変更は、lints ではないので通る。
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
// passes を false から true にするだけなら通る。text を変えれば赤。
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
// 301行は赤、300行は通る。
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
// コメント・空行・tests/・docs/・.md・.json・Cargo.lock は、400行ずつ足しても数えない。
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
// allow-large-pr があれば通る。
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
// base に2件、HEAD に1件で赤。文字列の中の #[test] は数えない。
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
// [dependencies]・[dev-dependencies]・[build-dependencies]・[dependencies.名前] の4つの形。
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
// [workspace.dependencies] に rand を足す。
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
// serde は base の時点でどこかにある名前なので、新しい依存ではない。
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
// 設定とサイズの両方に当たり、allow-config だけ付けると、サイズだけが赤で残る。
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
// 存在しない ref は Err（git の失敗）。
fn 基準の_ref_が無ければ失敗する() {
    let repo = TempRepo::new("no-base", &[("a.txt", "1\n")], &[("b.txt", "1\n")]);

    let result = check_pr(repo.path(), "no-such-ref", &[]);

    assert!(result.is_err());
}

#[test]
// CARGO_BIN_EXE_paint-check は、ビルドした paint-check の実行ファイルの場所。--base 無しは終了コード 1。
fn base_の指定が無い呼び出しは使い方を出して失敗する() {
    let output = Command::new(env!("CARGO_BIN_EXE_paint-check"))
        .arg("pr")
        .output()
        .unwrap_or_else(|error| panic!("動かせません: {error}"));

    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("使い方: paint-check pr --base"));
}

#[test]
// クレートの Cargo.toml の [lints] を消す（ルートの lints を使わなくなる）と赤。lints の外の変更は通る。
fn クレート側の_lints_を消すと赤() {
    let base = "[package]\nname = \"a\"\n\n[lints]\nworkspace = true\n";
    let no_lints = "[package]\nname = \"a\"\n";
    let renamed = base.replace("\"a\"", "\"b\"");
    let removed = TempRepo::new(
        "crate-lints-removed",
        &[("crates/a/Cargo.toml", base)],
        &[("crates/a/Cargo.toml", no_lints)],
    );
    let other = TempRepo::new(
        "crate-lints-renamed",
        &[("crates/a/Cargo.toml", base)],
        &[("crates/a/Cargo.toml", &renamed)],
    );

    let report = run(&removed, &[]);

    assert_eq!(labels_of(&report), ["allow-config"]);
    assert!(report.failed[0].message.contains("crates/a/Cargo.toml"));
    assert!(run(&other, &[]).failed.is_empty());
}

#[test]
// [patch]・[replace]・[profile] は、依存の差し替えやビルドの設定。allow-config に決めた。
fn patch_と_replace_と_profile_の変更は赤() {
    let base = "[package]\nname = \"a\"\n";
    for added in [
        "[patch.crates-io]\nfoo = { path = \"../foo\" }\n",
        "[replace]\n\"foo:1.0.0\" = { path = \"../foo\" }\n",
        "[profile.release]\nopt-level = 0\n",
    ] {
        let head = format!("{base}\n{added}");
        let repo = TempRepo::new("tables", &[("Cargo.toml", base)], &[("Cargo.toml", &head)]);

        let report = run(&repo, &[]);

        assert_eq!(labels_of(&report), ["allow-config"], "{added}");
        assert!(run(&repo, &["allow-config"]).failed.is_empty());
    }
}

#[test]
// - で始まる base は、git のオプションと取り違えないよう、実行前に断る。
fn 基準がハイフンで始まるなら断る() {
    let repo = TempRepo::new("dash", &[("a.txt", "1\n")], &[("clippy.toml", "a = 1\n")]);

    for base in ["--independent", "-x"] {
        let result = check_pr(repo.path(), base, &[]);

        assert!(result.is_err(), "{base}");
    }
}

#[test]
// 実行ファイルに --base --independent を渡すと、使い方を出して終了コード 1。
fn base_にハイフン始まりを渡した呼び出しは使い方を出して失敗する() {
    let output = Command::new(env!("CARGO_BIN_EXE_paint-check"))
        .args(["pr", "--base", "--independent"])
        .output()
        .unwrap_or_else(|error| panic!("動かせません: {error}"));

    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("使い方: paint-check pr --base"));
}

#[test]
// 実行ファイルは、置いてある場所ではなく、いまのフォルダのリポジトリを見る（CI は、ベース側でビルドした checker で PR の作業ツリーを見る）。
// サブフォルダから動かしても、リポジトリの一番上を基準にして同じ結果になる。ラベルを渡せば、標準出力に通したことが出る。
fn 実行ファイルはいまのフォルダのリポジトリを見る() {
    let repo = TempRepo::new(
        "cwd",
        &[("crates/a/src/lib.rs", "#[test]\nfn a() {}\n")],
        &[("clippy.toml", "a = 1\n"), ("crates/a/src/lib.rs", "")],
    );
    let sub = repo.path().join("crates/a");
    let run_in = |dir: &Path, labels: &str| {
        Command::new(env!("CARGO_BIN_EXE_paint-check"))
            .current_dir(dir)
            .env("PAINT_PR_LABELS", labels)
            .args(["pr", "--base", "main"])
            .output()
            .unwrap_or_else(|error| panic!("動かせません: {error}"))
    };

    let red = run_in(repo.path(), "");
    let red_sub = run_in(&sub, "");
    let green = run_in(&sub, "allow-config,allow-test-decrease");

    assert_eq!(red.status.code(), Some(1));
    assert_eq!(red_sub.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&red.stderr).contains("allow-config"));
    assert!(String::from_utf8_lossy(&red_sub.stderr).contains("allow-test-decrease"));
    assert_eq!(green.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&green.stdout).contains("ラベル allow-config で通しました"));
}
