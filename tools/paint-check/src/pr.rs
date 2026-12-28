use crate::names::is_test_fn;
// BTreeSet は、重複しない値を、並べ替えて持つ集まり。2つの集まりの差（difference）を取れる。
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
// Command は、外のプログラム（ここでは git）を動かす。paint-check は検査ツールなので、git を呼んでよい（domain ではない）。
// use A as B は、読み込んだ名前を別の名前で呼ぶ書き方。toml の Value と同じ名前なので、serde_json の Value は Json と呼ぶ。
use serde_json::Value as Json;
use std::process::Command;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Attribute, File, ImplItemFn, Item, Meta, Token, TraitItemFn, parse_file};
use toml::{Table, Value};

// 検査の設定ファイルの名前（空白で区切る）。どの場所にあっても、この名前なら設定として数える。
const CONFIG_FILES: &str = "clippy.toml .clippy.toml rustfmt.toml .rustfmt.toml rust-toolchain.toml rust-toolchain check.sh deny.toml deps-allowed.toml";
// web/ の検査の設定（型・lint・自作の検査・Storybook・E2E の設定）の、リポジトリの一番上からの道。この道そのものが、設定として数える。
// [&str; 3] は、「文字の借り」を 3 つ並べた配列の型（長さを型に書く）。const は、実行中に変わらない値。
const WEB_CONFIG_FILES: [&str; 3] = [
    "web/vite.config.ts",
    "web/tsconfig.json",
    "web/e2e/vitest.config.ts",
];
// web/ の検査の設定のフォルダ。この下は全部、設定として数える。web/tests/violations/ は、わざと違反した見本で、消すと検査が緩むため。
const WEB_CONFIG_DIRS: [&str; 4] = [
    "web/lint/",
    "web/checks/",
    "web/.storybook/",
    "web/tests/violations/",
];
// &str は、文字の借り（直接書いた文字は、プログラムの最後まで生きる）。
// web/package.json の道。scripts の変更は設定、dependencies と devDependencies の増加は新しい依存として見る。
const WEB_PACKAGE_JSON: &str = "web/package.json";
// web/package.json で、変えると設定として数える項目（scripts のほか、動かし方や入口を決めるもの）。
// [&str; 8] は、文字の借りを 8 つ並べた配列の型。
const PACKAGE_CONFIG_FIELDS: [&str; 8] = [
    "scripts",
    "workspaces",
    "packageManager",
    "engines",
    "type",
    "exports",
    "main",
    "bin",
];
// web/package.json で、パッケージの名前を書く項目（dependencies と devDependencies は、名前だけで出す）。値の表は peer・optional・overrides、名前の並びは bundle の 2 つの綴り。
const PACKAGE_DEPENDENCY_TABLES: [&str; 3] =
    ["peerDependencies", "optionalDependencies", "overrides"];
const PACKAGE_BUNDLE_LISTS: [&str; 2] = ["bundleDependencies", "bundledDependencies"];
// web/tests/ のうち、検査そのもの（見本の読み込み・自作の検査・check.sh の段）を確かめるテストと、その道具（tree.ts）も設定。弱めると検査が緩むため。ふつうのテスト（zoom.test.ts など）は設定ではない。
const WEB_CHECK_TESTS: [&str; 5] = [
    "web/tests/lint-violations.test.ts",
    "web/tests/checks.test.ts",
    "web/tests/order.test.ts",
    "web/tests/pipeline.test.ts",
    "web/tests/tree.ts",
];
// PR の追加行の上限。ハーネス設計の「PR 300行」。
// 検査を緩められる Cargo.toml の表の名前。lints は lint の強さ、patch と replace は依存の差し替え、profile はビルドの設定。workspace.lints は別に見る。
const GUARDED_TABLES: [&str; 4] = ["lints", "patch", "replace", "profile"];
// 依存の名前が並ぶ表の名前。[target.条件.dependencies] と [workspace.dependencies] の中にも、同じ名前で出てくる。
const DEPENDENCY_TABLES: [&str; 5] = [
    "dependencies",
    "dev-dependencies",
    "build-dependencies",
    "dev_dependencies",
    "build_dependencies",
];
const MAX_ADDED_LINES: usize = 300;
// // で始まる行をコメントとして数えないファイルの拡張子。ほかのファイルは # で始まる行をコメントとする。
const SLASH_COMMENT_EXTENSIONS: [&str; 5] = [".rs", ".ts", ".tsx", ".mts", ".cts"];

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
            .run(&["ls-tree", "--full-tree", "--name-only", rev, "--", path])?
            .is_empty()
        {
            return Ok(String::new());
        }

        self.run(&["show", &format!("{rev}:{path}")])
    }

    // ある commit にあるファイルの一覧（ls-tree）。
    fn files(&self, rev: &str) -> io::Result<Vec<String>> {
        let listed = self.run(&["ls-tree", "--full-tree", "-r", "--name-only", "-z", rev])?;

        Ok(split_nul(&listed))
    }

    // base...HEAD の差分。option は --name-only（ファイル名だけ）か -U0（前後の行なしの差分）。base...HEAD は、2つの共通の祖先から HEAD までの変更だけを見る。
    // 引数は options（並び）になった。--name-only は -z（NUL 区切り）と組にして渡し、日本語や " を含む名前も、引用符で包まずにそのまま受け取る。
    // --text は、.gitattributes で -diff や binary にされたファイルも、文字として差分に出す（出さないと「Binary files differ」になり、追加行が0行に見える）。--no-ext-diff は、外の差分コマンドを使わない。
    // &[&str] は、文字の借りの並びの借り。vec!["diff"] は、後ろに足せる Vec。extend は、別の並びの中身を後ろに足す。
    fn diff(&self, options: &[&str]) -> io::Result<String> {
        let range = format!("{}...HEAD", self.base);
        // &range は String を &str として借りる。args の要素の型は &str なので、そろえている。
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

// #[cfg(test)] が付いた項目の行の範囲を集める。テストの時だけ組み込まれるので、本体の行には数えない。
#[derive(Default)]
struct TestRanges {
    ranges: Vec<(usize, usize)>,
}

impl TestRanges {
    // 属性が cfg(test) なら、項目の最初の行から最後の行までを足す。
    fn add(&mut self, attrs: &[Attribute], span: proc_macro2::Span) {
        if is_cfg_test(attrs) {
            self.ranges.push((span.start().line, span.end().line));
        }
    }
}

impl<'ast> Visit<'ast> for TestRanges {
    // ファイルの先頭の #![cfg(test)] は、ファイル全体がテスト。
    fn visit_file(&mut self, node: &'ast File) {
        if is_cfg_test(&node.attrs) {
            self.ranges.push((1, usize::MAX));
        }
        visit::visit_file(self, node);
    }

    // mod・fn・use・impl など、項目すべて。関数の中の項目も、たどって来る。
    fn visit_item(&mut self, node: &'ast Item) {
        self.add(item_attrs(node), node.span());
        visit::visit_item(self, node);
    }

    // impl の中のメソッド。
    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.add(&node.attrs, node.span());
        visit::visit_impl_item_fn(self, node);
    }

    // トレイトの中のメソッド。
    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        self.add(&node.attrs, node.span());
        visit::visit_trait_item_fn(self, node);
    }
}

// 項目の属性。Item は種類ごとに属性の置き場所が違うので、種類ごとに取り出す。読めない種類（Verbatim など）は空。
fn item_attrs(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(node) => &node.attrs,
        Item::Enum(node) => &node.attrs,
        Item::ExternCrate(node) => &node.attrs,
        Item::Fn(node) => &node.attrs,
        Item::ForeignMod(node) => &node.attrs,
        Item::Impl(node) => &node.attrs,
        Item::Macro(node) => &node.attrs,
        Item::Mod(node) => &node.attrs,
        Item::Static(node) => &node.attrs,
        Item::Struct(node) => &node.attrs,
        Item::Trait(node) => &node.attrs,
        Item::TraitAlias(node) => &node.attrs,
        Item::Type(node) => &node.attrs,
        Item::Union(node) => &node.attrs,
        Item::Use(node) => &node.attrs,
        Item::Verbatim(_) | _ => &[],
    }
}

// 属性の中に、test のときだけ真になる #[cfg(...)] があるか。
fn is_cfg_test(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr
                .parse_args::<Meta>()
                .is_ok_and(|cond| is_test_cond(&cond))
    })
}

// cfg の条件が、test のときだけ真か。test そのものと、all(...) の中に test があるもの（all(test, feature = "x") など）が当てはまる。
// not(test) と any(test, ...) は、test でなくても真になるので、当てはまらない。
fn is_test_cond(cond: &Meta) -> bool {
    match cond {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) if list.path.is_ident("all") => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .is_ok_and(|inner| inner.iter().any(is_test_cond)),
        Meta::List(_) | Meta::NameValue(_) => false,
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
    // (比べた結果, 説明の言葉) の組をまとめて受け取る。continue は、比べない種類のファイルを飛ばして次へ進む。
    for path in changed {
        let (touched, note) = if is_cargo_toml(path) {
            (
                guarded_part(&manifest(git, &git.base, path)?)
                    != guarded_part(&manifest(git, "HEAD", path)?),
                "[lints]・[patch]・[replace]・[profile]".to_string(),
            )
        } else if path == WEB_PACKAGE_JSON {
            let fields = package_config_changes(git)?;
            (!fields.is_empty(), fields.join("、"))
        } else if path == "acceptance.json" {
            (
                criteria_lines(&git.show(&git.base, path)?)
                    != criteria_lines(&git.show("HEAD", path)?),
                "passes 以外".to_string(),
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
    let added = count_added(git, &git.diff(&["-U0"])?);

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

// 新しい依存を足していないか。Cargo.toml と web/package.json が変わっていなければ、調べずに None。
// difference は、after にあって before に無い名前。Cargo の依存の名前と npm の依存の名前は別の表で数える（同じ名前でも別のもの）。
fn dependency_finding(git: &Git, changed: &[String]) -> io::Result<Option<Finding>> {
    // Vec<String> は、文字の並び。added.extend(...) は、別の並びの要素を後ろに全部足す。.cloned() は、借りている要素を複製して持ち主のある値にする。
    let mut added: Vec<String> = Vec::new();

    if changed.iter().any(|path| is_cargo_toml(path)) {
        let before = dependency_names(git, &git.base)?;
        let after = dependency_names(git, "HEAD")?;
        added.extend(after.difference(&before).cloned());
    }
    if changed.iter().any(|path| path == WEB_PACKAGE_JSON) {
        // ? は、失敗（JSON として読めない、git が失敗）ならここで関数を終えて、その Err を返す。
        added.extend(npm_added(git)?);
    }

    Ok((!added.is_empty()).then(|| Finding {
        message: format!("新しい依存を足しています: {}", added.join("、")),
        label: "allow-new-dependency",
    }))
}

// web/package.json で、設定として数える項目（PACKAGE_CONFIG_FIELDS）のうち、base と HEAD で中身が違うもの。
// into_iter() は、配列の要素を 1 つずつ（持ち主ごと）取り出す。filter(|field| ...) は、条件が真のものだけ残す。before.get(field) は JSON の項目（無ければ None）で、!= は中身の比べ（書式や並び順は、読んだ時点でそろう）。collect() で Vec にまとめる。
fn package_config_changes(git: &Git) -> io::Result<Vec<&'static str>> {
    let before = package_json(git, &git.base)?;
    let after = package_json(git, "HEAD")?;

    Ok(PACKAGE_CONFIG_FIELDS
        .into_iter()
        .filter(|field| before.get(field) != after.get(field))
        .collect())
}

// web/package.json に、新しい依存が増えたか。増えたものを「web/package.json の 名前」の形で返す。新しい依存は、base に無かった名前（dependencies・devDependencies・peerDependencies・optionalDependencies・overrides・bundleDependencies）と、すでにある名前に増えた版のうち、semver の範囲でないもの（別のパッケージ・git・ファイル・URL など）。同じ名前を dependencies と devDependencies の両方に書けるので、名前ごとに版を全部持って比べる（表の間で、同じ版のまま名前を移すだけなら、版の集まりは変わらない）。
fn npm_added(git: &Git) -> io::Result<Vec<String>> {
    let before = npm_entries(&package_json(git, &git.base)?);
    let after = npm_entries(&package_json(git, "HEAD")?);

    Ok(after
        .iter()
        .filter_map(|(name, specs)| {
            // let Some(old) = 式 else { ... } は、Some のときだけ中身を old に取り出し、None（base に無い名前）なら else の中で抜ける（let-else）。return Some(...) は、このクロージャの結果が「新しい依存」。
            let Some(old) = before.get(name) else {
                return Some(format!("{WEB_PACKAGE_JSON} の {name}"));
            };
            // specs.difference(old) は、増えた版（HEAD にあって base に無い版）。.map(String::as_str) は、文字を借りに変える。.filter(|spec| !is_semver_range(spec)) は、semver の範囲でないものだけ残す。
            let odd: Vec<&str> = specs
                .difference(old)
                .map(String::as_str)
                .filter(|spec| !is_semver_range(spec))
                .collect();

            // (条件).then(|| 値) は、条件が真のときだけ Some(値)。odd.join("、") は、文字を「、」でつなぐ。
            (!odd.is_empty()).then(|| format!("{WEB_PACKAGE_JSON} の {name}（{}）", odd.join("、")))
        })
        .collect())
}

// 版の書き方が、semver の範囲（^1.2.3、~1.2、>=1 <2、*、latest など）か。前後の空白は取り除いて見る。semver の範囲には : も / も出てこないので、どちらかを含めば、別のパッケージ・git・ファイル・URL・owner/repo など（npm:・jsr:・portal:・patch:・catalog:・git+・file:・http: など、知らない始まりも）で、範囲ではない。
fn is_semver_range(spec: &str) -> bool {
    // trim() は、前後の空白（タブや改行も）を除いた借り。contains(':') は、その文字を含むか。
    let trimmed = spec.trim();

    !trimmed.contains(':') && !trimmed.contains('/')
}

// package.json（JSON の値）の依存の表を、（表示する名前, 版の書き方の集まり）の表にする。dependencies と devDependencies は名前だけ、ほかは「表の名前 の 名前」。bundle の並びは、版が無いので空の文字。
// （修正）値は、版の書き方の BTreeSet（同じ名前の版を全部持つ。dependencies と devDependencies の同じ名前が、あとの表で上書きされない）。BTreeMap<キー, 値> は、キーの順に並ぶ表。&mut entries は、書き換えてよい借り方で、関数に渡す。.and_then(Json::as_array) は、配列（[ ]）ならそれを借りる。.into_iter().flatten() は、Option（Some なら 1 つ、None なら 0 個）を並びとして扱う。
fn npm_entries(package: &Json) -> BTreeMap<String, BTreeSet<String>> {
    let mut entries = BTreeMap::new();

    for table in ["dependencies", "devDependencies"] {
        add_entries(&mut entries, "", "", package.get(table));
    }
    for table in PACKAGE_DEPENDENCY_TABLES {
        add_entries(&mut entries, table, "", package.get(table));
    }
    for list in PACKAGE_BUNDLE_LISTS {
        let names = package
            .get(list)
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter_map(Json::as_str);
        for name in names {
            // entries.entry(キー).or_default().insert(値) は、キーの項目（無ければ空の集まりを作って）に、値を足す。同じ値を 2 回足しても 1 つ。
            entries
                .entry(entry_name(list, name))
                .or_default()
                .insert(String::new());
        }
    }

    entries
}

// 表（JSON のオブジェクト）の項目を、entries に足す。値が入れ子のオブジェクト（overrides の入れ子）なら、「親 > 子」の名前で、中も足す（子の名前が . なら、親の名前のまま）。
// &mut BTreeMap は、書き換えてよい借り方。value.and_then(Json::as_object).into_iter().flatten() は、オブジェクトなら（キー, 値）の組を 1 つずつ。if ... { } else { } は、値を返す式で、name に入れる。spec.is_object() は、入れ子のオブジェクトか（自分を呼んで、中も足す。再帰）。as_str().map_or_else(|| 文字にする, str::to_string) は、文字ならそのまま、そうでなければ JSON の書き方の文字にする。
fn add_entries(
    entries: &mut BTreeMap<String, BTreeSet<String>>,
    table: &str,
    parent: &str,
    value: Option<&Json>,
) {
    for (key, spec) in value.and_then(Json::as_object).into_iter().flatten() {
        let name = if parent.is_empty() || key == "." {
            if parent.is_empty() {
                key.clone()
            } else {
                parent.to_string()
            }
        } else {
            format!("{parent} > {key}")
        };

        if spec.is_object() {
            add_entries(entries, table, &name, Some(spec));
        } else {
            let text = spec
                .as_str()
                .map_or_else(|| spec.to_string(), str::to_string);
            entries
                .entry(entry_name(table, &name))
                .or_default()
                .insert(text);
        }
    }
}

// 表示する名前。表の名前が空（dependencies と devDependencies）なら名前だけ。
// format!("{table} の {name}") は、2 つの変数を埋め込んだ新しい文字を作る。
fn entry_name(table: &str, name: &str) -> String {
    if table.is_empty() {
        name.to_string()
    } else {
        format!("{table} の {name}")
    }
}

// ある commit の web/package.json を JSON の値に読む。ファイルが無ければ null（何も無い）。JSON として読めなければ、通さず Err にする（manifest と同じ）。
fn package_json(git: &Git, rev: &str) -> io::Result<Json> {
    let text = git.show(rev, WEB_PACKAGE_JSON)?;

    // trim() は前後の空白を除く。is_empty() が真なら、ファイルが無い（git.show が空の文字を返す）ので、Json::Null（JSON の null）を返す。Null には get しても何も無い（None）ので、依存も scripts も空として比べられる。
    if text.trim().is_empty() {
        return Ok(Json::Null);
    }

    // serde_json::from_str は、文字を JSON の値に読む（失敗したら Err）。map_err で、読めなかった道（どの commit のどのファイルか）つきの io::Error に変える（manifest と同じ形）。
    serde_json::from_str(&text).map_err(|error| {
        io::Error::other(format!(
            "{rev} の {WEB_PACKAGE_JSON} を JSON として読めません: {error}"
        ))
    })
}

// git が NUL（\0）で区切って出したファイル名の並びを、1つずつの文字にする。-z を付けると、" や日本語を含む名前も引用符で包まれず、そのまま来る。
fn split_nul(text: &str) -> Vec<String> {
    // '\0' は NUL（文字コード 0 の文字）。split で区切り、filter で空の文字（末尾の NUL の後ろ）を除く。
    text.split('\0')
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect()
}

// このパスが、検査の設定ファイルか。rsplit('/').next() は、最後の / の後ろ（ファイル名）。
fn is_config_path(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);

    CONFIG_FILES.split(' ').any(|file| file == name)
        // contains(&path) は、配列の中に path と同じ文字があるか。path は &str なので、&path は「&str の借り」で、配列の要素の型（&str）と比べられる。
        || WEB_CONFIG_FILES.contains(&path)
        // iter().any(|dir| ...) は、フォルダの名前を 1 つずつ見て、1 つでも条件（path がその名前で始まる）に合えば true。|dir| ... は、その場で書く関数（クロージャ）。
        || WEB_CONFIG_DIRS.iter().any(|dir| path.starts_with(dir))
        // == は、文字の中身が同じか。
        || WEB_CHECK_TESTS.contains(&path)
        || path.starts_with(".github/")
        || path.starts_with("tests/golden/")
        || path.contains("/tests/golden/")
        || path.starts_with("tools/paint-check/src/")
        || path == "tools/paint-check/Cargo.toml"
        // 自作の検査のテスト（tools/paint-check/tests/）も設定として扱う。テストを消す・弱めると、検査が緩むため。
        || path.starts_with("tools/paint-check/tests/")
        || path.ends_with(".cargo/config.toml")
        || path.ends_with(".cargo/config")
}

// ファイル名が Cargo.toml か。
fn is_cargo_toml(path: &str) -> bool {
    path.rsplit('/').next() == Some("Cargo.toml")
}

// ある commit の Cargo.toml を表（toml::Table）に読む。ファイルが無ければ空の表。TOML として読めなければ、通さず Err にする。
fn manifest(git: &Git, rev: &str, path: &str) -> io::Result<Table> {
    let text = git.show(rev, path)?;

    // parse::<Table>() は、文字を TOML の表に読む（::<型> は、読む先の型を決める書き方）。
    // map_err は、Err のときだけ中のエラーを別のものに変える（Ok はそのまま）。ここでは、どのファイルかが分かる文にしている。
    text.parse::<Table>().map_err(|error| {
        io::Error::other(format!("{rev} の {path} を TOML として読めません: {error}"))
    })
}

// Cargo.toml の、検査を緩められる表だけを取り出す。書き方（空白・コメント・ドット記法・{ } の書き方）は、読んだ時点でそろうので、中身だけが比べられる。
fn guarded_part(manifest: &Table) -> Table {
    // Table は、名前と値の組を持つ表（TOML の [表] や { } に当たる）。get(名前) は、その名前の値があれば Some。
    // clone() は、借りている値を複製して、持ち主のある値にする（表に入れるため）。
    let mut part = Table::new();

    for name in GUARDED_TABLES {
        if let Some(value) = manifest.get(name) {
            part.insert(name.to_string(), value.clone());
        }
    }
    // Value は、TOML の1つの値（表・文字・真偽など）。as_table() は、表ならそれを借りて Some、そうでなければ None。
    // and_then は、Some のときだけ次の処理をつなぐ（None ならそのまま None）。workspace.lints は、workspace の表の中の lints。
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

// -U0 の差分から、数える対象の追加行を数える。+++ b/パス の行でファイル名を覚え、@@ の行で行番号を覚え、+ で始まる行を数える。
fn count_added(git: &Git, diff: &str) -> usize {
    let mut path = "";
    let mut inline_tests = Vec::new();
    let mut in_hunk = false;
    let mut number = 0;
    let mut added = 0;

    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            in_hunk = false;
        } else if line.starts_with("@@") {
            in_hunk = true;
            number = hunk_start(line);
        } else if in_hunk {
            if let Some(text) = line.strip_prefix('+') {
                let inline = inline_tests
                    .iter()
                    .any(|&(first, last)| (first..=last).contains(&number));

                if is_counted(path, text) && !inline {
                    added += 1;
                }
                number += 1;
            }
        } else if let Some(name) = line.strip_prefix("+++ b/") {
            path = name;
            inline_tests = inline_test_ranges(git, name);
        // " や制御文字を含む名前は、git が "b/..." の形で引用符に包む。読み解かず、パス不明（空）にして、追加行をすべて数える（見逃さない側に倒す）。
        } else if line.starts_with("+++ \"") {
            path = "";
            inline_tests = Vec::new();
        }
    }

    added
}

// @@ -古い,行数 +新しい,行数 @@ の、新しい側の最初の行番号。読めなければ 0。
fn hunk_start(header: &str) -> usize {
    header
        .split(' ')
        .nth(2)
        .and_then(|range| range.strip_prefix('+'))
        .and_then(|range| range.split(',').next())
        .and_then(|first| first.parse().ok())
        .unwrap_or(0)
}

// HEAD の .rs の中で、#[cfg(test)] が付いた項目の行の範囲（最初の行, 最後の行）。.rs でなければ、git で読めなければ、構文として読めなければ、空（すべて数える側に倒す。検査は止めない）。
fn inline_test_ranges(git: &Git, path: &str) -> Vec<(usize, usize)> {
    if !path.ends_with(".rs") {
        return Vec::new();
    }
    let mut finder = TestRanges::default();

    if let Ok(text) = git.show("HEAD", path)
        && let Ok(syntax) = parse_file(&text)
    {
        finder.visit_file(&syntax);
    }

    finder.ranges
}

// 数える行か。tests/ と docs/・Cargo.lock・.md・.json のファイルは数えない。空行と、コメントだけの行（.rs と TypeScript（.ts .tsx .mts .cts）は //、ほかは #）も数えない。
// #[cfg(test)] が付いた項目の中の行は、count_added が先に外す（ここでは見ない）。#[test] だけが付いた関数は、本体と見分けられないので数える。
fn is_counted(path: &str, text: &str) -> bool {
    let trimmed = text.trim();
    let comment = if SLASH_COMMENT_EXTENSIONS
        .iter()
        .any(|extension| path.ends_with(extension))
    {
        "//"
    } else {
        "#"
    };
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

// 表になった Cargo.toml から、依存の名前を取り出す。見る表は、トップの dependencies など、[workspace.dependencies]、[target.条件.dependencies]。
// 名前は、表のキー。別の名前で入れた依存（x = { package = "serde" }）は、元のクレートの名前（package）も足す。空の名前も、そのまま数える。
fn names_in(manifest: &Table) -> Vec<String> {
    // scopes は、依存の表を探す場所の並び（トップ、workspace、target.条件）。
    // extend には Option も渡せる（Some なら1つ、None なら何も足さない）。flat_map は、1つずつ並びに変えて、全部を1本につなぐ。filter_map は、Some のものだけ残す。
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
            // deps は Option。into_iter().flatten() で、Some なら表の中身（キーと値の組）を1つずつ、None なら何もしない。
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
