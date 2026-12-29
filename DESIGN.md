# DESIGN.md — Paint CLI / Web Preview（Pure Rust / ComfyUI非依存）

- ステータス: Phase 1（PoC）確定設計（レビュー2回目＋追加確定事項＋リプレイの `--blobs`＋5クレートとReact＋監視の置き場所の反映）。5 章のコマンドは全部実装済み
- 最終更新: 2026-12-29（`paint serve` の動きを 2・3・5・7 章に、sRGB でない入力の警告を 4・5 章に反映）
- 言語・基盤: Pure Rust（シングルバイナリ配布、ImageMagick / 外部Cライブラリ / ComfyUI 依存なし）。Web プレビューの画面だけ React + TypeScript + Tailwind CSS で書き、ビルド済みのファイルを埋め込む（Node は開発とビルドのときだけ）
- 基本方針:
  - 既定のワンバイナリは AI推論非依存・ComfyUI完全排除。
  - Phase 1 は `init` / `view` / `pick` / `region` / `patch` / `fill` / `checkpoint` / `rollback` / `diff` / `apply` / `export` / `serve` で完結する。
  - 外部画像（別PNGや確定済み編集結果）は、取り込み時に `.paint/blobs/` へ複製し、BLAKE3 ハッシュ検証付きで参照する。
  - AI編集モデルや clone / smudge、本格ベクター編集は Phase 1 完了後に段階拡張する。

## 1. ゴールと非ゴール

### ゴール
1. **エージェント向け CLI 優先**: MCP のコンテキスト肥大化を避け、ID・BBox・ファイルパス・NDJSON 出力・明確な終了コードで操作する。画像は標準出力に流さない。
2. **安全に戻せる・検品できる**: チェックポイント（ロールバック）、構造 Diff、視覚 Diff、`view` による拡大確認、決定論的なリプレイ基盤を標準装備する。
3. **軽量高速な閲覧専用 Web プレビュー**: ビルド済みの React の画面＋SSE をバイナリ同梱し、127.0.0.1（または Tailscale Serve 中継）からリアルタイムに比較・確認する。
4. **高画質・決定論の土台**: 座標は f64、合成計算は f32 リニア RGB、色調整は OKLab に分離し、将来の拡張（Phase 4 ベクター等）へ耐える構造にする。
5. **ワンバイナリ配布**: 導入ハードルを下げ、誰でもすぐ試せる構成にする。

### 非ゴール（PoC 時点ではやらない）
- clone / smudge（コピースタンプ・指先ツール） → Phase 1.5〜3
- ベクター編集（ペン・3次ベジェ編集・ブーリアン演算・SVG往復・回転後ヒットテスト） → Phase 4
- レイヤー解除による非破壊復元（Phase 1 は 1枚の画像＋チェックポイントで戻す）
- パレット DB / .gpl / .hex 管理（スポイト `pick` で代替）
- DAG 評価・変更タイルキャッシュの先行実装（遅いと分かってから導入）
- `neighbor_hints` / `overlap_ratio` の自動計算（bbox と canvas_size から算出可能なため後回し）
- オニオンスキン表示（before/after ワイプ比較と拡大表示で代替）
- 外部 ComfyUI や画像生成・インペイントモデルの本体必須化

## 2. システムアーキテクチャとファイル配置

### 保存の順番・原子的更新・排他制御
- 正本は `project.json` のみ。`log.ndjson` は追記専用の操作履歴であり、両方を正本にしない。
- `project.json` はチェックポイントの一覧 `checkpoints` と、次の範囲番号 `next_region` を持つ。`next_region` は増える一方で、rollback で戻さない（戻して消えた範囲の ID を使い回さない）。
- 書き込み手順（クラッシュ耐性）:
  1. 新しいタイル・取り込んだ外部画像を `.paint/blobs/<blake3>` に書く
  2. `log.ndjson` に、通し番号 `seq` 付きで 1 行足す
  3. 最後に `project.json`（内部に `last_seq` を保持）を一時ファイル経由で rename する
- 起動時リカバリ: `last_seq` より後ろのログ行は「未確定」として無視し、次の書き込み前に切り詰める。
- apply の原子性: `apply ops.ndjson` は全部成功か、全部なし（反映しない）のどちらかにする。
- リプレイの実行前提: 空のディレクトリで `paint apply log.ndjson --blobs <元>/.paint/blobs` を実行する。
  - 先頭ヘッダの入力画像および外部PNGは、`--blobs` で渡した場所からハッシュで読み、検証してから新しい `.paint/blobs/` へ複製する。以後は元の場所を参照しない。
  - `--blobs` の相対パスは、コマンドを実行した場所（カレントディレクトリ）を基準にする。ログファイルの場所は基準にしない。
  - `--blobs` の場所は読むだけで、書き込まない。
  - 必要な blob が見つからなければ終了コード 3、中身がハッシュと合わなければ終了コード 5 とし、何も反映しない。
  - リプレイはログだけを読み、`last_seq` を知らない。ログを足したあと `project.json` を書く前に落ちた場合、改行まで書けた未確定の行も再生される。
- 排他制御: ファイルの有無で判定せず、標準ライブラリの `File::try_lock`（プロセス終了・強制終了で自動解放）で書き込みを直列化する。
  - 読むだけのコマンド（`view` / `pick` / `diff` / `export`）は共有ロックを取る。書き込み中なら終了コード 4。
  - `paint serve` の閲覧はロックを取らず、何も書かない。`project.json` は rename で置き換わり、blob はその前に書かれて消えないので、書き込みの途中でも、そろった状態だけが見える。
- CLI と serve の疎結合: `paint serve` は `project.json` の変更のみを監視して（更新時刻と大きさを 50 ミリ秒ごとに見る）SSE を送る。監視の trait は `paint-usecase` に、実装は `paint-infra` に置き、`paint-cli` が `paint-web` へ渡す。`view` は読むだけとし、`project_revision` は上げない。

## 3. ワークスペース構成
- `crates/paint-domain`: f64 座標、被覆率マスク生成（f64 の面積計算の自作）、f32 リニア合成、OKLab、タイル（256×256）＆ BLAKE3、操作（Op）とチェックポイント／Diff の計算。ファイル・時刻・環境に触れない。自作のほかのクレートには依存せず、外部のクレートは計算だけのものに限る。
- `crates/paint-usecase`: 1 コマンド 1 ファイル。`apply` とリプレイもここ。保存・時計・変更の監視は trait で宣言する。
- `crates/paint-infra`: `project.json` / `log.ndjson` / `blobs` の読み書き、`File::try_lock` 排他、`project.json` の変更の監視、PNG/JPG の入出力、時計。
- `crates/paint-web`: ビルド済みの画面をバイナリ埋め込みし、閲覧専用・SSE 配信・Host と Origin の許可リスト検証を行う。
- `crates/paint-cli`: `paint` 単一バイナリのエントリポイント。NDJSON 出力、`--dry-run`。全体を組み立てる。
- `web/`: 画面のソース（React + TypeScript + Tailwind CSS、Atomic Design）。
- 将来の任意拡張: `ai-inpaint` 等の feature 枠のみ予約し、既定ビルド（`default = []`）には含めない。

## 4. 数値精度・座標規約・色空間・決定論の契約

| 領域 | 仕様 | 備考 |
|---|---|---|
| 座標・幾何 | f64（kurbo 互換の閉曲線・BBox） | Canvas ⇄ Viewport 往復誤差 1e-9 以下。マスクは f64 で持ち、合成の直前に f32 にする |
| 画素の中心 | `(x + 0.5, y + 0.5)` | 全操作で統一 |
| offset の符号 | コピー元 = コピー先 + offset | Phase 1 は整数のみ |
| viewport_to_canvas | 原点は `padded_bbox` の左上 | `canvas_x = origin_x + viewport_x / scale_x`, `canvas_y = origin_y + viewport_y / scale_y` |
| feather の単位 | ガウスの σ（px） | ぼかしは半径 `ceil(3σ)` で打ち切り、その外のマスク値は厳密に 0 とする |
| 拡大縮小の計算 | リニア・premultiplied（`--place` / `view` 共通） | 結果を [0.0, 1.0] に収めて（clamp）から straight に戻す |
| 描画マスク生成 | f64 の面積計算の自作（被覆率のみ） | 8bit の被覆率では 50% の境目が決められないため。8bit RGBA Pixmap を直接の最終色バッファにしない |
| 演算と確定の丸め | 合成は f32 リニア、結果確定は sRGB 8bit | 各操作の結果は straight alpha の sRGB 8bit RGBA に丸めて確定する。`apply` の中でも 1 操作ごとに丸める。次の操作は確定した 8bit のみを入力にする |
| 色調整・スポイト | OKLab（`pick` で取得） | 非 sRGB（Display P3 等）の入力は警告を出す（色は変換しない。5 章） |
| 数学・乱数 | libm 固定、乱数は ChaCha8 | 入力画像・外部PNGは `.paint/blobs/` へ複製し、再生はパスではなく BLAKE3 ハッシュで参照（空のディレクトリでは `--blobs` の場所から取り込む） |
| リプレイ合格基準 | 同環境: 完全一致 / 別環境: ゴールデンテストの操作列で各ch ±1 以内 | `--region` 外（+半径 `ceil(3σ)` 外）のピクセル差分は 8bit 出力後 0 |

- `init` 時は JPG 等の EXIF 回転を反映し、デコード後の画素をハッシュして `.paint/blobs/` へ確定する（デコーダ版差の影響を遮断）。
- `log.ndjson` の先頭ヘッダに、形式バージョン・アプリバージョン・入力画像ハッシュ（BLAKE3）を記録する。
- `checkpoint` および `rollback` も `log.ndjson` に 1 操作として追記する（別環境で `rollback cp-0001` を再生可能にするため）。既存のチェックポイントは消さず新 ID を振る。
- ログの op の行は、`checkpoint` が `id`・`name`・`image`、`rollback` が `id`（新しい ID）・`restored_from`（戻し元）・`image` を持つ。

## 5. Phase 1 CLI サブコマンドとエージェント契約

| コマンド | 役割 |
|---|---|
| `paint init --from in.png` | 既存 PNG/JPG 画像からプロジェクト初期化（EXIF回転反映・画素確定・blobs/ 複製） |
| `paint view --bbox ... --scale ... [--max-side 1092] --sampling ...` | 拡大クロップ・viewport_id・scale_x/scale_y 出力（`.paint/views/` へ記録、project_revision 不変） |
| `paint pick x,y` | 指定座標の色（sRGB / Linear / OKLab）を返す |
| `paint region add --polygon ... --feather ...` | ぼかし付き範囲／マスク作成（内部 f64 保持、半径 `ceil(3σ)` 外は厳密に 0） |
| `paint patch --region r1 --from self --offset dx,dy` | ずらした領域（元 = 先 + offset）から複写 |
| `paint patch --region r1 --from external --path face2.png --place x,y,w,h` | 確定済み外部PNGを `.paint/blobs/` へ複製し、貼り先矩形へ Lanczos 固定（リニア・premultiplied → [0,1] → straight）で縮小/拡大して複写 |
| `paint fill --region r1 --color ...` | 範囲を単色で塗りつぶす |
| `paint checkpoint [name]` | 現在の状態をスナップショット保存（log.ndjson にも記録） |
| `paint rollback <cp_id>` | 指定チェックポイントへ戻す（履歴追記＋新 ID） |
| `paint diff --from <cp1> --to <cp2>` | 構造 Diff JSON ＋比較画像（before/after/absdiff/bbox）出力 |
| `paint apply ops.ndjson` | 複数操作を 1 プロセスで一括実行（1 操作ごとに 8bit 丸め確定、全部成功か全部なし） |
| `paint apply log.ndjson --blobs <元>/.paint/blobs` | 空のディレクトリでのリプレイ（必要な画像を `--blobs` からハッシュ検証して複製。丸めと原子性は上と同じ） |
| `paint export out.png` | 最終画像を sRGB 8bit PNG で書き出し |
| `paint serve [--port 8787] [--allow-host <ホスト[:ポート]>]...` | 閲覧専用 Web プレビュー起動（127.0.0.1 固定。7 章） |

### 共通契約・終了コード

| コード | 意味 |
|---|---|
| 0 | 成功 |
| 1 | 内部エラー（`diff` で `.paint/diffs` がリンクの場合、`serve` でポートを開けない場合を含む） |
| 2 | 引数エラー（clap 既定と同じ） |
| 3 | 対象なし（リプレイに必要な blob がない場合を含む） |
| 4 | 競合（ロック取得失敗 / 任意の `--expected-revision` 不一致） |
| 5 | 入力ハッシュ不一致 |

- エラーは JSON 形式で返す。
- 警告: `init` と `patch --from external` は、入力の画像が sRGB と確認できないとき、成功したあとに `{"warning": {"kind": "non_srgb", "message": "..."}}` を 1 行、標準エラーに出す（`patch` は `--dry-run` でも出す）。色は変換せず、終了コードと標準出力も変えない。
  - 見るもの: PNG は cICP → iCCP → sRGB → gAMA と cHRM の順、JPEG は ICC → EXIF の ColorSpace の順で、最初に見つかったもの。ICC は原色だけを見る。
  - RGB でない ICC（グレーなど）、壊れた ICC、展開すると 16MiB を超える iCCP は、確認できないとして警告する。
  - 何も書かれていない画像と、`apply` の再生では出さない。
- `--dry-run`: 実ファイル（`project.json` / `log.ndjson`）を変更せず、推定 bbox と対象タイル数のみ返す。
- `--expected-revision`: 任意の引数として残し、指定時に現在の `project.json` と一致しなければ終了コード 4 で弾く。
- `checkpoint --dry-run` は何も書かず、新しい ID と、画像全体の bbox・タイル数を返す。

### diff の出力と扱い
- `diff` は読み取り専用。`project.json`・`log.ndjson`・`blobs`・`project_revision` を変えない。
- 比較画像 `before.png` / `after.png` / `absdiff.png` / `bbox.png` を `.paint/diffs/<from>_<to>/` に出し、JSON にはパスを返す。同じ組を比べ直すと、同じ場所に同じ中身を書く。
- JSON の項目: 現在の `project_revision`、両側（`from` / `to`）の `checkpoint_id`・`project_revision`・`width`・`height`・`blob`、`size_changed`、`canvas`、`changed_pixels`、`bbox`（差が無ければ null）、`tiles`、`max_channel_diff`（r/g/b/a）、`regions`（added / removed / changed。ID で比べ、changed は多角形かぼかしが違うもの）、`images`。
- 大きさが違うときは、幅も高さも大きいほうの台紙に左上を合わせ、画像の外は透明 (0,0,0,0) として比べる。台紙が 512MiB を超えるときは終了コード 2。
- `--from` / `--to` に書けるのはチェックポイントの ID だけ。今の絵（`current`）との比較は、`paint serve` の画面と API だけで使える。

## 6. 拡大・認識（paint view）
- 拡大上限（`--max-side`）: 既定 1092（Claude の画像縮小上限による座標ズレを防止）。上限を超える場合は自動的に倍率を下げる。
- 出力寸法と実倍率（`scale_x` / `scale_y`）: 出力画像を整数 px に丸めるため、実際の倍率を JSON に返す。
- サンプリング: 1x〜2x は Lanczos 等（リニア・premultiplied で計算し [0,1] に収めて straight へ戻す）、高倍率（4x 以上）は最近傍（nearest）を選択可能にする。周囲のコンテキストパディング（`--context-pad`）に対応する。
- 座標正規化: viewport_to_canvas の原点は `padded_bbox` の左上。`canvas_x = origin_x + viewport_x / scale_x`, `canvas_y = origin_y + viewport_y / scale_y`。
- 記録先: 読み取り専用操作のため `.paint/views/vp-XXXX.json` と画像にのみ書き出し、`project_revision` は変更しない。

## 7. Web プレビューとセキュリティ（paint serve）
- バインドアドレス固定: 127.0.0.1 固定（`--host` は Phase 1 では設けない。LAN 公開事故を防ぎ、Tailscale Serve は 127.0.0.1 へ中継する）。
- ポート: `--port` で決める（既定 8787）。0 なら、空いているポートを OS が選ぶ。
- 起動: 待ち受けを始めると、`command` / `host` / `port` / `url` / `allow_hosts` を 1 行の JSON で標準出力に出す。プロジェクトが無ければ終了コード 3、ポートを開けなければ 1。
- 閲覧専用: 書き込み API を持たない。受け付けるのは GET と HEAD だけで、ほかは 405。`.paint/` には何も書かず、ロックも取らない（2 章）。
- DNS リバインディング対策: Host ヘッダを検証し許可リスト以外は 403 で拒否する。許可するのは `127.0.0.1:<ポート>`、`localhost:<ポート>` と、`--allow-host` の値だけ（大文字と小文字は区別しない）。
- `--allow-host`: Tailscale Serve 用。`<ホスト>` か `<ホスト>:<ポート>` を書き、何回でも付けられる。形が違えば終了コード 2。
- ほかのサイトからの読み取り対策: `Origin` が付いていれば、上と同じ許可リストのものだけを通す。`Sec-Fetch-Site` は `same-origin` と `none` だけを通し、`same-site` は許可リストの `Origin` があるときだけ通す。違えば 403。
- CORS: 許可ヘッダを付与しない。
- 返事に必ず付けるヘッダ: `Content-Security-Policy`（`default-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`）、`Cache-Control: no-store`、`Cross-Origin-Resource-Policy: same-origin`、`Referrer-Policy: no-referrer`、`X-Content-Type-Options: nosniff`。
- 上限: 同時の接続は 64、そのうち SSE は 8 まで（超えたら 503）。リクエストの先頭（ヘッダ）は 16 KiB・64 個・10 秒まで。
- 画面の作り: `web/` の React をビルドし、できたファイルをバイナリへ埋め込む。外部の CDN からは何も読み込まない。`web/dist` が無いときもビルドは通り（警告を出す）、画面の代わりに作り方の案内を出す。
- UI 機能: 通常表示（履歴を選んでその時点の絵を見る）、before/after ワイプ比較、変更 BBox の枠と変わった画素数の表示、拡大確認（64 倍まで。4 倍からは画素をそのまま見せる）。ワイプ比較は「現在」も選べ、後の既定は「現在」。開いたまま `paint` で書き換えると、SSE を受けて絵・枠・数が新しくなる。

### 読み取り API

| 道 | 返すもの |
|---|---|
| `/api/project` | 幅・高さ・`project_revision`・チェックポイントと範囲の一覧（JSON） |
| `/api/image?cp=<ID か current>` | その時点の絵（PNG） |
| `/api/diff?from=<ID か current>&to=<ID か current>` | `paint diff` と同じ比較の JSON（`command` と `images` は無い） |
| `/api/diff-image?from=...&to=...&kind=<before / after / absdiff / bbox>` | 比較画像 1 枚（PNG） |
| `/api/events` | SSE。`event: project` と `{"project_revision": N}` を、つないだ直後と、変わるたびに流す |

- 無い ID は 404、引数の抜け・重なり・形の違いは 400。エラーは JSON で返す。
- 比較は `.paint/diffs/` に何も残さない。

## 8. 検証・テスト設計

### 合格基準（Phase 1）
1. 座標変換: Canvas ⇄ Viewport の往復誤差 1e-9 以下（f64、scale_x / scale_y を使用）。
2. region 内外判定: 指定領域の内外判定（アンチエイリアス境界は被覆率 50% 以上を当たりと明示）。
3. マスク合成: `--region` 外（およびフェザー半径 `ceil(3σ)` 外）のピクセル差分が 8bit 出力後 0。
4. PNG 入出力: sRGB 8bit 書き出しで透過エッジの黒縁なし。
5. リプレイ再生: 空のディレクトリで `paint apply log.ndjson --blobs <元>/.paint/blobs` を実行（入力画像・外部PNGともハッシュ参照）。同環境完全一致・別環境はゴールデンテストの操作列で各ch ±1 以内。blob の欠落は終了コード 3、改変は終了コード 5 で止まること。

### Phase 1 完了の条件
次の 3 つを、Python なしで本 CLI だけで再現できること。
1. `9_retouch.py`: 余分な指を、布の写し貼りで消す
2. `10_retouch.py`: 床の指と、浮いた白い毛玉を消す
3. 顔の切り抜き → 外部で描き直し → `--place` で縮小して縁をぼかして戻す

## 9. 段階的ロードマップ
- Phase 1（PoC・レタッチ特化）: 本設計書 5 章の全コマンド＋上記 3 つの完了条件。
- Phase 1.5〜2 前半: `paint clone`（コピースタンプ、`--coord-space viewport` 対応）。別メモで詳細仕様化。
- Phase 2 後半〜3: `paint smudge`（指先ツール）、調整レイヤー（トーンカーブ/HSL/レベル/ぼかし）、必要に応じたタイルキャッシュ最適化。
- Phase 4: 本格ベクター編集（kurbo ベースのペン/3次ベジェ編集、回転後ヒットテスト・BBox、SVG 入出力、オフセット・ブーリアン演算 linesweeper 等）。
