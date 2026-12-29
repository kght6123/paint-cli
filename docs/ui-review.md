# 画面の差分のレビュー（UI Review）

PR で web/ の部品（Storybook の見本）の見た目が変わったとき、変わった画面を 1 つずつ見て、承認してからマージするための手順（ハーネス設計 §5）。外のサービスは使わず、GitHub Actions だけで動く。

## 何が起きるか
workflow は 3 本あり、**PR の head のコードを動かすもの**と、**書き込みの権限を持つもの**を分けてある。

| workflow | いつ | 権限 | すること |
|---|---|---|---|
| `ui-review.yml`（`UI Review capture`） | PR に push したとき | 読み取りだけ（`contents: read`） | PR の head のコードで、merge-base（PR の枝が base から分かれた所。base の先頭ではない）と head の Storybook を作り、見本ごとに Chromium で撮って見比べ、結果（`report.json` と画像）を成果物 `ui-review-capture` に残す |
| `ui-review-publish.yml`（`UI Review publish`） | 撮影が終わったとき（`workflow_run`） | 書き込みあり | 既定のブランチのスクリプトだけで、成果物をデータとして検査し、チェックリストのコメント・Artifacts・状態を書く |
| `ui-review-approve.yml` | チェックリストのコメントが書き換わったとき | 状態の書き込みだけ | チェックを数え直し、状態「UI Review」を付け直す |

1. 撮影（`web/scripts/ui-review/capture.mts`）は、web/ の Storybook の見本だけを撮る。人物の絵・名前は入らない。時計・タイムゾーン・言語・アニメーションは固定する。
   - 比べる相手は、`git merge-base <base の先頭> HEAD` の結果（`report.json` の `baseSha` も同じ値）。PR を出したあとに base が進んでも、PR が触っていない変更は差分に出ない。求められないとき（履歴が浅いなど）は、撮影のジョブを失敗にして止める（checkout は `fetch-depth: 0`）。
   - 見本の id は、英数字で始まり、英数字と `_ . -` だけの 200 文字まで（`web/scripts/ui-review/story-id.mts`。撮影と検査が同じ決まりを読む）。合わない id があれば、撮る前に、どの id がなぜだめかを出して止める。
2. 見比べは、1 色（R・G・B・A）の差が 2 を超える画素を「違い」とする。違いの割合（違う画素 ÷ 全部の画素）が `UI_REVIEW_NOISE_RATIO`（既定 0.00001＝0.001%。800 × 600 の画像で約 5 画素）以下なら、描画のぶれ（ノイズ）として「変化なし」にする。1 文字の差し替えや細い枠の色の変化は、これを超えるので、変更として見つかる。ノイズにした見本の数は、チェックリストには出さないが、`report.json` の `noiseCount` と HTML に残る。
3. 公開は、成果物を検査してから行う（下の「守っていること」）。ボット（`github-actions[bot]`）が、変わった見本のチェックリストをコメントで書き、差分のページ（`UI Diff`）を PR の Artifacts タブに載せる。同じページは、Actions の成果物 `ui-review-report`（zip、7 日）にも残す。
4. 全部のチェックが付くと、コミットの状態「UI Review」が成功になる。

## 承認する人がすること
1. PR の Artifacts タブ（無ければ、Actions の成果物 `ui-review-report` の `report.html`）で、変わった見本の base・head・差分を見る。
2. 見た目の変化が意図どおりなら、ボットのコメントの、その見本のチェックボックスにチェックを付ける。意図と違うなら、PR のコードを直して push する（新しい push でも、head の画像の sha256（64 文字の 16 進）が同じ見本は、チェックを引き継ぐ。1 画素でも変われば別の画像なので、承認は外れる）。
3. 全部の見本にチェックを付けると、状態「UI Review」が成功になる。
   - チェックが数えられるのは、書き込み・maintain・admin の権限がある人だけ。
   - 撮影に失敗した見本（エラー）は、承認できない。直して push し直す。
   - 見た目の変化が 1 つも無い PR（web/ を触らない PR を含む）は、承認の要らない成功（「見た目の変化はありません」）になる。

## 最初に人が設定すること（リポジトリの設定。ワークフローからは変えない）
- **必須チェックにする:** ルールセットかブランチ保護で、コミットの状態 `UI Review` を必須にする。ジョブ `UI Review capture` ではない（ジョブは、撮影が終われば、承認を待たずに成功になる）。
- **Workflow permissions:** Settings → Actions → General の「Workflow permissions」が読み取りだけだと、ワークフローの `permissions:` では超えられない。`pull-requests`・`statuses`・`issues` の書き込みを許す（`ui-review-publish.yml` と `ui-review-approve.yml` だけが使う。撮影の `ui-review.yml` と ci.yml は読み取りだけ）。
- **Artifacts タブ:** Pull request artifacts は、2026-12-15 からのパブリックプレビュー。見る人はそれぞれ、Feature preview で「Pull Request Artifacts」を有効にする。無効でも、Actions の成果物とチェックリストのコメントで見られる（公開に失敗しても、チェックリストと状態は更新される）。
- **非公開リポジトリ:** Pull request artifacts を使うには、GitHub Pro か有料の組織プランが要る。
- **公開・承認の workflow は main に入ってから動く:** `workflow_run` と `issue_comment` のワークフローは、既定のブランチのファイルだけが使われる。`ui-review-publish.yml` と `ui-review-approve.yml` が main に入るまで、コメントも状態も付かない。

## 守っていること（安全）と、守れていないこと（限界）
公開リポジトリなので、PR から来る入力を信用しない前提で作ってある。

### 守っていること
- **PR の head のコードは、書き込みの権限なしで動かす。** Storybook のビルドと撮影（PR のコードが動く所）は、`ui-review.yml` の、読み取りだけ（`contents: read`）のジョブでだけ行う。書き込み用の鍵（`GITHUB_TOKEN` の書き込み）は、この workflow に無い。`actions/checkout` は `persist-credentials: false` で、トークンを残さない。
- **書き込むジョブは、PR のコードを取り出さず、動かさない。** `ui-review-publish.yml` と `ui-review-approve.yml` は、既定のブランチの `web/scripts/ui-review` だけを `sparse-checkout` で取り出す。`pull_request_target` は使わない。`workflow_run` を使うが、取り出すのは既定のブランチだけ。
- **成果物は「データとして」読み、中身を信用しない。** `validate.mts` が、`report.json` の形（項目の型・状態の 4 種）、大きさ（`report.json` 5 MiB、見本 2000 件、画像 1 枚 8 MiB、合計 40 MiB）、見本の id（英数字と `_ . -` だけ、200 文字まで、重複なし）、画像の場所（`images/<id>.<base|head|diff>.jpg` の形だけ。`..` や絶対のパス、ほかの項目の画像は不可）、画像そのもの（シンボリックリンクでないふつうのファイル、先頭が JPEG の印）を確かめる。通らなければ、状態「UI Review」を**失敗**にして止まり、コメントも Artifacts も書かない。知らない項目は読まない。
- **PR の番号と head の SHA は、成果物ではなく、`workflow_run` の出来事の値を使う**（PR の作者が書き換えられない）。形（番号は数字、SHA は 40 文字の 16 進）を確かめてから、API に渡す。公開の時点で、head が PR の今の head と違う（古い実行）なら、何も書かない。
- **表示は、必ずエスケープする。** HTML は `esc` を通し、外の読み込み・スクリプトを持たない。チェックリストの画面名は `&lt;` `&gt;` に替え、見本の id は `encodeURIComponent` で符号化して HTML コメントに入れる（`-->` や `<!-- story=... -->` そっくりの文字が、偽の項目にならない）。
- **承認する人の権限を確かめる。** チェックが数えられるのは、書き込み・maintain・admin の権限がある人だけ。コメントの作者がボットのものだけを拾う。
- **フォークからの PR は動かさない**（撮影は `head.repo.full_name == github.repository` のときだけ。公開も、同じ条件を見る）。秘密の値は使わず、自動で作られる `GITHUB_TOKEN` だけを使う。
- 使う Action は、コミットの SHA で固定している（`actions/checkout`・`setup-node`・`cache`・`upload-artifact`）。新しい Action は足していない。成果物の取り出しは、runner の `gh run download`。

### 守れていないこと（限界）
- **撮影の結果そのものは、PR の作者が作れる。** 撮影のジョブは PR の head のコード（Storybook のビルドと、`capture.mts` を含む `web/scripts/`）を動かすので、悪意のある PR は、本物と違う画像・「変化なし」の `report.json` を出せる（検査は、形と大きさを確かめるだけで、画像が本物かは確かめられない）。つまり、この仕組みが保証するのは「正しい形で、承認の手順を通った」ことで、「PR のコードが正直」なことではない。コード自体の確認（レビュー・`allow-config` などの PR の検査）は、人が行う。
- **状態の判定の材料は、成果物（PR のコードが作るデータ）そのもの。** 検査は形と大きさを見るだけなので、`stories: []` や、全部 `unchanged` の `report.json` を出せば、「見た目の変化はありません」の成功（承認の要らない成功）が付けられる。
- **承認の引き継ぎも、成果物の値に頼る。** `headHash`（画像の sha256）を、前に承認された値に偽れば、承認が引き継がれてしまう（実際の画像と合っているかは、確かめられない）。
- **`pull_request` では、PR 側の `ui-review.yml` が使われる。** 同じリポジトリに push できる人は、撮影の手順（`ui-review.yml` や `web/scripts/`）を書き換えて、偽の成果物を出せる。fork を動かさないのは、このためでもあるが、同じリポジトリの書き込み権限がある人には効かない。
- **承認（チェック）は、書き込み権限のある人なら通る。** PR の作者本人でも、自分でチェックして承認できる（作者以外の確認を求める仕組みは無い）。必要なら、ブランチ保護の「承認が必要なレビュー」と、必須チェックを併用する。
- **依存が乗っ取られた場合も同じ。** `npm ci` で入る依存（Storybook・Playwright など）や、Storybook のビルドが動かすコードが悪意を持てば、撮影のジョブで、偽の成果物を出せる（書き込みの鍵は無いので、公開の側で、形・大きさの検査までは守られる）。
- **書き込みの権限を持つのは、PR のコードを読み書きできる人だけ**（同じリポジトリのブランチの PR だけを動かすため）。ただし、そのブランチの作者は、`ui-review.yml` 自体を書き換えて撮影の結果を偽れる。`.github/` の変更は、`allow-config` ラベルと人の確認が必要。
- **検査の抜け:** 画像が JPEG の印で始まることは見るが、画像の中身が壊れている・極端に大きな縦横を持つことは見ない（大きさは、バイト数の上限だけ）。`gh run download` が成果物の zip を展開するときの、場所の安全さは、`gh` に任せている（取り出し後に、`validate.mts` が、シンボリックリンクと、`images/` の外のファイルを使わせない）。
- **公開前に PR が更新された**ときは、古い head の結果を書かない（何も書かずに終わる）が、その間、状態「UI Review」は付かないままになる。必須チェックにしていれば、新しい撮影が終わるまで、マージは止まる（安全側）。
- **公開（`ui-review-publish.yml`）は、main に入るまで動かない**（`workflow_run` の決まり）。入る前の PR では、撮影の成果物だけが残り、コメントも状態も付かない。

## 手元で試す
```bash
cd web
# Storybook を、作業用のフォルダへ作る（web/storybook-static に作ると、JS ファイルの検査が落ちる）。
npx storybook build -o /tmp/ui-head
node scripts/ui-review/capture.mts --head /tmp/ui-head --out /tmp/ui-out          # base なし。全部「追加」。ノイズの上限は UI_REVIEW_NOISE_RATIO
node scripts/ui-review/cli.mts render --report /tmp/ui-out/report.json --out /tmp/ui-out/report.html
```
base を足すときは `--base <別のコミットで作った Storybook のフォルダ>` を付ける。
