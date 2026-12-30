# ゴールデン画像（見本の絵）

`tests/golden/` の見本の絵と、いまの実装の出力を比べる。比べるのは `./check.sh` の最後の段（ユニットのあと。絞り込まずに `cargo test -p paint-cli --test golden`）で、ハーネス設計の §4・§8 と、DESIGN.md §4 の合格基準（別環境は各 ch ±1 以内）に当たる。

## 置き方
- 1つの見本 = `tests/golden/<名前>/` のフォルダ1つ。
  - `input.png` 入力の絵（RGBA、8bit）
  - `ops.ndjson` 操作列（`paint apply` に渡す形。1行が1つの操作）
  - `expected.png` 見本の絵（RGBA、8bit）
- 比べ方（`crates/paint-cli/tests/golden.rs`）: 空の作業フォルダで `paint init --from input.png` → `paint apply ops.ndjson` → `paint export out.png` を動かし、`out.png` と `expected.png` を、画素ごと・R・G・B・A ごとに比べる。1つでも差が 1 を超えれば落ちる。
- 落ちるのは、差が ±1 を超えたとき・大きさが違うとき・`expected.png` があって `ops.ndjson` が無いとき・`ops.ndjson` があって `expected.png` が無いとき。
- 見本が0個（`tests/golden/` が無い・空）のときは、比べるものが無いので通る。
- `golden.rs` のテストは、全部 `mod golden` の中にある（テスト名が `golden::` で始まる）。ユニットの段（`cargo test`）は `--skip golden::` でこれを除くので、同じテストが2回流れることはない。最後の段は絞り込まないので、テストの名前が変わっても、比べる段は抜けない。
- 落ちたときの絵（見本・出力・差分）は、CI では `PAINT_GOLDEN_REPORT_DIR` に書かれ、`check` ジョブのサマリと成果物 `golden-report` で見られる。

## 見本の中身の決まり
- 絵は、計算で作った図形だけ（四角・円・グラデーション・透明の縁・ぼかしのかかった塗りなど）。人物の絵、名前、写真は入れない。
- 小さくする。1枚は 32×32 画素で、PNG は 1 KB 前後。全部で 100 KB 以下を目安にする。

## いまある見本

| 名前 | 入力 | 操作 | 見ること |
|---|---|---|---|
| `rect_fill` | 一色 | 四角を不透明な色で塗る（ぼかし 0） | 境目が画素の線に合うので、中は塗った色、外は元のまま |
| `circle_fill` | 一色 | 円（48 角形）を白で塗る（ぼかし 0） | 円の縁の被覆率（アンチエイリアス） |
| `feather_fill` | 縦横のグラデーション | 四角を半透明の赤で塗る（ぼかし 3） | ぼかしの広がりと、半透明の混ざり方 |
| `feather_circle` | 一色 | 円を塗る（ぼかし 4） | 丸いぼかし |
| `alpha_edge` | 縁に向かって透明になる丸 | 上の 18 行を半透明の青で塗る（ぼかし 2） | 透明な画素に塗っても黒くならない（黒縁なし） |
| `patch_self` | 縦横のグラデーション | 範囲を右へ 8 ずらして写し貼り（ぼかし 1） | 写し貼りの位置とぼかし |
| `stroke_taper` | 一色 | 4 点を通る線を引く（太さ 1 → 8 → 2、ぼかし 0） | 曲線のなめらかさと、太さの変わり方 |
| `stroke_overlap` | 縦横のグラデーション | 自分と交わる半透明の線を引く（太さ 5、ぼかし 1） | 重なった所が濃くならない |
| `region_smooth` | 一色 | 5 点を通るなめらかな輪を塗る（ぼかし 0） | 輪の丸みと、縁の被覆率 |
| `gradient_linear` | 一色 | 四角に、斜めの 3 色のぼかし塗り（ぼかし 2） | 間の色と、範囲の縁のぼかし |
| `gradient_radial` | 縦横のグラデーション | 円に、外へ向かって透明になるぼかし塗り | 透明へ薄れても、間に別の色が出ない |
| `clone_rotate` | 市松模様 | 30 度回して写す（ぼかし 1） | 回転の向きと、画素の間の補間 |
| `clone_flip` | 縦横のグラデーション | 左右に裏返して写す（ぼかし 0） | 反転の位置。画素の色がそのまま写る |
| `smudge_gradient` | 横のグラデーション | 左から右へまっすぐなでる（太さ 12） | 色が伸びる長さと、筆の外が変わらないこと |
| `smudge_curve` | 明暗の 2 色 | 境目を 4 点の曲線でなでる（太さ 10） | 曲がった線に沿って色が伸びる |

## 見本を作る手順（最初に作るとき・入力と操作列を変えるとき）
入力と操作列は、`crates/paint-cli/examples/golden_make.rs` が計算で作る（見本の定義は、この1つのファイルにある）。`expected.png` は、いまの `paint` が書き出した絵を置く。リポジトリの一番上で動かす。

```bash
# 1. paint を作る。
cargo build -q -p paint-cli
# 2. 入力（input.png）と操作列（ops.ndjson）を作り直す。
cargo run -q -p paint-cli --example golden_make -- tests/golden
# 3. 各見本の操作列を空のフォルダで動かし、書き出した絵を expected.png に置く。
root=$(pwd)
for case in tests/golden/*/; do
    work=$(mktemp -d)
    (cd "$work" && "$root/target/debug/paint" init --from "$root/${case}input.png" >/dev/null \
        && "$root/target/debug/paint" apply "$root/${case}ops.ndjson" >/dev/null \
        && "$root/target/debug/paint" export out.png >/dev/null)
    cp "$work/out.png" "${case}expected.png"
    rm -rf "$work"
done
# 4. 比べる。
cargo test -p paint-cli --test golden
```

同じ手順をもう一度流しても、`git status` に差が出ない（出力は決まった値になる）。

## 見本を更新する手順
見本の更新は、「見た目が変わってよい」と人が決めたときだけ。

1. 見本を作り直す前に、いまの `tests/golden/` を別の場所へ写す（変わった所を見比べるため）。
2. PR の分け方は、次のとおり（ハーネス設計 §8）。
   - **新しい見本を足す**: 実装とは別の PR にする。
   - **実装の直しで、今ある見本が変わる**: 直しと見本の更新を、同じ PR に入れる。分けると、どちらの PR も比べる検査が通らない。その PR には、ほかの変更を混ぜない。
3. 上の「見本を作る手順」を流す。足りない見本は `golden_make.rs` の `cases()` に足す。
4. 変わった `expected.png` を、前と見比べる（画素の差が、変えたかった所だけか）。
5. PR 本文に、どの見本が、なぜ変わったかと、前と後の差（変わった画素の数と、差の最大）、ほかの見本が変わっていないことを書く。`tests/golden/` は検査の設定として数えるので、人が `allow-config` のラベルを付ける。
6. 差が ±1 に収まる揺れ（別の環境での丸め）なら、見本は直さない。

## PR の 300 行に数えない
`tests/` の下は、300 行の数え方から外れる（`tools/paint-check` の `is_counted`。`tests/golden/` のバイナリ（PNG）もこの下）。`golden_make.rs` は `tests/` の下ではないので、数える。
