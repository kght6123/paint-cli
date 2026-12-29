// cargo metadata の出力（JSON）を読むために serde_json を使う。Value は「どんな形の JSON でも入る型」。
// この検査は、依存の向きと外部クレートを、ルートの deps-allowed.toml（許可表）と比べる。ハーネス設計 §1。
use serde_json::Value;
// BTreeMap は、キーで並べた対応表。BTreeSet は、重複しない値を並べた集まり。difference で「こちらにあって、あちらに無いもの」を取れる。
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
// Command は、外のプログラム（ここでは cargo）を動かす。
use std::process::Command;

// 許可表の1つのクレート分。internal は使ってよい自作クレート、external は使ってよい外部クレート。
struct Allowed {
    internal: BTreeSet<String>,
    external: BTreeSet<String>,
}

// 実際の1つのクレート。名前と、Cargo.toml に書いてある依存を、自作と外部に分けたもの。
#[derive(Debug, PartialEq)]
// 違反の種類。文字の説明ではなく enum（いくつかの形のどれか）で持つので、テストは形で数えられる。
// derive(Debug, PartialEq) は、{:?} で出せる／== で比べられる、にする。
// Unlisted は許可表に無いクレート、Direction は許されていない自作クレートへの依存（from → to）、External は表に無い外部クレート。
enum Violation {
    Unlisted { member: String },
    Direction { from: String, to: String },
    External { member: String, dep: String },
}

struct Member {
    name: String,
    internal: BTreeSet<String>,
    external: BTreeSet<String>,
}

// 作り捨ての作業場所（ワークスペース）。クレート low と high があり、high は low を使う（正しい向き）。low の逆向きの使い方は、呼ぶ側が決める。Drop で消す。
// struct Pair(PathBuf) は、PathBuf を 1 つだけ持つ構造体（タプル構造体）。中身は self.0 で取り出す。
struct Pair(PathBuf);

impl Pair {
    // low_dependencies は low の Cargo.toml の [dependencies] に足す行、low_source は low の lib.rs の中身。
    fn new(label: &str, low_dependencies: &str, low_source: &str) -> Self {
        // 一時フォルダの下に、ラベルとプロセス番号を付けた名前の場所を決める（ほかのテストと重ならない）。いまある場所は、先に消す。
        let root =
            std::env::temp_dir().join(format!("paint-check-deps-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // manifest は、Cargo.toml の文字を作るクレート名と [dependencies] の行を受け取るクロージャ。format! の {name} は、変数を埋め込む。\" は、文字の中の " 、\n は改行。
        let manifest = |name: &str, dependencies: &str| {
            format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n{dependencies}"
            )
        };
        // (道, 中身) の組を並べて、順にファイルにする。5 つの組の型をそろえるため、中身は全部 String にしている（to_string()）。
        for (path, text) in [
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"low\", \"high\"]\nresolver = \"3\"\n".to_string(),
            ),
            ("low/Cargo.toml", manifest("low", low_dependencies)),
            ("low/src/lib.rs", low_source.to_string()),
            (
                "high/Cargo.toml",
                manifest("high", "low = { path = \"../low\" }\n"),
            ),
            (
                "high/src/lib.rs",
                "pub fn up() -> u32 {\n    low::base() + 1\n}\n".to_string(),
            ),
        ] {
            // join は道をつなぐ。parent() は 1 つ上のフォルダ（Option）。unwrap_or(&root) は、無ければ root。create_dir_all は、途中のフォルダも作る。
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap_or(&root))
                .unwrap_or_else(|error| panic!("作れません: {error}"));
            fs::write(&file, text).unwrap_or_else(|error| panic!("書けません: {error}"));
        }

        // Self(値) は、タプル構造体 Pair を作る（Self は、いま実装している型 Pair）。
        Self(root)
    }

    // cargo を、この作業場所で動かす。--offline は、通信しない（外のクレートが無いので要らない）。target は作業場所の中に置いて、本物の target を汚さない。
    // 戻り値の std::process::Output は、終了の状態（status）・標準出力（stdout）・標準エラー（stderr）をまとめた型。
    fn cargo(&self, subcommand: &[&str]) -> std::process::Output {
        // env!("CARGO") は、いま動いている cargo の場所（上の members と同じ）。args は複数の引数、arg は 1 つ。env は、動かす先だけの環境変数。
        Command::new(env!("CARGO"))
            .args(subcommand)
            .arg("--offline")
            .current_dir(&self.0)
            .env("CARGO_TARGET_DIR", self.0.join("target"))
            .output()
            .unwrap_or_else(|error| panic!("cargo を動かせません: {error}"))
    }
}

// Drop は、変数が使われなくなるときに自動で動く後片付け（names.rs・guards.rs の TempDir と同じ）。テストが落ちても、作業場所を消す。
impl Drop for Pair {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// cargo metadata --no-deps を動かして、ワークスペースの全クレートと、その依存を読む。--no-deps は、依存の依存まで広げない指定。
// env!("CARGO") は、いま動いている cargo の場所。テストの補助なので、失敗は unwrap_or_else の中の panic! で止める（expect は clippy が禁止している）。
// partition は、条件に合うものと合わないものに分ける。ここでは、ワークスペースの中のクレートかどうか。
fn members() -> Vec<Member> {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap_or_else(|error| panic!("cargo metadata を動かせません: {error}"));
    // 終了コードが 0 でなければ、cargo の stderr を付けて止める（失敗を空の結果と取り違えない）。
    assert!(
        output.status.success(),
        "cargo metadata が失敗しました: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("cargo metadata の出力を読めません: {error}"));
    let packages = json["packages"].as_array().cloned().unwrap_or_default();
    let own: BTreeSet<String> = packages
        .iter()
        .filter_map(|package| package["name"].as_str().map(str::to_string))
        .collect();

    packages
        .iter()
        .map(|package| {
            let name = package["name"].as_str().unwrap_or_default().to_string();
            let deps: BTreeSet<String> = package["dependencies"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|dep| dep["name"].as_str().map(str::to_string))
                .collect();
            let (internal, external) = deps.into_iter().partition(|dep| own.contains(dep));

            Member {
                name,
                internal,
                external,
            }
        })
        .collect()
}

// deps-allowed.toml を読む。toml のクレートを足さないために、[名前] の見出しと、キー = ["a", "b"] の1行だけの形に限って読む。
// 読めない行は panic! で止める（許可表の書き間違いを見逃さない）。
// （注: paint-check は pr 検査のために toml クレートを使うようになったので、ここも toml で読み直せる。いまは、1行の形だけを厳密に確かめる読み方のままにしている。）
fn table() -> BTreeMap<String, Allowed> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deps-allowed.toml");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("許可表を読めません: {error}"));

    parse_table(&text)
}

// 許可表の文字を読む本体。table() はファイルを読んでここへ渡す。文字で渡せるので、書き間違いの例をテストできる。
// 値は [ ] で囲まれた1行の形だけ。行末コメントや囲みの無い値は、assert! で止める（以前は、末尾の ] を削る処理が合わず、おかしな名前が混ざっても気づけなかった）。
fn parse_table(text: &str) -> BTreeMap<String, Allowed> {
    let mut table = BTreeMap::new();
    let mut current = String::new();
    let mut seen = BTreeSet::new();

    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            current = name.to_string();
            let empty = Allowed {
                internal: BTreeSet::new(),
                external: BTreeSet::new(),
            };
            // insert は、すでに同じ見出しがあれば古い値を返す。None でなければ見出しの重複。
            assert!(
                table.insert(current.clone(), empty).is_none(),
                "見出しが重複しています: {name}"
            );
        } else if let Some((key, list)) = line.split_once('=') {
            // trim は、前後の空白を取る。starts_with / ends_with は、文字の先頭・末尾を調べる。assert! の後ろの文は、失敗したときの説明（{line} で、その行を埋める）。
            let list = list.trim();
            assert!(
                list.starts_with('[') && list.ends_with(']'),
                "値が [ ... ] の形ではありません（行末コメントは書けません）: {line}"
            );
            let items = list
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|item| item.trim().trim_matches('"').to_string())
                .filter(|item| !item.is_empty())
                .collect();
            let entry = table
                .get_mut(&current)
                .unwrap_or_else(|| panic!("見出しの前の行: {line}"));
            // 見出しの中で、同じキー（internal / external）を2回書くのも、書き間違いとして止める。
            // seen は、(見出し, キー) の組を覚えて、同じ組が2回出たら止める。
            assert!(
                seen.insert((current.clone(), key.trim().to_string())),
                "キーが重複しています: [{current}] {}",
                key.trim()
            );
            match key.trim() {
                "internal" => entry.internal = items,
                "external" => entry.external = items,
                other => panic!("知らないキー: {other}"),
            }
        } else {
            panic!("読めない行: {line}");
        }
    }

    table
}

// 実際のクレートを許可表と比べて、違反を説明の文で返す。表に無いクレート、許されていない自作クレートへの依存、表に無い外部クレートを見つける。
// let Some(..) = .. else { .. } は、Some でなければ else の中に入る。continue は次の繰り返しへ進む。
fn violations(members: &[Member], table: &BTreeMap<String, Allowed>) -> Vec<Violation> {
    let mut found = Vec::new();

    for member in members {
        let Some(allowed) = table.get(&member.name) else {
            found.push(Violation::Unlisted {
                member: member.name.clone(),
            });
            continue;
        };
        for dep in member.internal.difference(&allowed.internal) {
            found.push(Violation::Direction {
                from: member.name.clone(),
                to: dep.clone(),
            });
        }
        for dep in member.external.difference(&allowed.external) {
            found.push(Violation::External {
                member: member.name.clone(),
                dep: dep.clone(),
            });
        }
    }

    found
}

// 許可表の自作クレート間の辺を、(from, to) の組の集まりにする。flat_map は、各クレートの許可先を1つの並びにつなぐ。move は、from を closure の中へ持ち込む。
fn edges(table: &BTreeMap<String, Allowed>) -> BTreeSet<(String, String)> {
    table
        .iter()
        .flat_map(|(from, allowed)| {
            allowed
                .internal
                .iter()
                .map(move |to| (from.clone(), to.clone()))
        })
        .collect()
}

fn member(name: &str, internal: &[&str], external: &[&str]) -> Member {
    let set = |names: &[&str]| names.iter().map(ToString::to_string).collect();

    Member {
        name: name.to_string(),
        internal: set(internal),
        external: set(external),
    }
}

#[test]
// cli→domain や web→infra のような、許可表に無い向きがあれば赤。
fn 自作クレートの依存は許可表の向きだけ() {
    let found = violations(&members(), &table());
    let directions: Vec<&Violation> = found
        .iter()
        .filter(|violation| matches!(violation, Violation::Direction { .. }))
        .collect();

    assert!(directions.is_empty(), "{directions:#?}");
}

#[test]
// 新しい外部クレートを足したら、先に許可表（deps-allowed.toml）へ足す。表の変更は pr 検査で allow-config のラベルが要る。
fn 外部クレートは許可表に載っているものだけ() {
    let found = violations(&members(), &table());
    let external: Vec<&Violation> = found
        .iter()
        .filter(|violation| matches!(violation, Violation::External { .. }))
        .collect();

    assert!(external.is_empty(), "{external:#?}");
}

#[test]
// paint-domain は計算だけにする。今は外部クレートなし。ファイルや通信に触れるものを入れたら赤。
fn paint_domain_の外部依存は許可表にあるものだけ() {
    let all = members();
    let domain: Vec<Member> = all
        .into_iter()
        .filter(|member| member.name == "paint-domain")
        .collect();

    let found = violations(&domain, &table());

    assert_eq!(domain.len(), 1);
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
// クレートを足したり消したりしたのに、表が古いままなら赤。
fn 許可表と実際のクレートの一覧が一致する() {
    let actual: BTreeSet<String> = members().into_iter().map(|member| member.name).collect();
    let listed: BTreeSet<String> = table().into_keys().collect();

    assert_eq!(actual, listed);
}

// 決めた自作クレート間の辺（ハーネス設計 §1 の図）。(依存する側, される側) の組。
// 戻り値の BTreeSet<(String, String)> は、重複しない (文字, 文字) の組の集まり。並びが決まっているので、assert_eq! で全体を比べられる。
fn decided_edges() -> BTreeSet<(String, String)> {
    // [ (..), (..) ] は、組の配列。この配列を、下の .iter().map().collect() で集まりに変える。
    [
        ("paint-cli", "paint-infra"),
        ("paint-cli", "paint-usecase"),
        ("paint-cli", "paint-web"),
        ("paint-web", "paint-usecase"),
        ("paint-infra", "paint-usecase"),
        ("paint-usecase", "paint-domain"),
    ]
    // iter() で 1 組ずつ見て、|(from, to)| で組を 2 つの変数に分け、to_string() で借りた文字から持ち主のいる文字（String）を作る。collect() は、結果を戻り値の型（BTreeSet）に集める。
    .iter()
    .map(|(from, to)| (from.to_string(), to.to_string()))
    .collect()
}

#[test]
// 許可された辺は、この6つだけ。cli→{infra, usecase, web}、web→usecase、infra→usecase、usecase→domain。
// domain は何にも依存しない（辺が無い）。表に辺を足しても消しても赤になる。外部クレートは別のテスト。
fn 許可表の自作クレート間の辺は決めた全体と完全に一致する() {
    // 許可表（deps-allowed.toml）から作った辺と、決めた辺を、集まりごと比べる。1 つでも多くても少なくても落ちる。
    assert_eq!(edges(&table()), decided_edges());
}

#[test]
// 実際の Cargo.toml（cargo metadata）の自作クレート間の辺が、決めた6つと完全に一致する。許可表より少なくても（辺が抜けても）、多くても赤。
fn 実際の自作クレート間の辺は決めた全体と完全に一致する() {
    // members() は、cargo metadata で読んだ本物のクレートの一覧。into_iter() は、持ち主ごと取り出す（借りずに渡す）。
    // flat_map は、各クレートが作る「辺の並び」を 1 つの並びにつなぐ。move は、クロージャが member.name を持ち込む印（上の edges と同じ）。
    // member.internal は、そのクレートが使う自作クレートの名前の集まり。(依存する側, される側) の組にする。
    let actual: BTreeSet<(String, String)> = members()
        .into_iter()
        .flat_map(|member| {
            member
                .internal
                .into_iter()
                .map(move |to| (member.name.clone(), to))
        })
        .collect();

    // 許可表ではなく本物の Cargo.toml の辺を比べる。許可表より辺が少ない（書き忘れ）ときも赤になる。
    assert_eq!(actual, decided_edges());
}

#[test]
// わざと違反するクレートを作って、violations が3件とも見つけることを確かめる（赤になる確認）。
fn 逆向きや横向きの依存と新しい外部クレートは違反として見つかる() {
    let bad = [
        member("paint-cli", &["paint-domain"], &[]),
        member("paint-web", &["paint-infra"], &[]),
        member("paint-domain", &[], &["rand"]),
    ];

    let found = violations(&bad, &table());

    assert_eq!(
        found,
        [
            Violation::Direction {
                from: "paint-cli".to_string(),
                to: "paint-domain".to_string()
            },
            Violation::Direction {
                from: "paint-web".to_string(),
                to: "paint-infra".to_string()
            },
            Violation::External {
                member: "paint-domain".to_string(),
                dep: "rand".to_string()
            },
        ]
    );
}

#[test]
// 表に無い名前のクレートは、それだけで違反。
fn 許可表に無いクレートは違反として見つかる() {
    let found = violations(&[member("paint-new", &[], &[])], &table());

    assert_eq!(
        found,
        [Violation::Unlisted {
            member: "paint-new".to_string()
        }]
    );
}

#[test]
// #[should_panic(expected = "文")] は、テストの中で panic! が起き、その文に expected の文が含まれたら成功にする属性（失敗するはずのことを確かめる）。
#[should_panic(expected = "値が [ ... ] の形ではありません")]
fn 許可表の行末コメントは明確に失敗する() {
    parse_table("[paint-check]\nexternal = [\"syn\"] # 説明\n");
}

#[test]
#[should_panic(expected = "値が [ ... ] の形ではありません")]
fn 許可表の値が角括弧で囲まれていなければ失敗する() {
    parse_table("[paint-check]\nexternal = \"syn\"\n");
}

#[test]
// 正しい形は、いままでどおり読める。
fn 許可表の1行の形は読める() {
    let table = parse_table("[paint-check]\ninternal = []\nexternal = [\"syn\", \"toml\"]\n");

    assert_eq!(table["paint-check"].external.len(), 2);
    assert!(table["paint-check"].internal.is_empty());
}

#[test]
// 比べる相手。正しい向き（high → low）だけなら、コンパイルが通る。下の2つの失敗が、作りの間違いではなく向きのせいだと分かる。
fn 正しい向きの依存だけならコンパイルが通る() {
    // 3 つ目の文字は、low の lib.rs の中身。"" は、low が何にも依存しない（Cargo.toml に足す行が無い）。
    let pair = Pair::new("ok", "", "pub fn base() -> u32 {\n    1\n}\n");

    // cargo check は、実行ファイルを作らずに、コンパイルが通るかだけ確かめる。--quiet は、進み具合の表示を出さない。
    let output = pair.cargo(&["check", "--quiet"]);

    // status.success() は、終了コードが 0 か。assert! の 2 つ目以降は、落ちたときに出す文（cargo の標準エラー）。
    // String::from_utf8_lossy は、バイト列を文字にする（読めない部分があっても止まらない）。
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
// Cargo.toml に書いていないクレート（high）を、low の中で使うと、コンパイルエラー（ハーネス設計 §1）。
fn 逆向きの依存を_cargo_toml_に書かずに使うとコンパイルエラーになる() {
    let pair = Pair::new(
        "undeclared",
        "",
        "pub fn base() -> u32 {\n    high::up()\n}\n",
    );

    // low は high を使うが、low の Cargo.toml に high の行が無い（2 つ目が空）。
    let output = pair.cargo(&["check", "--quiet"]);

    // contains は、文字の中にその文字があるか。error[E…] は、rustc のエラー番号つきの見出し。`high` は、見つからなかったクレートの名前。
    let stderr = String::from_utf8_lossy(&output.stderr);
    // ! は反転。コンパイルは成功しない。
    assert!(!output.status.success());
    assert!(stderr.contains("error[E"), "{stderr}");
    assert!(stderr.contains("`high`"), "{stderr}");
}

#[test]
// 逆向きの依存を Cargo.toml に書いても、low → high → low の輪になって、cargo が断る（コンパイルまで進まない）。
fn 逆向きの依存を_cargo_toml_に書くと循環として_cargo_が断る() {
    let pair = Pair::new(
        "cycle",
        "high = { path = \"../high\" }\n",
        "pub fn base() -> u32 {\n    high::up()\n}\n",
    );

    // cargo metadata は、依存の関係を読んで JSON にする。--no-deps を付けないので、依存をつなぐ段階で輪が見つかる（cyclic = 循環）。
    let output = pair.cargo(&["metadata", "--format-version", "1"]);

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(stderr.contains("cyclic"), "{stderr}");
}
