// PR の差分の検査のテスト。一時フォルダに本物の git リポジトリを作り、base（main）と HEAD（feature）を commit して検査する。
use paint_check::pr::{PrReport, check_pr};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
// atomic は、複数のスレッドが同時に触っても壊れない数。AtomicUsize は usize（0 以上の整数）の数、Ordering は「ほかのスレッドにどう見えるか」の指定。
use std::sync::atomic::{AtomicUsize, Ordering};
// thread は、スレッド（同時に進む処理）を作る道具。
use std::thread;

// ルートの Cargo.toml の見本。依存の表（serde）と [workspace.lints] を持つ。
const ROOT_CARGO: &str = "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nserde = \"1\"\n\n[workspace.lints.clippy]\ndbg_macro = \"deny\"\n";
// web/package.json の見本。scripts と dependencies と devDependencies を持つ。
const PACKAGE_JSON: &str = "{\n  \"name\": \"paint-web\",\n  \"scripts\": {\n    \"test\": \"vp test run\"\n  },\n  \"dependencies\": {\n    \"react\": \"^19.3.0\"\n  },\n  \"devDependencies\": {\n    \"vitest\": \"5.1.2\"\n  }\n}\n";
// acceptance.json の見本。1行に passes がある。
const ACCEPTANCE: &str =
    "{\n  \"criteria\": [\n    {\"id\": \"A1\", \"text\": \"x\", \"passes\": false}\n  ]\n}\n";

// TempRepo の場所に付ける連番。スレッドをまたいで、同じ番号が出ない。
// static は、プログラム全体で 1 つだけある値（const は使うたびに複製されるが、static は同じ場所を指す）。AtomicUsize::new(0) は、0 から始まる数。
static COUNTER: AtomicUsize = AtomicUsize::new(0);

// 一時の git リポジトリ。new で、base を main に commit し、feature ブランチに head を commit する。Drop で、失敗しても消す。
struct TempRepo(PathBuf);

impl TempRepo {
    // label は、テストごとに別のフォルダにするための名前。base と head は (ファイル名, 中身) の並び。
    fn new(label: &str, base: &[(&str, &str)], head: &[(&str, &str)]) -> Self {
        // 同じ名前（label）を、いくつかのスレッドが同時に使っても、場所が重ならないように、連番も付ける。
        // fetch_add(1, ..) は、数を 1 増やして、増やす前の値を返す。この 2 つが 1 回の不可分な操作なので、2 つのスレッドが同じ値を受け取ることはない。Ordering::Relaxed は、順番の保証は要らず、数が壊れないことだけ求める指定。
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        // format! の {label} と {number} は、変数を埋め込む。{} は、後ろに並べた値（プロセス番号）を入れる。
        let root = std::env::temp_dir().join(format!(
            "paint-check-pr-{label}-{}-{number}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap_or_else(|error| panic!("作れません: {error}"));
        let repo = Self(root);

        // 名前とメールは、init のあとに git config で書く代わりに、git を動かすたびに環境変数で渡す（下の git を参照）。
        repo.git(&["init", "-q", "-b", "main"]);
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
            // 名前と署名の設定は、git config で 1 つずつ書かずに、動かすたびに渡す（git の起動を 3 回減らす）。
            // -c 名前=値 は、この 1 回だけ git の設定を変える。commit.gpgsign=false は、commit に署名しない設定（手元の設定に左右されない）。
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            // envs は、環境変数を（名前, 値）の組の並びでまとめて渡す。GIT_AUTHOR_* と GIT_COMMITTER_* は、commit に書く名前とメール。
            .envs([
                ("GIT_AUTHOR_NAME", "t"),
                ("GIT_AUTHOR_EMAIL", "t@example.com"),
                ("GIT_COMMITTER_NAME", "t"),
                ("GIT_COMMITTER_EMAIL", "t@example.com"),
            ])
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

// items を 1 つずつ別のスレッドで f に渡し、全部が終わるまで待つ。1 つが落ちる（assert! が外れる）と、全体が落ちる。
// 1 つのテストの中で、いくつもの一時リポジトリ（git を何度も動かす）を順に作る繰り返しを、同時に進めて、待ち時間を短くする。
// <T: Send, const N: usize> は、型の引数 T（1 つの項目の型。: Send は「別のスレッドへ渡せる型」という条件）と、定数の引数 N（配列の長さ）。[T; N] は、T が N 個並んだ配列。
// impl Fn(T) + Sync は、「T を 1 つ受け取るクロージャで、複数のスレッドから同時に呼んでよいもの」。
fn each<T: Send, const N: usize>(items: [T; N], f: impl Fn(T) + Sync) {
    // &f は、クロージャを借りる。借りた参照は、下の move のクロージャにコピーして持たせられる（クロージャ本体は 1 つのまま、全スレッドで共有する）。
    let f = &f;

    // thread::scope は、中で作ったスレッドが全部終わるまで待ってから戻る。ふつうの thread::spawn と違い、この関数の変数を借りたままスレッドに渡せる。1 つのスレッドが落ちると、scope も落ちる。
    thread::scope(|scope| {
        // 配列を for で回すと、項目の持ち主が item に移る（借りずに受け取る）。
        for item in items {
            // spawn は、クロージャを新しいスレッドで動かす。move は、item と f をクロージャの中へ持ち込む印。
            scope.spawn(move || f(item));
        }
    });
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
    each(
        [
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
        ],
        |name| {
            let repo = TempRepo::new("config", &[("a.txt", "1\n")], &[(name, "a = 1\n")]);

            let report = run(&repo, &[]);

            assert_eq!(labels_of(&report), ["allow-config"], "{name}");
            assert!(report.failed[0].message.contains(name));
        },
    );
}

#[test]
// web/ の検査の設定（型・lint・自作の検査・Storybook・E2E の設定と、違反の見本とそのテスト）も、緩めると検査が弱くなるので、設定として数える。
// each([ ... ], |name| { ... }) は、配列の文字を 1 つずつ別のスレッドで同時に動かす（以前の for name in [ ... ] と同じ確認を、同時に進める）。|name| { ... } は、1 つの項目を受け取るクロージャで、本体の最後の }); までが 1 項目分の確認。TempRepo::new の 3 つ目の引数 &[(name, 中身)] は、そのファイルだけを足した PR。assert_eq!(a, b, "{name}") の 3 つ目は、失敗したときに出す文（どのファイルか）。
fn web_の検査の設定を触ると赤() {
    each(
        [
            "web/vite.config.ts",
            "web/tsconfig.json",
            "web/lint/rules.ts",
            "web/lint/paint-plugin.ts",
            "web/checks/run.mts",
            "web/.storybook/main.ts",
            "web/.storybook/vitest.config.ts",
            "web/e2e/vitest.config.ts",
            "web/tests/violations/bad/UsesAny.tsx",
            "web/tests/violations/ok/components/atoms/UsesSiblingByName.tsx",
            "web/tests/lint-violations.test.ts",
            "web/tests/checks.test.ts",
            "web/tests/order.test.ts",
            "web/tests/pipeline.test.ts",
            "web/tests/tree.ts",
        ],
        |name| {
            let repo = TempRepo::new(
                "web-config",
                &[("a.txt", "1\n")],
                &[(name, "const a = 1;\n")],
            );

            let report = run(&repo, &[]);

            assert_eq!(labels_of(&report), ["allow-config"], "{name}");
            assert!(report.failed[0].message.contains(name));
        },
    );
}

#[test]
// 同じ名前でも、web/ の外や、ふつうのコードとテストは、設定ではない。
// report.failed.is_empty() は、赤になったものが 1 つも無いこと。web/e2e/harness.ts のように、同じ web/e2e/ の下でも、vitest.config.ts 以外は設定ではない。
fn web_のふつうのコードとテストは設定に数えない() {
    let repo = TempRepo::new(
        "web-plain",
        &[("a.txt", "1\n")],
        &[
            ("web/src/a.ts", "const a = 1;\n"),
            ("web/src/hooks/zoom.ts", "const a = 1;\n"),
            ("web/tests/zoom.test.ts", "const a = 1;\n"),
            ("web/e2e/serve.e2e.ts", "const a = 1;\n"),
            ("web/e2e/harness.ts", "const a = 1;\n"),
            ("other/vite.config.ts", "const a = 1;\n"),
            ("other/tsconfig.json", "{}\n"),
        ],
    );

    let report = run(&repo, &[]);

    assert!(report.failed.is_empty());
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
// web/ の TypeScript の // の行と、web/tests/ は、400行ずつ足しても数えない。コードの行は数える。
fn ts_の_コメント行と_web_の_tests_は大きさに数えない() {
    let ts_comments = lines(400, "// 説明");
    let comment_repo = TempRepo::new(
        "ts-comments",
        &[("a.txt", "1\n")],
        &[
            ("web/src/a.ts", &ts_comments),
            ("web/src/b.tsx", &ts_comments),
            ("web/src/c.mts", &ts_comments),
            ("web/tests/big.test.ts", &lines(400, "const x = 1;")),
        ],
    );
    let code_repo = TempRepo::new(
        "ts-code",
        &[("a.txt", "1\n")],
        &[("web/src/a.ts", &lines(301, "const x = 1;"))],
    );

    assert!(run(&comment_repo, &[]).failed.is_empty());
    assert_eq!(labels_of(&run(&code_repo, &[])), ["allow-large-pr"]);
}

#[test]
// TypeScript の /* */ の行は、// ではないので、コメントとは数えない（今の仕様）。301行足すと大きすぎで赤になる。
fn ts_の_ブロックコメントの行は大きさに数える() {
    let repo = TempRepo::new(
        "ts-block-comments",
        &[("a.txt", "1\n")],
        &[("web/src/a.ts", &lines(301, "/* 説明 */"))],
    );

    assert_eq!(labels_of(&run(&repo, &[])), ["allow-large-pr"]);
}

// 追加の .rs の中身 head を、a.txt だけの base に足した PR を検査して、赤の印（ラベル）の並びを返す。
fn size_labels(label: &str, head: &str) -> Vec<&'static str> {
    let repo = TempRepo::new(label, &[("a.txt", "1\n")], &[("src/a.rs", head)]);

    run(&repo, &[])
        .failed
        .iter()
        .map(|finding| finding.label)
        .collect()
}

#[test]
// #[cfg(test)] の mod tests { ... } の中の追加行は、400行あっても数えない。
fn インラインの_cfg_test_の追加行は大きさに数えない() {
    let head = format!(
        "fn a() {{}}\n\n#[cfg(test)]\nmod tests {{\n{}}}\n",
        lines(400, "    fn f() {}")
    );

    assert!(size_labels("inline-test", &head).is_empty());
}

#[test]
// cfg(not(test)) は本番のコード、cfg(any(test, x)) は test でなくても入るので、どちらも数える（301行で赤）。
fn cfg_not_test_と_cfg_any_test_は大きさに数える() {
    for attribute in [
        "#[cfg(not(test))]",
        "#[cfg(any(test, feature = \"x\"))]",
        "#[cfg(all(not(test), unix))]",
        "#[cfg(feature = \"test\")]",
    ] {
        let head = format!(
            "{attribute}\nmod body {{\n{}}}\n",
            lines(298, "    fn f() {}")
        );

        assert_eq!(
            size_labels("not-test", &head),
            ["allow-large-pr"],
            "{attribute}"
        );
    }
}

#[test]
// 本体の301行は、同じファイルに cfg(test) のテストが何行あっても、赤になる。
fn 本体の行は_インラインのテストと一緒でも数える() {
    let head = format!(
        "{}\n#[cfg(test)]\nmod tests {{\n{}}}\n",
        lines(301, "fn f() {}"),
        lines(400, "    fn g() {}")
    );

    assert_eq!(size_labels("body-and-test", &head), ["allow-large-pr"]);
}

#[test]
// 本体の300行と、テストの400行を一緒に足しても、数えるのは本体の分だけ（300行ちょうど）なので通る。
fn 本体が300行ちょうどなら_インラインのテストを足しても通る() {
    let head = format!(
        "{}\n#[cfg(test)]\nmod tests {{\n{}}}\n",
        lines(300, "fn f() {}"),
        lines(400, "    fn g() {}")
    );

    assert!(size_labels("body-exact", &head).is_empty());
}

#[test]
// 入れ子（本体の mod の中の cfg(test) の関数、cfg(test) の mod の中の mod）、属性が複数、all(test, ...)、impl の中、ファイル全体の #![cfg(test)] は、どれも数えない。
fn 入れ子や複数の属性でも_cfg_test_の追加行は数えない() {
    let nested_fn = format!(
        "mod body {{\n    #[cfg(test)]\n    fn helper() {{\n{}    }}\n}}\n",
        lines(400, "        let x = 1;")
    );
    let nested_mod = format!(
        "#[cfg(test)]\nmod tests {{\n    mod deep {{\n{}    }}\n}}\n",
        lines(400, "        fn f() {}")
    );
    let attributes = format!(
        "#[derive(Debug)]\n#[cfg(test)]\n#[doc = \"x\"]\nmod tests {{\n{}}}\n",
        lines(400, "    fn f() {}")
    );
    let with_all = format!(
        "#[cfg(all(test, feature = \"x\"))]\nmod tests {{\n{}}}\n",
        lines(400, "    fn f() {}")
    );
    let in_impl = format!(
        "struct S;\nimpl S {{\n    #[cfg(test)]\n    fn helper() {{\n{}    }}\n}}\n",
        lines(400, "        let x = 1;")
    );
    let whole_file = format!("#![cfg(test)]\n{}", lines(400, "fn f() {}"));

    each(
        [
            ("nested-fn", nested_fn),
            ("nested-mod", nested_mod),
            ("attributes", attributes),
            ("all", with_all),
            ("impl", in_impl),
            ("whole-file", whole_file),
        ],
        |(name, head)| {
            assert!(size_labels(name, &head).is_empty(), "{name}");
        },
    );
}

#[test]
// 元からあるファイルへの足し方。mod tests の中に足した400行は通り、mod tests より前（本体）に足した301行は赤。行番号が合っているか（差分の @@ の読み）も確かめる。
fn 既存のファイルの途中に足しても_本体とインラインのテストを分ける() {
    let base = "fn a() {}\n\n#[cfg(test)]\nmod tests {\n    fn t() {}\n}\n";
    let in_tests = format!(
        "fn a() {{}}\n\n#[cfg(test)]\nmod tests {{\n    fn t() {{}}\n{}}}\n",
        lines(400, "    fn f() {}")
    );
    let in_body = format!(
        "fn a() {{}}\n{}\n#[cfg(test)]\nmod tests {{\n    fn t() {{}}\n}}\n",
        lines(301, "fn f() {}")
    );
    let ok = TempRepo::new(
        "insert-test",
        &[("src/a.rs", base)],
        &[("src/a.rs", &in_tests)],
    );
    let red = TempRepo::new(
        "insert-body",
        &[("src/a.rs", base)],
        &[("src/a.rs", &in_body)],
    );

    assert!(run(&ok, &[]).failed.is_empty());
    assert_eq!(labels_of(&run(&red, &[])), ["allow-large-pr"]);
}

#[test]
// 構文として読めない .rs は、どこがテストか分からないので、全部数える（301行で赤）。
fn 構文として読めない_rs_は全部数える() {
    let head = format!(
        "#[cfg(test)]\nmod tests {{\n{}",
        lines(301, "    fn f() {}")
    );

    assert_eq!(size_labels("broken", &head), ["allow-large-pr"]);
}

#[test]
// 追加行が「++ b/tests/x.rs」で始まると、差分では「+++ b/tests/x.rs」になる。ファイルの見出しと取り違えると、あとの301行が tests/ のものとして飛ばされる。
fn 追加行が_b_パスで始まっても見出しと取り違えず数える() {
    let head = format!("++ b/tests/x.rs\n{}", lines(301, "fn f() {}"));

    assert_eq!(size_labels("fake-header", &head), ["allow-large-pr"]);
}

#[test]
// UTF-8 でない .rs が差分にあっても、検査は止まらない。読めないファイルは、どこがテストか分からないので、全部数える。
fn utf_8_でない_rs_があっても止まらず数える() {
    let repo = TempRepo::new(
        "non-utf8",
        &[("a.txt", "1\n")],
        &[("src/big.rs", &lines(301, "fn f() {}"))],
    );
    let bytes = b"// \xff\xfe\n#[cfg(test)]\nmod tests {\n    fn t() {}\n}\n";
    fs::write(repo.path().join("src/latin.rs"), bytes)
        .unwrap_or_else(|error| panic!("書けません: {error}"));
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-q", "-m", "bytes"]);

    assert_eq!(labels_of(&run(&repo, &[])), ["allow-large-pr"]);
}

#[test]
// UTF-8 でないバイトを含むファイル名の .rs も、検査は止まらない（git show が読めなくても、全部数える側に進む）。
fn utf_8_でない名前の_rs_があっても止まらず数える() {
    use std::ffi::OsStr;
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    use std::process::Stdio;

    let repo = TempRepo::new(
        "non-utf8-name",
        &[("a.txt", "1\n")],
        &[("src/big.rs", &lines(301, "fn f() {}"))],
    );
    let mut hash = Command::new("git")
        .current_dir(repo.path())
        .args(["hash-object", "-w", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("git を動かせません: {error}"));
    hash.stdin
        .take()
        .unwrap_or_else(|| panic!("stdin がありません"))
        .write_all(b"fn t() {}\n")
        .unwrap_or_else(|error| panic!("書けません: {error}"));
    let output = hash
        .wait_with_output()
        .unwrap_or_else(|error| panic!("待てません: {error}"));
    let blob = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let status = Command::new("git")
        .current_dir(repo.path())
        .args(["update-index", "--add", "--cacheinfo", "100644"])
        .arg(&blob)
        .arg(OsStr::from_bytes(b"src/\xff.rs"))
        .status()
        .unwrap_or_else(|error| panic!("git を動かせません: {error}"));
    assert!(status.success());
    repo.git(&["commit", "-q", "-m", "name"]);

    assert_eq!(labels_of(&run(&repo, &[])), ["allow-large-pr"]);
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
    each(
        [
            "[dependencies]\nserde.workspace = true\nrand = \"0.8\"\n",
            "[dependencies]\nserde.workspace = true\n\n[dev-dependencies]\ntempfile = \"3\"\n",
            "[dependencies]\nserde.workspace = true\n\n[build-dependencies]\ncc = \"1\"\n",
            "[dependencies]\nserde.workspace = true\n\n[dependencies.rand]\nversion = \"0.8\"\n",
        ],
        |added| {
            let head = format!("[package]\nname = \"a\"\n\n{added}");
            let repo = TempRepo::new(
                "dep",
                &[("Cargo.toml", ROOT_CARGO), ("crates/a/Cargo.toml", base)],
                &[("crates/a/Cargo.toml", &head)],
            );

            let report = run(&repo, &[]);

            assert_eq!(labels_of(&report), ["allow-new-dependency"], "{added}");
        },
    );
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

// ROOT_CARGO（そのまま）に、lints を弱める表を、いろいろな見出しの書き方で足したもの。base の lints は消えていないので、行ごとの比べ方だと見逃す。
// 空白入りの見出し・行末コメント・{ } の書き方。
#[test]
fn cargo_toml_の書き方を変えて足した_lints_も赤() {
    for added in [
        "\n[ workspace.lints.rust ]\nunsafe_code = \"allow\"\n",
        "\n[workspace.lints.rust] # 説明\nunsafe_code = \"allow\"\n",
        "\n[workspace.lints]\nrust.unsafe_code = \"allow\"\n",
        "\n[workspace.lints.\"rust\"]\nunsafe_code = \"allow\"\n",
    ] {
        let head = format!("{ROOT_CARGO}{added}");
        let repo = TempRepo::new(
            "toml-forms",
            &[("Cargo.toml", ROOT_CARGO)],
            &[("Cargo.toml", &head)],
        );

        let report = run(&repo, &[]);

        assert_eq!(labels_of(&report), ["allow-config"], "{added}");
    }
}

#[test]
fn トップレベルのドット記法の_lints_と_profile_と_patch_と_replace_も赤() {
    let base = "[package]\nname = \"a\"\n";
    each(
        [
            "workspace.lints.rust.unsafe_code = \"allow\"\n",
            "lints.workspace = true\n",
            "profile.release.opt-level = 0\n",
            "patch.crates-io.foo = { path = \"../foo\" }\n",
            "replace.\"foo:1.0.0\" = { path = \"../foo\" }\n",
            "[ lints ]\nworkspace = true\n",
            "[ profile.release ]\nopt-level = 0\n",
            "[profile.release] # 説明\nopt-level = 0\n",
        ],
        |added| {
            // トップレベルのドット記法は、[package] などの見出しより前に書かないと、その見出しの表の中のキーになる。
            let head = format!("{added}\n{base}");
            let repo = TempRepo::new("dotted", &[("Cargo.toml", base)], &[("Cargo.toml", &head)]);

            let report = run(&repo, &[]);

            assert_eq!(labels_of(&report), ["allow-config"], "{added}");
        },
    );
}

#[test]
fn クレート側の_lints_の書き方が変わるだけなら通る() {
    let base = "[package]\nname = \"a\"\n\n[lints]\nworkspace = true\n";
    let dotted = "lints.workspace = true\n\n[package]\nname = \"a\"\n";
    let spaced = "# 説明\n[package]\nname = \"a\"\n\n[ lints ] # 説明\nworkspace   =   true\n";
    for head in [dotted, spaced] {
        let repo = TempRepo::new(
            "lints-form",
            &[("Cargo.toml", base)],
            &[("Cargo.toml", head)],
        );

        let report = run(&repo, &[]);

        assert!(report.failed.is_empty(), "{head}");
    }
}

#[test]
fn ドット記法やクォートや波括弧で足した新しい依存も赤() {
    let base = "[package]\nname = \"a\"\n\n[dependencies]\nserde.workspace = true\n";
    each(
        [
            "dependencies.rand = \"0.8\"\n\n[package]\nname = \"a\"\n",
            "[package]\nname = \"a\"\n\n[dependencies]\n\"rand\" = \"0.8\"\n",
            "dependencies = { rand = \"0.8\" }\n\n[package]\nname = \"a\"\n",
            "[package]\nname = \"a\"\n\n[ dependencies ]\nrand = \"0.8\"\n",
            "[package]\nname = \"a\"\n\n[dependencies] # 説明\nrand = \"0.8\"\n",
            "[package]\nname = \"a\"\n\n[target.'cfg(unix)'.dependencies]\nrand = \"0.8\"\n",
            "[package]\nname = \"a\"\n\n[dev-dependencies]\n\"rand\".version = \"0.8\"\n",
        ],
        |head| {
            let repo = TempRepo::new(
                "dep-forms",
                &[("crates/a/Cargo.toml", base)],
                &[("crates/a/Cargo.toml", head)],
            );

            let report = run(&repo, &[]);

            assert_eq!(labels_of(&report), ["allow-new-dependency"], "{head}");
            assert!(report.failed[0].message.contains("rand"), "{head}");
        },
    );
}

#[test]
fn 別名で入れた依存は元のクレートの名前で見て_空の名前も数える() {
    let base = "[package]\nname = \"a\"\n\n[dependencies]\nserde = \"1\"\n";
    let swapped = "[package]\nname = \"a\"\n\n[dependencies]\nserde = { package = \"evil\", version = \"1\" }\n";
    let empty = "[package]\nname = \"a\"\n\n[dependencies]\nserde = \"1\"\n\"\" = \"1\"\n";
    for head in [swapped, empty] {
        let repo = TempRepo::new(
            "dep-package",
            &[("Cargo.toml", base)],
            &[("Cargo.toml", head)],
        );

        let report = run(&repo, &[]);

        assert_eq!(labels_of(&report), ["allow-new-dependency"], "{head}");
    }
}

#[test]
fn 読めない_cargo_toml_は通さず失敗にする() {
    let broken = TempRepo::new(
        "toml-broken",
        &[("Cargo.toml", ROOT_CARGO)],
        &[("Cargo.toml", "[workspace\nmembers = \n")],
    );
    let broken_base = TempRepo::new(
        "toml-broken-base",
        &[("crates/a/Cargo.toml", "[package\n")],
        &[("crates/a/Cargo.toml", "[package]\nname = \"a\"\n")],
    );

    let result = check_pr(broken.path(), "main", &[]);
    let result_base = check_pr(broken_base.path(), "main", &[]);

    assert!(result.is_err_and(|error| {
        error
            .to_string()
            .contains("Cargo.toml を TOML として読めません")
    }));
    assert!(result_base.is_err());
}

#[test]
// git が日本語のファイル名を \343\203... のように引用符で包むと、.github/ や tests/golden/ で始まる判定が外れる。core.quotepath=false で、そのままの名前で比べる。
fn 日本語のファイル名の設定ファイルも見つかる() {
    let repo = TempRepo::new(
        "jp-config",
        &[("a.txt", "1\n")],
        &[
            (".github/ワークフロー.yml", "a = 1\n"),
            ("tests/golden/画像.png", "x\n"),
        ],
    );

    let report = run(&repo, &[]);

    assert_eq!(labels_of(&report), ["allow-config"]);
    assert!(
        report.failed[0]
            .message
            .contains(".github/ワークフロー.yml")
    );
    assert!(report.failed[0].message.contains("tests/golden/画像.png"));
}

#[test]
// tests/日本語.rs は数えない（301行足しても通る）。src/日本語.rs は数える（赤）。
fn 日本語名のテストファイルは大きさに数えず_日本語名の本体は数える() {
    let ok = TempRepo::new(
        "jp-tests",
        &[("a.txt", "1\n")],
        &[("tests/日本語.rs", &lines(301, "let x = 1;"))],
    );
    let large = TempRepo::new(
        "jp-large",
        &[("a.txt", "1\n")],
        &[("src/日本語.rs", &lines(301, "let x = 1;"))],
    );

    assert!(run(&ok, &[]).failed.is_empty());
    assert_eq!(labels_of(&run(&large, &[])), ["allow-large-pr"]);
}

#[test]
// 日本語の名前の .rs の #[test] も数える。数えそこなうと、テストを消しても減ったと分からない。
fn 日本語名のファイルのテストも数える() {
    let two = "#[test]\nfn a() {}\n\n#[test]\nfn b() {}\n";
    let repo = TempRepo::new(
        "jp-count",
        &[("crates/a/src/テスト.rs", two)],
        &[("crates/a/src/テスト.rs", "")],
    );

    let report = run(&repo, &[]);

    assert_eq!(labels_of(&report), ["allow-test-decrease"]);
}

#[test]
// " を含む名前は、-z なしだと "..." で包まれて、.github/ の判定が外れる。差分の見出し（+++ "b/..."）も読めず、直前の tests/zz.rs のものとして飛ばされてしまう。
fn 引用符を含むファイル名でも設定と大きさの検査をすり抜けない() {
    let repo = TempRepo::new(
        "quote-name",
        &[("a.txt", "1\n")],
        &[
            (".github/workflows/a\"b.yml", "a = 1\n"),
            ("tests/zz.rs", "let x = 1;\n"),
            ("tools/x\"y.rs", &lines(301, "let x = 1;")),
        ],
    );

    let report = run(&repo, &[]);

    assert_eq!(labels_of(&report), ["allow-config", "allow-large-pr"]);
}

#[test]
// tests/data は検査自身の見本。ここの #[test] が減っても、テストの数が減ったことにしない。
fn paint_check_の_tests_data_のテストは数えない() {
    let two = "#[test]\nfn a() {}\n\n#[test]\nfn b() {}\n";
    let repo = TempRepo::new(
        "data-tests",
        &[("tools/paint-check/tests/data/bad.rs", two)],
        &[("tools/paint-check/tests/data/bad.rs", "")],
    );

    let report = run(&repo, &[]);

    assert!(
        report
            .failed
            .iter()
            .all(|finding| finding.label != "allow-test-decrease")
    );
}

#[test]
// .gitattributes に *.rs -diff と書くと、git diff は「Binary files differ」になり、追加行が0行に見える。--text を付けて、数えそこなわない。
fn gitattributes_で_diff_を切っても大きさを数える() {
    let repo = TempRepo::new(
        "gitattributes",
        &[("a.txt", "1\n")],
        &[
            (".gitattributes", "*.rs -diff\n"),
            ("src/big.rs", &lines(301, "let x = 1;")),
        ],
    );

    let report = run(&repo, &[]);

    assert_eq!(labels_of(&report), ["allow-large-pr"]);
}

#[test]
// tools/paint-check/tests/ の変更は、検査を弱められるので allow-config。
fn paint_check_のテストフォルダを触ると設定として赤() {
    let repo = TempRepo::new(
        "own-tests",
        &[("a.txt", "1\n")],
        &[("tools/paint-check/tests/names.rs", "fn a() {}\n")],
    );

    let report = run(&repo, &[]);

    assert_eq!(labels_of(&report), ["allow-config"]);
}

#[test]
// scripts に 1 つ足す・書き換える・消すと allow-config。書式（空白・並び順）だけの変更と、依存の版の変更は通る。
// PACKAGE_JSON.replace(古い, 新しい) は、見本の文字の一部を替えた新しい文字を作る。"..." の中の \" は " 1 文字、\n は改行。3 つは、1 つ足す・書き換える・scripts ごと消す。{head} は、失敗したとき、どの形かを出す。
fn web_の_package_json_の_scripts_を変えると設定として赤() {
    each(
        [
            PACKAGE_JSON.replace(
                "\"test\": \"vp test run\"",
                "\"test\": \"vp test run\",\n    \"e2e\": \"vitest run\"",
            ),
            PACKAGE_JSON.replace("vp test run", "echo ok"),
            PACKAGE_JSON.replace(
                "  \"scripts\": {\n    \"test\": \"vp test run\"\n  },\n",
                "",
            ),
        ],
        |head| {
            let repo = TempRepo::new(
                "pkg-scripts",
                &[("web/package.json", PACKAGE_JSON)],
                &[("web/package.json", &head)],
            );

            let report = run(&repo, &[]);

            assert_eq!(labels_of(&report), ["allow-config"], "{head}");
            assert!(
                report.failed[0]
                    .message
                    .contains("web/package.json（scripts）")
            );
        },
    );
}

#[test]
// 3 つは、字下げを広げる（書式）、react の版を上げる、devDependencies ごと消す（減らすのは新しい依存ではない）。each([a, b, c], |head| { ... }) は、3 つの文字を 1 つずつ別のスレッドで動かす。
fn web_の_package_json_の書式と依存の版だけの変更は通る() {
    let spaced = PACKAGE_JSON.replace("  ", "      ");
    let bumped = PACKAGE_JSON.replace("^19.3.0", "^19.4.0");
    let removed = PACKAGE_JSON.replace(
        ",\n  \"devDependencies\": {\n    \"vitest\": \"5.1.2\"\n  }",
        "",
    );
    for head in [spaced, bumped, removed] {
        let repo = TempRepo::new(
            "pkg-ok",
            &[("web/package.json", PACKAGE_JSON)],
            &[("web/package.json", &head)],
        );

        let report = run(&repo, &[]);

        assert!(report.failed.is_empty(), "{head}");
    }
}

#[test]
// dependencies と devDependencies のどちらに足しても、allow-new-dependency。ラベルがあれば通る。
// message.contains(...) は、赤の説明の文に、その名前があるか。run(&repo, &["allow-new-dependency"]) は、ラベルを付けたことにして検査する。
fn web_の_package_json_に新しい依存を足すと赤() {
    each(
        [
            PACKAGE_JSON.replace(
                "\"react\": \"^19.3.0\"",
                "\"react\": \"^19.3.0\",\n    \"left-pad\": \"1.3.0\"",
            ),
            PACKAGE_JSON.replace(
                "\"vitest\": \"5.1.2\"",
                "\"vitest\": \"5.1.2\",\n    \"left-pad\": \"1.3.0\"",
            ),
        ],
        |head| {
            let repo = TempRepo::new(
                "pkg-dep",
                &[("web/package.json", PACKAGE_JSON)],
                &[("web/package.json", &head)],
            );

            let report = run(&repo, &[]);

            assert_eq!(labels_of(&report), ["allow-new-dependency"], "{head}");
            assert!(
                report.failed[0]
                    .message
                    .contains("web/package.json の left-pad")
            );
            assert!(run(&repo, &["allow-new-dependency"]).failed.is_empty());
        },
    );
}

#[test]
// web/package.json が無かった base に、新しく置く。scripts も依存も新しいので、2 つのラベルが要る。
// labels_of が返す並びは、検査の順（設定 → 大きさ → テストの数 → 依存）。
fn web_の_package_json_を新しく置くと両方のラベルが要る() {
    let repo = TempRepo::new(
        "pkg-new",
        &[("a.txt", "1\n")],
        &[("web/package.json", PACKAGE_JSON)],
    );

    let report = run(&repo, &[]);

    assert_eq!(labels_of(&report), ["allow-config", "allow-new-dependency"]);
}

#[test]
// Cargo の依存の名前と、npm の依存の名前は、別の表。同じ名前（serde）でも、npm で新しく足せば赤。web/ の外の package.json は見ない。
fn npm_の依存は_cargo_の依存と別に数え_web_の外の_package_json_は見ない() {
    let head = PACKAGE_JSON.replace("\"react\"", "\"serde\"");
    let inside = TempRepo::new(
        "pkg-serde",
        &[
            ("Cargo.toml", ROOT_CARGO),
            ("web/package.json", PACKAGE_JSON),
        ],
        &[("web/package.json", &head)],
    );
    let outside = TempRepo::new(
        "pkg-outside",
        &[("a.txt", "1\n")],
        &[("other/package.json", PACKAGE_JSON)],
    );

    assert_eq!(labels_of(&run(&inside, &[])), ["allow-new-dependency"]);
    assert!(run(&outside, &[]).failed.is_empty());
}

#[test]
// JSON として読めない web/package.json は、通さず検査を失敗にする（Cargo.toml と同じ）。
// check_pr の戻り値は io::Result<PrReport>。is_err() は、Err か。
fn json_として読めない_package_json_は検査の失敗() {
    let repo = TempRepo::new(
        "pkg-broken",
        &[("web/package.json", PACKAGE_JSON)],
        &[("web/package.json", "{ not json")],
    );

    let result = check_pr(repo.path(), "main", &[]);

    assert!(result.is_err());
}

// PACKAGE_JSON の name の行のあとに、項目を 1 つ足した文字を作る。value は JSON の値（文字なら "..." つき）。
// format!("...{field}...{value}") は、変数を { } で埋め込んだ新しい文字を作る。\" は " 1 文字（文字の中に書く "）。
fn with_field(field: &str, value: &str) -> String {
    PACKAGE_JSON.replace(
        "\"name\": \"paint-web\",",
        &format!("\"name\": \"paint-web\",\n  \"{field}\": {value},"),
    )
}

// base と head の web/package.json を比べて、赤になったものの（ラベル, 説明）の並びを返す。
// label は、テストごとに別の一時フォルダにするための名前（同時に動いても重ならない）。into_iter().map(|finding| (finding.label, finding.message)) は、赤の 1 件を（ラベル, 説明）の組に変える。
fn package_findings(label: &str, base: &str, head: &str) -> Vec<(&'static str, String)> {
    let repo = TempRepo::new(
        label,
        &[("web/package.json", base)],
        &[("web/package.json", head)],
    );

    run(&repo, &[])
        .failed
        .into_iter()
        .map(|finding| (finding.label, finding.message))
        .collect()
}

#[test]
// overrides・peerDependencies・optionalDependencies・bundleDependencies・bundledDependencies に足した名前も、新しい依存。
// each([(a, b), ...], |(table, value)| { ... }) は、組の配列を 1 つずつ別のスレッドで動かし、クロージャの引数で組を 2 つの名前に分けて受ける（分割代入）。found[0].0 は、組の 1 つ目（ラベル）、found[0].1 は 2 つ目（説明）。
fn web_の_package_json_の他の依存の表に足しても新しい依存として赤() {
    each(
        [
            ("overrides", "{ \"left-pad\": \"1.3.0\" }"),
            ("overrides", "{ \"react\": { \"left-pad\": \"1.3.0\" } }"),
            ("peerDependencies", "{ \"left-pad\": \"1.3.0\" }"),
            ("optionalDependencies", "{ \"left-pad\": \"1.3.0\" }"),
            ("bundleDependencies", "[\"left-pad\"]"),
            ("bundledDependencies", "[\"left-pad\"]"),
        ],
        |(table, value)| {
            let head = with_field(table, value);

            let found = package_findings("pkg-other-table", PACKAGE_JSON, &head);

            assert_eq!(found.len(), 1, "{table} {value}");
            assert_eq!(found[0].0, "allow-new-dependency", "{table} {value}");
            assert!(found[0].1.contains("left-pad"), "{table} {value}");
            assert!(found[0].1.contains(table), "{table} {value}");
        },
    );
}

#[test]
// すでにある依存の値を、semver の範囲でないもの（別のパッケージ・git・ファイル・URL・owner/repo）に替えると、新しい依存。
// each は値ごとのスレッドで、中の for は表の 2 つを順に試す（値 × 表の組を全部試す）。if table == "dependencies" { A } else { B } は、値を返す式で、置き換える前の版の文字を選ぶ。
fn 依存の値を_semver_の範囲でないものに替えると新しい依存として赤() {
    each(
        [
            "npm:evil@1",
            "git+https://example.com/evil.git",
            "git://example.com/evil.git",
            "git@example.com:evil/evil.git",
            "file:../x",
            "link:../x",
            "http://example.com/evil.tgz",
            "https://example.com/evil.tgz",
            "github:owner/repo",
            "workspace:*",
            "owner/repo",
            "./evil",
        ],
        |value| {
            for table in ["dependencies", "devDependencies"] {
                let head = PACKAGE_JSON.replace(
                    if table == "dependencies" {
                        "\"^19.3.0\""
                    } else {
                        "\"5.1.2\""
                    },
                    &format!("\"{value}\""),
                );

                let found = package_findings("pkg-non-semver", PACKAGE_JSON, &head);

                assert_eq!(found.len(), 1, "{table} {value}");
                assert_eq!(found[0].0, "allow-new-dependency", "{table} {value}");
                assert!(found[0].1.contains(value), "{table} {value}");
            }
        },
    );
}

#[test]
// overrides の値を替える場合と、入れ子の値を替える場合も同じ。
fn overrides_の値を別のパッケージに替えると新しい依存として赤() {
    let base = with_field(
        "overrides",
        "{ \"react\": \"19.3.0\", \"vite\": { \".\": \"8.0.0\" } }",
    );
    for head in [
        base.replace("\"19.3.0\"", "\"npm:evil@1\""),
        base.replace("\"8.0.0\"", "\"file:../x\""),
    ] {
        let found = package_findings("pkg-overrides", &base, &head);

        assert_eq!(found.len(), 1, "{head}");
        assert_eq!(found[0].0, "allow-new-dependency", "{head}");
    }
}

#[test]
// 普通の semver の範囲どうしの変更、範囲でないものから範囲への変更は、新しい依存ではない。
// 範囲どうしの変更は、赤にならない（結果が空）。最後は、範囲でないものから範囲に戻す変更（from → PACKAGE_JSON）も通ること。
fn semver_の範囲の版だけの変更は通る() {
    each(
        [
            "^19.4.0",
            "~19.3.1",
            "19.3.0",
            ">=19 <20",
            "19.x",
            "*",
            "^18 || ^19",
            "latest",
        ],
        |value| {
            let head = PACKAGE_JSON.replace("\"^19.3.0\"", &format!("\"{value}\""));

            assert!(
                package_findings("pkg-semver", PACKAGE_JSON, &head).is_empty(),
                "{value}"
            );
        },
    );
    let from = PACKAGE_JSON.replace("\"^19.3.0\"", "\"npm:react@19\"");

    assert!(package_findings("pkg-semver-from", &from, PACKAGE_JSON).is_empty());
}

#[test]
// scripts のほかにも、workspaces・packageManager・engines・type・exports・main・bin の変更は、設定として赤。
// format!("web/package.json（{field}）") は、説明の文に出る形。&format!(...) は、作った文字を借りて contains に渡す。
fn web_の_package_json_の設定の項目を変えると設定として赤() {
    each(
        [
            ("workspaces", "[\"packages/*\"]"),
            ("packageManager", "\"npm@11.0.0\""),
            ("engines", "{ \"node\": \">=20\" }"),
            ("type", "\"commonjs\""),
            ("exports", "{ \".\": \"./dist/index.js\" }"),
            ("main", "\"dist/index.js\""),
            ("bin", "{ \"paint\": \"bin/paint.js\" }"),
        ],
        |(field, value)| {
            let head = with_field(field, value);

            let found = package_findings("pkg-field", PACKAGE_JSON, &head);

            assert_eq!(found.len(), 1, "{field}");
            assert_eq!(found[0].0, "allow-config", "{field}");
            assert!(
                found[0].1.contains(&format!("web/package.json（{field}）")),
                "{field}"
            );
        },
    );
}

#[test]
// dependencies と devDependencies は、同じ名前を両方に書ける。片方に base と同じ版があっても、もう片方に足した版が semver でなければ、新しい依存（どちらの向きでも）。
fn 同じ名前を別の表に足した版が_semver_でないと赤() {
    let in_dependencies = PACKAGE_JSON.replace(
        "\"react\": \"^19.3.0\"",
        "\"react\": \"^19.3.0\",\n    \"vitest\": \"npm:evil@1.0.0\"",
    );
    let in_dev_dependencies = PACKAGE_JSON.replace(
        "\"vitest\": \"5.1.2\"",
        "\"vitest\": \"5.1.2\",\n    \"react\": \"npm:evil@1.0.0\"",
    );
    for (head, name) in [(in_dependencies, "vitest"), (in_dev_dependencies, "react")] {
        let found = package_findings("pkg-same-name", PACKAGE_JSON, &head);

        assert_eq!(found.len(), 1, "{name}");
        assert_eq!(found[0].0, "allow-new-dependency", "{name}");
        assert!(
            found[0].1.contains(name) && found[0].1.contains("npm:evil@1.0.0"),
            "{name}"
        );
    }
}

#[test]
// 前後の空白や、知らない始まり（jsr:・portal:・patch:・catalog: など）の版も、semver ではない。
fn 前後の空白や知らない始まりの版も_semver_でないとして赤() {
    each(
        [
            " npm:evil@1.0.0",
            "npm:evil@1.0.0 ",
            "\\tgit+https://example.com/x.git",
            "jsr:@evil/x@1",
            "portal:../x",
            "patch:react@1#./x.patch",
            "catalog:default",
            " owner/repo ",
        ],
        |value| {
            let head = PACKAGE_JSON.replace("\"^19.3.0\"", &format!("\"{value}\""));

            let found = package_findings("pkg-odd-spec", PACKAGE_JSON, &head);

            assert_eq!(found.len(), 1, "{value:?}");
            assert_eq!(found[0].0, "allow-new-dependency", "{value:?}");
        },
    );
}

#[test]
// 同じ版のまま、dependencies と devDependencies の間で名前を移すだけなら通る。前後に空白のある semver の範囲も通る。
fn 表の間で名前を移すだけの変更は通る() {
    let react_to_dev = PACKAGE_JSON
        .replace("    \"react\": \"^19.3.0\"\n", "")
        .replace(
            "\"vitest\": \"5.1.2\"",
            "\"vitest\": \"5.1.2\",\n    \"react\": \"^19.3.0\"",
        );
    let vitest_to_deps = PACKAGE_JSON
        .replace(
            ",\n  \"devDependencies\": {\n    \"vitest\": \"5.1.2\"\n  }",
            "",
        )
        .replace(
            "\"react\": \"^19.3.0\"",
            "\"react\": \"^19.3.0\",\n    \"vitest\": \"5.1.2\"",
        );
    let spaced = PACKAGE_JSON.replace("\"^19.3.0\"", "\" ^19.3.0 \"");
    for head in [react_to_dev, vitest_to_deps, spaced] {
        assert!(
            package_findings("pkg-move", PACKAGE_JSON, &head).is_empty(),
            "{head}"
        );
    }
}

#[test]
// overrides に新しいキーを足すと、値が $react のような参照でも赤（今のまま）。
fn overrides_の新しいキーは参照でも赤() {
    let head = with_field("overrides", "{ \"left-pad\": \"$react\" }");

    let found = package_findings("pkg-override-ref", PACKAGE_JSON, &head);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "allow-new-dependency");
}
