#!/usr/bin/env bash
# 手元と CI で同じ検査を、同じ順番で流す（ハーネス設計 §4）。順番は 書式 → 静的解析 → 自作チェック → ユニット → ゴールデン画像。
# 基準は、CI で成功した回の秒数の中央値が1分以内（ハーネス設計 §4。手元の Mac は届かないが、基準には入れない）。E2E と Storybook の撮影は CI だけで流す。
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

# web/check.sh は、web/ の検査を段ごとに流す入口。Node の準備が無ければ、警告して飛ばさず、失敗にする（node_modules が無ければ npm ci の案内を出す）。
# 違反ファイルのテスト用の環境変数（PAINT_LINT_VIOLATIONS）は付けない。付けると、型の検査が切れる。
# vp fmt --check は、web/ の書式の検査。
step "書式（web: vp fmt --check）"
bash web/check.sh fmt

# vp build は、web/ の画面を web/dist に作る。paint-web の build.rs が、これを読んでバイナリに埋め込む（dist はコミットしない）。
# cargo が paint-web をコンパイルするより前に流す（順番は vp build → cargo）。dist が無くても cargo build は通るが、空の画面になる。
# このあと cargo が走る前に dist ができているので、build.rs が表にして、そのままテスト（E2E）で本物の画面を確かめられる。
step "画面のビルド（web: vp build）"
bash web/check.sh build

# clippy は、書き方の検査。-D warnings は、警告もエラーにする。
step "静的解析（cargo clippy）"
cargo clippy --all-targets -- -D warnings

# vp check は、web/ の静的解析（Oxlint と型の検査。警告も失敗にする）。
step "静的解析（web: vp check）"
bash web/check.sh lint

# 自作チェックは、静的解析の一部として、clippy の直後に流す（ハーネス設計 §4 の「書式 → 静的解析 → ユニット → ゴールデン」の静的解析に含める）。
# 自作の検査（tools/paint-check）。宣言の順番・日本語のテスト名・抜け道（#[allow] など）を見る。
step "自作チェック（順番・日本語名・抜け道）"
cargo run -q -p paint-check

# web/ の自作の検査（checks/）。JS のファイル、検査を黙らせるコメント、部品のストーリー、部品の中の順番。
step "自作チェック（web: .js・黙らせるコメント・ストーリー・順番）"
bash web/check.sh own

# PAINT_REPORT_DIR が決まっていれば（CI）、cargo test の出力を、画面にも cargo-test.txt にも出す。PR のテスト結果の1ページ（web/scripts/test-report/）の材料。手元では決めないので、いつもどおり cargo test だけ。
# tee は、入ってきた文字を、画面とファイルの両方に出す。2>&1 は、標準エラーも同じ流れに混ぜる。
# -- --skip 名前 は、その名前を含むテストを飛ばす（cargo test の引数の -- より後ろは、テストの実行ファイルに渡る）。ゴールデン画像のテスト（crates/paint-cli/tests/golden.rs の全部。mod golden に入れてあり、テスト名が golden:: で始まる）は、最後の段で流すので、ここでは重ねて流さない。
step "ユニットテスト（cargo test）"
if [ -n "${PAINT_REPORT_DIR:-}" ]; then
    mkdir -p "$PAINT_REPORT_DIR"
    # --skip golden:: は、名前に golden:: を含むテスト（mod golden の中の全部）を飛ばす。:: は、モジュールの道の区切り。
    cargo test -- --skip golden:: 2>&1 | tee "$PAINT_REPORT_DIR/cargo-test.txt"
else
    # 画面だけに出す手元の形も、同じ --skip golden::。
    cargo test -- --skip golden::
fi

# web/ のユニットテスト（Vitest）。自作の検査と、Oxlint の違反ファイルのテストも、ここで流れる。
step "ユニットテスト（web: vitest）"
bash web/check.sh unit

# E2E と Storybook の撮影は CI だけで流す（CI の中央値で1分以内を保つため）。
# ゴールデン画像は最後の段（ハーネス設計の順番: 書式 → 静的解析 → ユニット → ゴールデン画像）。tests/golden/ の見本の操作列を本物の paint で動かして、書き出した絵を見本と比べる（各チャンネル ±1 以内）。見本が0個なら、比べるものが無いので通る。
# この段は --skip で絞り込まない（テストの名前が変わっても、比べる段が抜けないように）。cargo test の段は、同じテストを --skip golden:: で除いているので、どのテストも合計1回だけ流れる（cargo-test.txt にも1回だけ入る）。
# PAINT_REPORT_DIR が決まっていれば、この段の出力も cargo-test.txt に足す（tee -a は、消さずに末尾へ足す）。テスト結果の1ページから、ゴールデン画像のテストが消えない。
step "ゴールデン画像（見本の絵と今の出力の比較）"
if [ -n "${PAINT_REPORT_DIR:-}" ]; then
    mkdir -p "$PAINT_REPORT_DIR"
    cargo test -p paint-cli --test golden 2>&1 | tee -a "$PAINT_REPORT_DIR/cargo-test.txt"
else
    cargo test -p paint-cli --test golden
fi

# SECONDS は、このスクリプトが動き始めてからの経過秒（bash の変数）。CI の中央値で1分以内を保てているか見る材料（この秒数）。
echo "==> すべて通りました（${SECONDS} 秒）"
