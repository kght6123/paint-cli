# Rust のコードの読み方

Rust のファイルには、1行ずつ構文の意味をコメントで書いています。同じ書き方は、最初に出てきたところで詳しく説明し、2回目からは短くしています。上から順に読むと、前に出た説明を使って読み進められます。設定ファイル（TOML）にも、項目の意味をコメントで書いています。

## 読む順番

1. **Cargo.toml:** リポジトリ全体の入口。`[workspace]`、`resolver`、`[workspace.dependencies]`、`[workspace.lints]`（検査の強さ）。
2. **clippy.toml、crates/paint-domain/clippy.toml:** clippy（静的解析）の設定。しきい値、`disallowed-methods`（使ってはいけない関数と、その代わり）、`disallowed-types`（使ってはいけない型）、`disallowed-macros`（使ってはいけないマクロ）。
3. **crates/paint-cli/Cargo.toml:** 1つのクレートの情報。`[package]`、`edition.workspace = true`（ルートの値を使う）、`[lints] workspace = true`、`[[bin]]`、`[dependencies]`（依存の向き）。ここで初めて説明し、ほかのクレートの Cargo.toml は同じ形なので説明を短くしています。
4. **crates/paint-cli/src/main.rs:** プログラムの入口。`use`、属性 `#[...]`、`struct`、`fn`、`let`。
5. **crates/paint-{domain,usecase,infra,web}/src/lib.rs:** 今は説明の1行だけの枠。`//!` はクレート全体の説明。

## よく出てくる記号

| 書き方 | 意味 |
| --- | --- |
| `a::b` | a の中の b |
| `use a::b;` | 他のクレートや他のファイルの名前を使えるようにする |
| `#[...]` | 属性。すぐ下の項目に付ける指示 |
| `#[derive(X)]` | X の機能を自動で作る |
| `struct 名前 {}` | いくつかの値をまとめる型 |
| `fn 名前() {}` | 関数の定義 |
| `let 名前 = 値;` | 変数を作る。先頭が `_` なら使わない印 |
| `//!` / `///` | 説明の文章（コメント）。`//!` はクレート全体、`///` は次の項目 |
| `x.workspace = true` | ルートの Cargo.toml の値を使う |
