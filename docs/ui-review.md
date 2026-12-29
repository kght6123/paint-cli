# 画面の差分のレビュー（UI Review）

PR で web/ の部品（Storybook の見本）の見た目が変わったとき、変わった画面を 1 つずつ見て、承認してからマージするための手順（ハーネス設計 §5）。外のサービスは使わず、GitHub Actions だけで動く。

## 何が起きるか
1. PR に push すると、`.github/workflows/ui-review.yml`（`UI Review capture`）が動く。
2. PR の元（base）と最新（head）の Storybook を作り、見本ごとに Chromium で撮って見比べる（`web/scripts/ui-review/`）。
   - 撮るのは、web/ の Storybook の見本だけ。人物の絵・名前は入らない。
   - 時計・タイムゾーン・言語・アニメーションは固定する。描画のぶれ（`UI_REVIEW_NOISE_PIXELS`＝既定 50 画素以下）は「変化なし」にする。
3. PR に、ボット（`github-actions[bot]`）が、変わった見本のチェックリストをコメントで書く。
4. 差分のページ（`UI Diff`）を、PR の Artifacts タブに載せる。同じページを、Actions の成果物 `ui-review-report`（zip、7 日）にも残す。
5. 全部のチェックが付くと、コミットの状態「UI Review」が成功になる（`ui-review-approve.yml` が付け直す）。

## 承認する人がすること
1. PR の Artifacts タブ（無ければ、Actions の成果物 `ui-review-report` の `report.html`）で、変わった見本の base・head・差分を見る。
2. 見た目の変化が意図どおりなら、ボットのコメントの、その見本のチェックボックスにチェックを付ける。意図と違うなら、PR のコードを直して push する（新しい push でも、見た目の指紋が同じ見本は、チェックを引き継ぐ）。
3. 全部の見本にチェックを付けると、状態「UI Review」が成功になる。
   - チェックが数えられるのは、書き込み・maintain・admin の権限がある人だけ。
   - 撮影に失敗した見本（エラー）は、承認できない。直して push し直す。
   - 見た目の変化が 1 つも無い PR（web/ を触らない PR を含む）は、承認の要らない成功（「見た目の変化はありません」）になる。

## 最初に人が設定すること（リポジトリの設定。ワークフローからは変えない）
- **必須チェックにする:** ルールセットかブランチ保護で、コミットの状態 `UI Review` を必須にする。ジョブ `UI Review capture` ではない（ジョブは、撮影が終われば、承認を待たずに成功になる）。
- **Workflow permissions:** Settings → Actions → General の「Workflow permissions」が読み取りだけだと、ワークフローの `permissions:` では超えられない。`pull-requests`・`statuses`・`issues` の書き込みを許す（ui-review の 2 本だけが、これを使う。ci.yml は読み取りだけ）。
- **Artifacts タブ:** Pull request artifacts は、2026-12-15 からのパブリックプレビュー。見る人はそれぞれ、Feature preview で「Pull Request Artifacts」を有効にする。無効でも、Actions の成果物とチェックリストのコメントで見られる（公開に失敗しても、チェックリストと状態は更新される）。
- **非公開リポジトリ:** Pull request artifacts を使うには、GitHub Pro か有料の組織プランが要る。
- **承認の workflow は main に入ってから動く:** `issue_comment` のワークフローは、既定のブランチのファイルだけが使われる。`ui-review-approve.yml` が main に入るまで、チェックを付けても状態は変わらない。

## 守っていること（安全）
- `pull_request_target` は使わない。フォークからの PR は動かさない（`head.repo.full_name == github.repository` のときだけ）。秘密の値は使わず、自動で作られる `GITHUB_TOKEN` だけを、公開の手順 1 つにだけ渡す。
- 承認の workflow は、PR のコードを取り出さず、既定のブランチの `web/scripts/ui-review` だけを使う。作者がボットのコメントだけを拾う。
- 使う Action は、コミットの SHA で固定している（`actions/checkout`・`setup-node`・`cache`・`upload-artifact`。新しく足したのは、ci.yml でも使っている `upload-artifact` だけ）。

## 手元で試す
```bash
cd web
# Storybook を、作業用のフォルダへ作る（web/storybook-static に作ると、JS ファイルの検査が落ちる）。
npx storybook build -o /tmp/ui-head
node scripts/ui-review/capture.mts --head /tmp/ui-head --out /tmp/ui-out          # base なし。全部「追加」
node scripts/ui-review/cli.mts render --report /tmp/ui-out/report.json --out /tmp/ui-out/report.html
```
base を足すときは `--base <別のコミットで作った Storybook のフォルダ>` を付ける。
