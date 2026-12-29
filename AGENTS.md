# AGENTS.md（地図だけ）

Paint CLI: エージェント向けの Rust 製レタッチ CLI。正本は GitHub kght6123/ToDo の Issue #207。

## 読む順番
1. `DESIGN.md` — 何を作るか（設計書）
2. `docs/harness-design.md` — どう作るか（作り方の決まり）
3. `docs/react-rules.md` — React の禁止リスト（フロントを作るときだけ）
4. `docs/react-guide.md` — React・TypeScript の読む順番と記号の表（学習用）
5. `docs/rust-guide.md` — Rust の読む順番と記号の表（学習用）
6. `acceptance.json` — 合格基準。変えてよいのは `passes` だけ
7. `docs/golden-images.md` — ゴールデン画像（見本の絵）の置き方・作り方・更新の手順

## 置き場所
- `crates/` Rust の5クレート（paint-domain / usecase / infra / web / cli）。バックの E2E は `crates/paint-cli/tests/`
- `web/` 画面のソース（React）。`web/src/`、検査は `web/checks/`（自作）と `web/lint/`（Oxlint の自作ルール）、ブラウザの E2E は `web/e2e/`。入口は `web/check.sh`
- `tools/` 自作の検査
- `check.sh` 手元と CI で同じ検査。順番は 書式（cargo fmt、vp fmt）→ 画面のビルド（vp build）→ 静的解析（clippy、vp check）→ 自作チェック（paint-check、web/checks）→ ユニット（`cargo test -- --skip golden::`、vitest）→ ゴールデン画像（`cargo test -p paint-cli --test golden`。絞り込まない）。ゴールデンのテストは全部 `mod golden` に入れてあり、ユニットの段は `--skip golden::` で除くので、どのテストも1回だけ流れる。vp build は cargo より前（paint-web が web/dist を埋め込むため）。E2E と Storybook は手元に入れず CI だけ
- `rust-toolchain.toml` Rust の版の固定。手元で版をそろえるには `~/.cargo/bin/cargo`（rustup の cargo）を使う
- `deps-allowed.toml` 依存の許可表（`tools/paint-check/tests/deps.rs` が比べる）
- ゴールデン画像（見本の絵）は `tests/golden/<名前>/`（`input.png`・`ops.ndjson`・`expected.png`）。比べるのは `crates/paint-cli/tests/golden.rs`（各チャンネル ±1 以内。見本が0個なら通る。全部のテストが `mod golden` の中）。見本の作り方のコードは `crates/paint-cli/examples/golden_make.rs`
- `.github/` CI。`workflows/ci.yml` のジョブは、`check`（check.sh）・`storybook`（ビルドと操作テスト）・`e2e`（本物の `paint serve` を Chromium で開く）・`deny`（cargo-deny。設定は `deny.toml`。手元の check.sh には入れない）。`mutants`（cargo-mutants。PR で変えた行だけを壊して、結果をサマリに載せるだけで失敗にしない。表を作るのは `web/scripts/mutants-report/`。check.sh には入れない）。`dependabot.yml` は版の更新の設定。`workflows/pr-guard.yml` の `pr-guard` は PR の差分の検査（ベース側の paint-check を使う）。`workflows/ui-review.yml`（撮影。PR のコードを動かすので読み取りだけ）・`ui-review-publish.yml`・`ui-review-approve.yml`（書き込みの権限を持つ。PR のコードは動かさない）は画面の差分の承認（`docs/ui-review.md`）

## 守ること
- 1つの変更は 300 行（コメントとテストを除く）まで。1PR = 1コマンドか1部品
- テストの名前は全部日本語
- 関数は「宣言 → 実行 → 返す」の順
- `#[allow]`、`unwrap`（テスト以外）、`unsafe`、`todo!`、`dbg!`、`#[ignore]` は禁止
- 検査の設定（`clippy.toml`、`check.sh`、CI など）を緩めない
- コードとコメント（構文コメント）はコミットを分ける
- 設計書と食い違うときは、設計書を変えずに報告する
