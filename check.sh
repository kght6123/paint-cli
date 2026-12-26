#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

STEP=""
trap 'echo "!!! 失敗: ${STEP}" >&2' ERR

step() {
    STEP="$1"
    echo "==> ${STEP}"
}

step "書式（cargo fmt --check）"
cargo fmt --check

step "静的解析（cargo clippy）"
cargo clippy --all-targets -- -D warnings

step "自作チェック（順番・日本語名・抜け道）"
cargo run -q -p paint-check

step "ユニットテスト（cargo test）"
cargo test

echo "==> すべて通りました"
