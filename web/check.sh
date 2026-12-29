#!/usr/bin/env bash
# web/ の検査を、段ごとに流す入口。使い方: web/check.sh <fmt|build|lint|own|unit>。ルートの check.sh と CI が、決まった順番で呼ぶ（ハーネス設計 §4）。
# Node の準備が無いときは、警告して飛ばさず、失敗にする（手元も CI も同じ）。
# set -e は、コマンドが失敗したらそこで止める。-u は、決めていない変数を使ったらエラー。-o pipefail は、| の途中の失敗も失敗にする。
set -euo pipefail

# このスクリプトの場所（web/）へ移る。どこから呼んでも同じ動きにする。
cd "$(dirname "$0")"

# 失敗の説明を標準エラーに出して、終了コード 1 で止める。"$1" は、最初の引数。
fail() {
    echo "!!! $1" >&2
    exit 1
}

# ${1:-} は、引数が無ければ空の文字。case は、値ごとに分けて、実行するコマンドを決める。
case "${1:-}" in
    fmt) command=(npx vp fmt --check) ;;
    # build は、画面を web/dist に作る。build) のように ) で終わる行が、case の 1 つの場合。;; が、その場合の終わり。
    build) command=(npx vp build) ;;
    lint) command=(npx vp check) ;;
    own) command=(node checks/run.mts) ;;
    unit) command=(npx vp test run) ;;
    *) fail "使い方: web/check.sh <fmt|build|lint|own|unit>" ;;
esac

# PAINT_REPORT_DIR が決まっていれば（CI）、unit の段は、Vitest の結果を JUnit の XML（vitest.xml）にも書く。PR のテスト結果の1ページ（scripts/test-report/）の材料。パスは絶対で渡す（この下で web/ に移っているため）。
if [ "${1:-}" = unit ] && [ -n "${PAINT_REPORT_DIR:-}" ]; then
    mkdir -p "$PAINT_REPORT_DIR"
    command+=(--reporter=default --reporter=junit "--outputFile.junit=$PAINT_REPORT_DIR/vitest.xml")
fi

# PAINT_LINT_VIOLATIONS は、違反ファイルのテストだけが付ける。付いたまま流すと、型の検査が切れて型の誤りを見逃す。
[ -z "${PAINT_LINT_VIOLATIONS:-}" ] || fail "PAINT_LINT_VIOLATIONS が設定されています。外してから流してください（型の検査が切れます）"

# ライブラリが入っていなければ、入れ方を案内して失敗にする。CI も同じ（CI は、先に npm ci を流す）。
[ -d node_modules ] || fail "web/node_modules がありません。先に 'cd web && mise exec -- npm ci' を流してください"

# 手元は mise の Node（web/mise.toml の版）で動かす。CI には mise が無く、setup-node の Node をそのまま使う。
# [ -z "${CI:-}" ] は、環境変数 CI が空か。command -v は、コマンドがあるか。
if [ -z "${CI:-}" ] && command -v mise >/dev/null 2>&1; then
    command=(mise exec -- "${command[@]}")
fi

# "${command[@]}" は、配列の中身を、1つずつ分けたまま渡す。
"${command[@]}"
