# Rust のコードの読み方

Rust のファイルには、1行ずつ構文の意味をコメントで書いています。同じ書き方は、最初に出てきたところで詳しく説明し、2回目からは短くしています。上から順に読むと、前に出た説明を使って読み進められます。設定ファイル（TOML）にも、項目の意味をコメントで書いています。

## 読む順番

1. **Cargo.toml:** リポジトリ全体の入口。`[workspace]`、`resolver`、`[workspace.dependencies]`、`[workspace.lints]`（検査の強さ）。
2. **clippy.toml、crates/paint-domain/clippy.toml:** clippy（静的解析）の設定。しきい値、`disallowed-methods`（使ってはいけない関数と、その代わり）、`disallowed-types`（使ってはいけない型）、`disallowed-macros`（使ってはいけないマクロ）。
3. **crates/paint-cli/Cargo.toml:** 1つのクレートの情報。`[package]`、`edition.workspace = true`（ルートの値を使う）、`[lints] workspace = true`、`[[bin]]`、`[dependencies]`（依存の向き）。ここで初めて説明し、ほかのクレートの Cargo.toml は同じ形なので説明を短くしています。
4. **crates/paint-usecase/src/error.rs:** エラーの種類の型。ここで初めて `use`、`::`、属性 `#[...]`（`derive`）、`enum`、`impl`、`&self`、`match`、トレイト（`Display`）、テストの書き方（`use super::...`）が出る。
5. **crates/paint-cli/src/failure.rs:** 終了コードと JSON への対応。`use` と `::` は4で説明済み。`Self::`、`&'static str`、マクロ `json!`、`cfg_attr`、タプルと `for`。
6. **crates/paint-cli/src/main.rs:** プログラムの入口。`mod`、`struct`、`fn main`、`Result`、`match` のガード。
7. **crates/paint-cli/tests/exit_codes.rs:** 本物の `paint` を動かす統合テスト。`Command`、`Option`、クロージャ。
8. **crates/paint-{domain,usecase,infra,web}/src/lib.rs:** 今は説明の1行だけの枠。`//!` はクレート全体の説明。
9. **tools/paint-check/Cargo.toml、ルートの Cargo.toml の tools/\*:** 自作の検査のクレート。外のクレート `syn`（Rust のコードを読む）と `proc-macro2`、`toml`（Cargo.toml を表として読む）。
10. **tools/paint-check/src/main.rs:** 検査の入口（引数なしで順番・テスト名・抜け道のすべて、`order` / `names` / `guards` で1つだけ）。`env`、`PathBuf`、`Option` の `as_deref`、`Result`、`match` の `|`、クロージャ。
11. **tools/paint-check/src/lib.rs:** フォルダをたどって検査する。`pub mod`、`?`、`for`、`let mut`、`unwrap_or`、再帰。
12. **tools/paint-check/src/check.rs:** 検査の本体。`struct` と `impl`、`derive(Default)`、`Visit`（木をたどる）、ライフタイム `'ast`、`matches!`、`mem::take`、`impl FnOnce`、`Meta` の `match`。
13. **tools/paint-check/src/effect.rs:** 「実行（外を変える文）」かの判定。`match` の `|` と `_`、`match` のガード（`Expr::Binary(..) if …`）、`any`、定数の文字の表、`derive(Default)`、`if let` と `&&`、`let _ = 式;` の扱い、`let` の作り直し（`declare`）。
14. **tools/paint-check/src/names.rs:** テスト名に日本語があるかの検査。`char` と範囲 `'a'..='z'`、`any`、`last()`、`ends_with`、`&Signature` を受ける共通の関数、`cfg_attr( )` の中を `Punctuated` で読んで自分を呼ぶ（再帰）。`Visit` は check.rs で説明済み。
15. **tools/paint-check/src/guards.rs:** 抜け道の検査。`#[allow]`・`#[ignore]`・`todo!` などを木で見つける。`parse_nested_meta` とクロージャ、`TokenTree` の再帰と `match` のガード、`let Ok(..) = .. else`、スライスのパターン、`if let Some(..)`、`matches!`、`parse2`（字句の並びを型として読む）。`Visit` は check.rs で説明済み。
16. **tools/paint-check/src/pr.rs:** PR の差分の検査。`std::process::Command` で git を呼ぶ、`BTreeSet`、`partition`、`then`、クロージャを変数に入れる、`fn(&str) -> Vec<String>` の型、ライフタイム `'a` と `'_`、`toml::Table` と `Value`（`as_table`、`and_then`、`map_err`）、`Option` を `extend` や `flatten` に渡す書き方、NUL 区切り（`-z`）。
17. **tools/paint-check/tests/deps.rs と deps-allowed.toml:** 依存の許可表と、`cargo metadata` で比べるテスト。`BTreeMap`・`BTreeSet`、`partition`、`let .. else`、テストの補助関数での `unwrap_or_else` と `panic!`、`#[should_panic(expected = ..)]`（失敗するはずのことを確かめる）。
18. **tools/paint-check/tests/fixtures.rs、dirs.rs、real_crates.rs、names.rs、guards.rs、pr.rs、args.rs:** 検査自身のテスト。検査される側のコードを文字（fixture）で渡す。一時フォルダは `Drop` で片付ける。args.rs は、ビルドした実行ファイルを `Command` で動かして終了コードを確かめる。
19. **crates/paint-domain/src/{image,hash}.rs:** 画像の型（幅・高さ・画素列）とハッシュ。`pub` と非公開のフィールド、`Vec<u8>` と `&[u8]`、`Result` を返す `new`、`checked_mul` と `and_then`、`ok_or`、外のクレートの呼び出し（`blake3::hash`）。
20. **crates/paint-usecase/src/{codec,store,init}.rs:** 画像の読み込みと保存の約束（`trait`）と、init のユースケース。`trait` と `impl Trait`、`const`、名前つきの値を持つ `enum`、`pub use`（再公開）、`From`（`?` で型を変える）、テストの偽物（`Default`、`..` で残りを埋める）。保存の順番は blob → ログ → project.json。
21. **crates/paint-infra/src/{lib,fs_io,test_dir}.rs:** ファイルの読み書きの補助。`std::fs` と `std::io`、`Path` と `PathBuf`、`map_err`、`?` をまとめて使うクロージャ、一時ファイル経由の rename（`write_atomic`）、テスト用の一時フォルダと `Drop`。
22. **crates/paint-infra/src/{project_json,fs_store}.rs:** 保存する JSON の形と、`.paint/` への保存。`json!`、`impl Trait for 型`（`Store` の実装）、`File::try_lock` の排他（`TryLockError`）、`OpenOptions`、保存の順番を支える作り方。
23. **crates/paint-infra/src/png_codec.rs:** PNG の読み込み。外のクレート `png`、`Cursor`、`Option` の `filter` と `ok_or_else`、`as_chunks` と `flat_map`、色の種類ごとの `match`、`let .. else`、テストで PNG を作る補助。
24. **crates/paint-cli/src/{commands.rs,main.rs の変更,failure.rs の変更}:** `paint init` の組み立て。`Subcommand` と `#[arg(long)]`、`match` の入れ子、`From` で `?` が Failure に変える、`println!`、本物の部品（paint-infra）を usecase に渡す。
25. **crates/paint-cli/tests/e2e.rs:** 本物の `paint` を空の一時フォルダで動かす E2E。`current_dir`、`Drop` で片付ける、JSON を読む補助、`for` と範囲 `0..n`、`copy_from_slice`、`iter().map()`。
26. **crates/paint-usecase/src/export.rs と、codec.rs・store.rs の足した部分:** export のユースケース。読む約束（`ProjectReader`）を書く約束（`Store`）と分ける理由、`blob` のハッシュを確かめてから画像にする `verified_image`、`Result` を返すエラーの対応（3・5・1）、テストの偽物（成功も失敗も入れられる）。
27. **crates/paint-infra/src/{project_json,fs_store,png_codec}.rs の足した部分:** `parse_project`（JSON の項目を取り出して型を確かめる）、`FsStore::open`（`.paint` が無ければ対象なし、ロックを取れなければ競合）、PNG の書き出し（`Encoder`、sRGB の印、ライフタイム `'a`）。
28. **crates/paint-cli/src/{commands,main}.rs の足した部分と tests/e2e.rs の export のテスト:** `paint export out.png`（位置で受け取る引数）、書き出した PNG の画素を入力と比べる、blob を壊す・消す・ロックを持つ、といった E2E。
29. **保存の確定と大きさの確認（fs_store.rs の `commit`・`Drop`・`check_len`、fs_io.rs の `write_atomic`・`read_file_limited`・`is_inside`、png_codec.rs の `buffer_size`・`to_eight`）:** 一時フォルダに組み立てて rename で確定する、`Drop` で後始末する、読む前に長さを見る、16 ビットを四捨五入で 8 ビットにする、出力先が `.paint` の中かを `canonicalize` で調べる。
30. **読む側と書く側のロック（fs_store.rs の `FsReader`・`Lock`・`try_lock`）:** 書く側（`FsStore`）は排他ロック、読む側（`FsReader`）は共有ロックを取る。共有どうしは同時に持てるが、排他とは同時に持てない（取れなければ競合、終了コード4）。共有は lock を読み取りだけで開き、無くても作らない（読むだけの paint が .paint の中を書き換えない）。`enum` の形ごとに `match` で処理を分ける。
31. **操作の記録（record.rs の `record`・`NewBlob`）:** blob → ログ（通し番号 +1）→ project.json の順で書く部品。`impl FnOnce(u64) -> LogLine` で「通し番号を決めてから行を作る関数」を受け取る。`'a` は借りる長さの名前。
32. **起動時リカバリ（project_json.rs の `confirmed_log_len`、fs_store.rs の `recover_log`・`discard_unconfirmed`）:** `last_seq` より後ろのログ行と、改行で終わらない最後の行は「未確定」。`record` が書く前に切り詰める。`split_inclusive`（区切りを残して分ける）、`is_some_and`、`let ... else` を使う。読み取り用（`FsReader`）は切り詰めない。確定範囲の通し番号が 1 から続き最後が `last_seq` と同じかも確かめる（`ensure_next`・`ensure_reaches`）。`log.ndjson` がリンクなら使わない（`reject_log_link`）。通し番号が無くてよいのは 1 行目のヘッダだけで、`.enumerate()`（要素に番号を付ける）の番号 0 で見分ける。2 行目以降の読めない行・通し番号の無い行は、`match` の `Err(_) if index > 0 => break`（ガード付きの腕）でそこから後ろを未確定として切り捨てる（届く前なら `ensure_reaches` がエラーにする）。`last_seq` が 1 以上なのに `log.ndjson` が無ければ、切り詰めの時点で NotFound（`missing_log`）。
33. **強制終了で残った一時フォルダの掃除（fs_store.rs の `remove_orphans`・`remove_if_orphaned`・`is_old`）:** 持ち主の `lock` を `OpenOptions::new().read(true).write(true)`（作らずに、読み書きで開く）で開いて `try_lock` できて、作ってから 60 秒以上たった `.paint.tmp-...` だけを消す。`lock` がまだ無いものは、フォルダ自体が 60 秒以上古いときだけ消す（lock を作る前に落ちたもの）。時刻が未来のものは、古さを出せないので消さない。`let ... else`、`is_some_and`、`filter_map(Result::ok)` を使う。
41. **範囲の保存（crates/paint-usecase/src/{store,record,error}.rs の `Region`・`record_with_regions`・`ensure_expected_revision`・`From<RegionError>`、paint-infra の project_json.rs の `parse_regions`・`region_json`、paint-domain の `tile_count`）:** 範囲（id・多角形・ぼかし）は `project.json` の `regions` が正本。ログには `region_add` の行（通し番号と範囲の全部）を足す。`f64` を持つ型は `Eq` を名乗れない（`NaN` があるため）ので `PartialEq` だけ付ける。`record` は、いまの範囲の一覧をそのまま引き継いで `record_with_regions` に任せ、範囲だけを変える操作は一覧を渡して呼ぶ。保存の順番（blob → ログ → project.json）は同じ。`if let Some(x) = 値 && 条件`（`let` チェーン）、`[x, y]` の形（ちょうど 2 つの要素）だけを取り出すスライスのパターン、`collect::<Result<Vec<_>, _>>()`（途中で `Err` があれば最初の `Err`）、`value["名前"]`（無ければ null）、`regions` が無い古い project.json は空として読む。小数の座標は 1 ビットも変えずに保存するため、`serde_json` の `float_roundtrip` を付けている（Cargo.toml）。`tile_count` は、範囲が触れる 256 四方のタイルの数をクロージャ `across` で軸ごとに数える。
42. **paint region add のコマンド（crates/paint-usecase/src/region.rs、paint-cli の `Polygon`・`parse_polygon`・`run_region_add`、main.rs の `RegionAction`、tests/e2e.rs の region add のテスト）:** サブコマンドの中のサブコマンド（`Region { #[command(subcommand)] action: RegionAction }`）を、`match` の入れ子のパターンで 1 回に取り出す。`--polygon "x,y x,y x,y"` は、`Vec` を直接受けると clap が「値を複数回渡す」引数にするので、タプル構造体 `Polygon(pub Vec<Point>)` に包み、`value_parser = 関数` で読む。`-5,3` のように `-` で始まる値は `allow_hyphen_values = true` で値として受け取る。ユースケースは `impl Store + ProjectReader`（書く側）と `impl ProjectReader`（dry-run、読むだけ）を分けて受け取り、dry-run は何も書けない作りにする。新しい範囲の id は、いまある `r<数>` の最大に 1 を足す（`filter_map` と `strip_prefix` と `?`、`checked_add`）。書く順番は `record_with_regions`（blob は空）。dry-run は本番と同じ確かめ（`plan`）を通り、bbox（ぼかしを含む）と触れるタイルの数だけを返す。E2E は、`const` の表（`BAD_REGION_ARGS`）で誤りの種類まで 1 つずつ確かめ、前後の `snapshot` で何も書かれていないことを比べる。
43. **paint fill のコマンド（crates/paint-domain/src/fill.rs、paint-usecase の fill.rs、paint-cli の `parse_rgba`・`run_fill`・`fill_line`、tests/e2e.rs の fill のテスト）:** 範囲のマスク（被覆率）× 色の透明度を「強さ」にして、画素ごとに色を重ねる（source-over）。計算は f32 の線形・premultiplied（`blend`。透明度で割って straight に戻し、`linear_to_srgb` で 8bit に丸める）。強さが 0 の画素（範囲の外・ぼかしの外・色が透明）は、バイトに触れず、別の `Vec` に複製した画素の上で、窓の中だけを回る（`to_vec`・`for y in a..b`・`copy_from_slice`・`saturating_add`・`min`）。色の文字は `#rrggbb` と `#rrggbbaa`（`strip_prefix`、`chunks(2)` と `zip` と `iter_mut`、`char::to_digit(16)`、`{:02x}`）。誤りの種類は `enum ColorError`（`derive(Copy)`）で、CLI が `map_err` と `match`（全部の形を書く）で、読む人向けの文にする。ユースケースは、読む（blob のハッシュを確かめて画像にする）→ 塗る → 新しい blob を BLAKE3 の名前で書く → ログに `fill` の行 → project.json の順（`record`）。範囲は id で探し（`find`・`cloned`・`ok_or_else`）、無ければ「対象なし」（終了コード3）。保存されている範囲が使えないのは、project.json が壊れているので内部エラー。`--dry-run` は読む約束だけを受け取るので何も書けず、blob も読まない。`serde_json` の `json!` で出す 1 行は、通常は新しい blob の名前と版、dry-run は bbox とタイルの数だけ。E2E の「範囲の外・ぼかしの外は 8bit で 1 つも変わらない」は、40×30 の画像で、出力の bbox の外の全画素を、塗る前の画素と比べる。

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
| `enum 名前 { A(T), B }` | 「いくつかの形のうちどれか」。形は値を持てる |
| `match x { A(v) => ..., }` | 形ごとに処理を分ける。全部書かないとコンパイルできない |
| `&self` | メソッドを呼んだ値を借りる（読むだけ） |
| `Result<T, E>` | 成功（`Ok(値)`）か、失敗（`Err(エラー)`） |
| `名前!(...)` | マクロ。`assert_eq!`、`json!`、`eprintln!` など |
| `x?` | `Result` が `Err` なら、その場で関数を抜けてエラーを返す。`Ok` なら中の値 |
| `if let 形 = 値 { }` | 形が合うときだけ、中身を取り出して実行する |
| `\|x\| 式` | クロージャ（その場で書く無名関数） |
| `Option<T>` | 値がある（`Some(値)`）か、無い（`None`） |
| `&mut self` | メソッドを呼んだ値を、書き換える借り方 |
34. **view の計算と色の変換（crates/paint-domain/src/{view,color}.rs）:** キャンバスの一部を切り出して拡大・縮小する計算。`f32`/`f64`（小数）、`as`（型の変換）、`const`、`type`（別名）、`(0..n).map(..).collect()`（範囲から作る）、`zip`・`iter_mut`、`BTreeMap` の `entry`・`split_off`（使い終わった行を捨てる）、`clamp`、`#[derive(Clone, Copy)]`。数学の関数は std ではなく `libm`（どの環境でも同じ結果）。色は線形に直し、透明度で重みづけ（premultiplied）してから混ぜる。0〜255 の線形の表（`[f32; 256]`）は 1 回だけ作り、`&[f32; 256]` で借りて使い回す。出力の大きさは、画素を確保する前に `ensure_output` で確かめる（`Image::byte_len` と `MAX_BYTES`）。
35. **view のユースケース（crates/paint-usecase/src/view.rs、error.rs の `From<ViewError>`）:** 読む約束（`ProjectReader`）と記録の約束（`ViewSink`）だけを受け取るので、project.json とログは書き換えられない（`project_revision` は上がらない）。範囲と倍率は画像の大きさだけで決まるので、blob を読む前に断る。`..request()`（残りを別の値から引き継ぐ書き方）と `RefCell`（借りたままでも中身を書き換えられる入れ物。テストの偽物が呼ばれた記録を持つ）を使う。`pub(crate)` は、同じクレートの中だけに見せる。
36. **view の保存（crates/paint-infra/src/views.rs の `save_view_in`・`claim_png`、fs_store.rs の `impl ViewSink for FsReader`）:** 画像（vp-XXXX.png）を `create_new(true)`（同じ名前があれば失敗。リンクの先は開かない）で新しく作って番号を確保し、画像を全部書いてから、記録（vp-XXXX.json）を一時ファイル経由で書く。記録があれば完了、画像だけなら途中で落ちたもの。失敗したら、ファイルを `drop(file)`（今ここで閉じる）してから、確保した画像と記録を消す。記録を書いたあとに画像がまだ残っているかを確かめ（`ensure_png_remains`。`symlink_metadata` で通常のファイルかを見る）、消えていたら記録を残さず内部エラー（1）にする。記録が無いまま 1 時間以上たった画像は、次の記録のときに掃除する（`remove_unfinished`、閾値は `UNFINISHED_AFTER`。`Duration::from_secs` が秒数。通常のファイルだけ）。番号を確保できないのは内部エラー（1）で、競合の 4 ではない。`views` がリンクなら断る（`symlink_metadata`）。`for number in start..end` と `return` で、取り合いのときは次の番号を試す。スレッド（`thread::spawn`）で同時に動かして番号が重ならないことを確かめる。読む側（`FsReader`、共有ロック）のまま、書くのは `.paint/views/` だけ。
37. **paint view のコマンド（crates/paint-cli/src/{main,commands}.rs と tests/e2e.rs の view のテスト）:** `--bbox x,y,w,h` と `--sampling` は、自作の関数を `value_parser = 関数` で渡して読む（失敗は引数エラー、終了コード2）。`default_value_t` は値、`default_value` は文字で決める既定値。`[x, y, w, h]` のような並びの形（スライスのパターン）で、ちょうど4つのときだけ取り出す。数字は `007` のように先頭が 0 でも読む（`parse::<u32>()` がそう動く）。`FsReader` が読む約束と記録の約束の両方を満たすので、同じ値を2か所に渡す（書く側 `FsStore` は記録の約束を持たないので、コンパイルが通らない）。E2E は、本物の `paint` で project.json・log.ndjson・blobs が変わらないことと、views の中身を確かめる。
38. **pick の計算（crates/paint-domain/src/pick.rs と color.rs の `srgb_to_linear_f64`）:** 1 画素の色を sRGB・線形・OKLab で返す。OKLab は 3×3 の行列（`[[f64; 3]; 3]`）を掛け、立方根（`libm::cbrt`）を取り、もう一度行列を掛ける。`.map(|row| ...)` は配列の各要素を変えて新しい配列にする。`as usize` で番号を数に直して画素の場所を決める。座標が画像の外なら `PickError::OutsideImage`。透明度は色に掛けず、別に返す。f32 版と f64 版は、同じ値の定数を型ごとに別に持つ（`ENCODED_KNEE` と `ENCODED_KNEE_F32` など）。`as f32` で変えると、変換の丸めが見えなくなる。
39. **paint pick のコマンド（crates/paint-usecase/src/pick.rs、paint-cli の `parse_point`・`run_pick`・`pick_line`・`round6`、tests/e2e.rs の pick のテスト）:** 位置で受け取る引数 `x,y` を `value_parser` で `(u32, u32)`（タプル）にする。ユースケースは、読む約束（`ProjectReader`）だけを受け取るので何も書けない。座標が画像の外かは、blob を読む前に project.json の幅と高さで確かめる（`checked_len`）。結果の JSON は `json!` で作り、線形と OKLab は `round6`（小数 6 桁に丸め、`+ 0.0` で `-0.0` を `0.0` にする）。`let [r, g, b] = picked.srgb;` は、配列を 3 つの変数に分けて受け取る書き方。 E2E の誤り入力は `[(&[&str], &str); N]`（引数と期待する種類の組の配列）で並べ、`for (args, kind) in cases` で 1 つずつ種類まで確かめる。座標の数字は先頭が 0（`007`）でも読む。
40. **region の計算（crates/paint-domain/src/region.rs、被覆率マスクとぼかし）:** 閉じた多角形（点の並び）から、画素ごとの「多角形に入っている面積の割合」（被覆率、0.0〜1.0）を作り、ガウスのぼかしを掛ける。辺ごとの面積を表に足し込み、行ごとに左から累積和（`scan`）を取ると被覆率になる。ぼかしは重みの並び（`kernel`）を横と縦に 1 回ずつ掛ける（`tap_sum`、`impl Fn(usize) -> f64`）。値を持つ範囲（`out`）は多角形の範囲を半径 `ceil(3σ)` だけ広げて画像の中に切ったもので、その外は厳密に 0。被覆率を数える範囲（`cover`）は、画像の外のはみ出しも端のぼかしに効かせるため、画像を半径だけ広げた範囲で切る。`pub type Point = (f64, f64);`（`type` の別名とタプル `.0` `.1`）、`1 << 25`（ビットのずらし）、`Option<Bounds>` と `let ... else`、`impl From<Rect> for Bounds`、`then_some`、`checked_sub`、ガード付きの `match`（`(Some(dx), Some(dy)) if ...`）、`&mut [f64]`（並びを書き換える形で借りる）と範囲のスライス `&mut row[a..b]`、範囲 `a..=b` と `contains`、`windows(2)`・`chunks(n)`・`zip`・`cycle`・`skip`・`fold`・`flat_map`・`scan`・`sort_by`・`total_cmp`、`fn(&Point) -> f64`（関数を渡す型）、`as`（`f64`・`usize`・`i64`・`u32` の変換）。`tiny-skia` を使わない理由（被覆率が 8bit で粗く、50% の境目を決められない）は、ファイルの先頭に書いてある。テストは、細かく分けて数えた割合との照合、時計回り・反時計回りで同じになること、半径の外が厳密に 0 になること。
