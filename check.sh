#!/usr/bin/env bash
# 手元と CI で同じ検査を、同じ順番で流す（ハーネス設計 §4）。順番は 書式 → 静的解析 → 自作チェック → ユニット。
# 1分以内を保つ。E2E と Storybook の撮影は CI だけで流す。
# set -e は、コマンドが失敗したらそこで止める。-u は、決めていない変数を使ったらエラー。-o pipefail は、| でつないだ途中の失敗も失敗にする。
set -euo pipefail

# このスクリプトの場所（リポジトリの一番上）へ移る。どこから呼んでも同じ動きにする。
cd "$(dirname "$0")"

# 手元の rustc の版が rust-toolchain.toml と違えば、警告だけ出す（止めない。手元の環境は壊さない）。
# Homebrew の cargo は rust-toolchain.toml を読まないので、違う版になりやすい。~/.cargo/bin/cargo（rustup の cargo）を使うとそろう。
# sed -n 's/.../\1/p' は、channel = "版" の行から版だけを取り出す。cut -d' ' -f2 は、空白で区切った2番目（rustc 1.91.1 の 1.91.1）。
want=$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml)
have=$(rustc --version | cut -d' ' -f2)
if [ "$have" != "$want" ]; then
    echo "警告: rustc は ${have} ですが、rust-toolchain.toml は ${want} です（CI は ${want}）。~/.cargo/bin/cargo を使うとそろいます" >&2
fi

# いま流している段の名前。失敗したとき、どの段で落ちたかを出すために覚えておく。
STEP=""
# trap ... ERR は、コマンドが失敗したときに動く処理。標準エラー（>&2）に、落ちた段を出す。そのあと set -e で止まる。
trap 'echo "!!! 失敗: ${STEP}" >&2' ERR

# 段の見出しを出して、名前を覚える。"$1" は、関数に渡された最初の文字。
step() {
    STEP="$1"
    echo "==> ${STEP}"
}

step "書式（cargo fmt --check）"
cargo fmt --check

# clippy は、書き方の検査。-D warnings は、警告もエラーにする。
step "静的解析（cargo clippy）"
cargo clippy --all-targets -- -D warnings

# 自作チェックは、静的解析の一部として、clippy の直後に流す（ハーネス設計 §4 の「書式 → 静的解析 → ユニット → ゴールデン」の静的解析に含める）。
# 自作の検査（tools/paint-check）。宣言の順番・日本語のテスト名・抜け道（#[allow] など）を見る。
step "自作チェック（順番・日本語名・抜け道）"
cargo run -q -p paint-check

step "ユニットテスト（cargo test）"
cargo test

# ゴールデン画像（まだ無い）。tests/golden/ ができたら、ユニットのあとのここに足す（ハーネス設計の順番: 書式 → 静的解析 → ユニット → ゴールデン画像）。
# SECONDS は、このスクリプトが動き始めてからの経過秒（bash の変数）。1分以内の目安を保てているか見る。
echo "==> すべて通りました（${SECONDS} 秒）"
