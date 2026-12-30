# ハーネス設計（作り方の決まり）

最終更新: 2026-12-29（検査、PRで見るもの、Dependabotを、mainの今の形に合わせた）

## 考え方
人はまず動きと見た目を見る。コードは、読みたいときに読める状態にしておく。

| 見るもの | 担当 | 方法 |
|---|---|---|
| 書式、静的解析、依存の向き、テスト、画素の一致 | 機械 | `./check.sh`（手元とCIで同じ） |
| 設計書とのずれ、見落とし、余計な変更 | AI（書いた側とは別） | 設計書の章番号を挙げて指摘する |
| 画面の差分、絵の仕上がり、仕様の変更 | 人 | PRのArtifactsタブとテスト結果 |

## 1. バック: クリーンアーキテクチャをクレートで縛る

```
crates/
  paint-domain    画素の計算、Op、プロジェクトの状態。自作のほかのクレートに依存しない
  paint-usecase   1コマンド1ファイル。外とのやり取りはtraitで宣言する
  paint-infra     ファイル保存、ロック、変更の監視、PNG、時計。traitの実装
  paint-web       閲覧用のHTTP。読み取りのusecaseだけを呼ぶ
  paint-cli       引数とJSON出力。全部を組み立てる場所

paint-cli ──→ paint-web ──→ paint-usecase ──→ paint-domain
    ├───────→ paint-infra ─────┤
    └──────────────────────────┘
```

- `paint-cli` は `paint-usecase` を直接使ってよい。コマンドの呼び出しと、エラーの種類を終了コードに変えるため
- `Cargo.toml` に書いていないクレートは使えないので、逆向きの依存はコンパイルエラーになる
- `paint-domain` が使ってよい外部のクレートは、`tiny-skia` や `libm` のような計算だけのもの。ファイルや通信に触れるものは入れない
- `cargo metadata` で依存の一覧を許可表と比べるテストを置く。`paint-domain` の外部のクレートも、この表で見る
- traitは「保存」「時計」「変更の監視」など、外とのやり取りだけに絞る
- `paint serve` が使う `project.json` の監視は、traitを `paint-usecase`、実装を `paint-infra` に置き、`paint-cli` が `paint-web` へ渡す。`paint-web` は `paint-infra` を知らないまま
- CLIも `apply` もリプレイも、`paint-domain` の同じ関数を通る
- #196（ヘキサゴナル）の小さな実践も兼ねる

## 2. フロント: Atomic Designをリンターで縛る
React + TypeScript + Tailwind CSS + Vite Plus + Storybook。土台の設定は `private-ai-library` を写し、StyleXの部分だけTailwindに替える。

```
web/src/
  components/atoms/        ボタン、色見本
  components/molecules/    拡大率の操作、履歴の1行
  components/organisms/    キャンバス、履歴の一覧
  components/templates/    画面の配置
  pages/                   データの取得と、テンプレートへの受け渡し
  hooks/                   共通のreducer、SSEの購読
```

- 使えるのは自分より下の段だけ。`no-restricted-imports` を段ごとに設定し、エラー文に直し方を書く
- APIを呼んでよいのは `pages` だけ
- 部品には必ずストーリーを付ける。無ければCIを落とす

### TypeScript
- `strict: true`、`allowJs: false`
- **JSのファイルは作らない。** `.js` / `.jsx` / `.mjs` / `.cjs` がリポジトリにあればCIを落とす。設定もスクリプトも `.ts` / `.mts` で書き、Nodeでそのまま動かす
- `pr-ui-review` スキルの `.mjs` は、型を付けた `.mts` に直して `web/scripts/ui-review/` に置いた。PRの結果をまとめるスクリプトも `web/scripts/` の `.mts`
- Oxlintの自作ルールはTypeScriptで書き、`web/lint/paint-plugin.ts` に置く。`import()` と `require`、`window.fetch` のような呼び方、`<Context.Provider>` を止める
- Oxlintでできない検査（JSのファイル、検査を黙らせるコメント、ストーリーの有無、部品の中の順番）は、`web/checks/` の `.mts` のスクリプトにする
- ビルドでできるJSはコミットしない

### CSS
- **Tailwind CSS（v4）だけで書く。** `@tailwindcss/vite` を使い、`tailwind.config.js` は作らない
- 色や余白の独自の値は、CSSファイル1つの `@theme` にまとめる
- `w-[13px]` のようなその場の値と、`style` 属性は避ける。拡大率やワイプの位置のように、動かすたびに変わる値だけ `style` を使ってよい
- クラスの並び順はフォーマッターにそろえさせる

### Reactの書き方

| 禁止 | 代わり |
|---|---|
| `useState` | 画面に出る値は `useReducer`。画面に出ない値（ドラッグの開始位置、DOMなど）は `useRef` |
| `useEffect` / `useLayoutEffect` / `useInsertionEffect` | 計算で出せる値は描画中に計算。操作の結果はイベントの中。SSEの購読は `useSyncExternalStore`。DOMへの接続は後片付けを返す `ref` |
| `useEffect` での読み込み | `use` + `Suspense` |
| `useContext` | `use` |
| `useMemo` / `useCallback` / `memo` | React Compilerに任せる |
| `forwardRef` | `ref` を普通のpropsとして受け取る |
| `React.useState` のような書き方 | 名前を指定した読み込みだけにする |

- `useRef` の値は変えても描き直されない。画面に出る値を `useRef` に入れない、描画中に `ref.current` を読み書きしない
- フォームや送信が出てきたら `useActionState` / `useOptimistic` / `useTransition` を使う
- 書くAIが禁止に何度も当たらないよう、`docs/react-guide.md` にひな形を先に置く。中身は、SSEを購読するフック（`useSyncExternalStore`）と、それを使う部品1つ（`useReducer` と `use`）。本物のコードは `web/src/hooks/useEventSource.ts` と `web/src/components/organisms/EventLog.tsx` で、検査を通っている

## 3. テスト

| | ユニット | E2E |
|---|---|---|
| バック | `paint-domain` の計算、`paint-usecase`（保存をメモリに差し替え） | 本物の `paint` を空のフォルダで動かし、`init` → 加工 → `export` の画素と終了コードを見る |
| フロント | 関数とreducerはVitest、部品はStorybookの操作テスト | Playwrightで、本物の `paint serve` を開いて操作する（`web/e2e/`） |

- **テストの名前は全部日本語で書く。** 例: `fn 範囲の外の画素は変わらない()`、`test('履歴を選ぶと、その時点の絵に替わる', ...)`
- Rustの関数名には空白と「、」が使えず、数字で始められない
- 日本語を含まない名前は落とす。Rustは自作のチェック、フロントはOxlintの `vitest/valid-title`
- フロントのE2Eは偽のサーバーを使わない。数は少なくする。今は「開く」「拡大する」「履歴を切り替える」「ワイプで比べる」「変更範囲が出る」「現在と比べる」など

## 4. 縛るルール

| | フォーマッター | 静的解析 |
|---|---|---|
| Rust | `cargo fmt` | `cargo clippy --all-targets -- -D warnings` |
| フロント | `vp fmt --check` | `vp check`（型の検査も入り、警告も失敗にする） |

`paint-domain` では、`f32::powf` / `sin` / `exp` など（代わりに `libm`）と、ファイル・現在時刻・環境変数（代わりに `paint-infra`）を禁止する。全体で `unsafe` と、テスト以外の `unwrap` を禁止する。

### 宣言を先頭に固める（RustもReactも同じ形）
1つの関数を「宣言 → 実行 → 返す」の3つのかたまりにする。

```rust
fn fill(input: Input, store: &impl Store) -> Result<Output> {
    // 1. 宣言: 要る値をここで全部そろえる
    let project = store.load()?;
    let mask = region_mask(&project, &input.region)?;
    let image = fill_color(&project.image, &mask, input.color);

    // 2. 実行: 外に書き込む
    store.save(&image)?;

    // 3. 返す
    Ok(Output::from(image))
}
```

- 「実行」は、ファイルへの書き込みや、引数で受け取った絵の描き換えのように、**関数の外を変える処理**のこと。その後ろに `let` / `const` を置かない。後から値が要るなら、関数を分ける
- 読み込み、計算、`match` や `if` での値の組み立て、条件に合わなければすぐ返す行は、宣言のかたまりに入れてよい
- その関数の中で作った変数だけを変える処理（配列に足していくループなど）も、宣言に入れてよい
- `{ }` ごとに数える。ループの中は、ループの中だけで「宣言 → 実行」になっていればよい
- 値を入れずに名前だけ先に並べる書き方（`let x;`）は禁止
- Reactの部品は、フック → 計算した値 → イベントの関数 → JSX の順
- ファイルの中は、読み込み → 定数 → 型 → 関数 の順
- テストは対象外
- 方法: ファイルの中の順番はclippyの `arbitrary_source_item_ordering`（`source-item-ordering = ["module"]`）と `items_after_statements`。関数の中は既製のルールが無いので、RustもReactも小さな自作チェックにする。値を受け取らない文を「実行」とみなし、関数の中で作った変数だけを変える文は除く
- 今あるもの: Rustは `tools/paint-check` が「宣言 → 実行」まで見る。フロントは `web/checks/component-order.mts` が、部品の中の順番と `let x;` だけを見る

### 抜け道と手抜きを止める

| 止めること | 方法 |
|---|---|
| 検査の設定を緩める（下の「検査の設定として守るもの」） | 触ったPRはCIを赤にし、人がラベル `allow-config` を付けたときだけ通す |
| その場で検査を黙らせる（`#[allow]`、`oxlint-disable`、`@ts-ignore`、`any`） | 禁止。どうしても要るRustは、理由つきの `#[expect]` だけ |
| テストを消す・飛ばす（`#[ignore]`、`.skip`、`.only`） | 禁止。テストの数が減ったPRも、人のラベル `allow-test-decrease` が要る |
| 書きかけ・消し忘れ（`todo!`、`dbg!`、`console.log`） | 禁止 |
| 大きすぎる関数とPR（関数60行、PR 300行） | 超えたら赤。PRは人のラベル `allow-large-pr` で通せる |
| 危ない・使えないライブラリ | `cargo-deny` で脆弱性、ライセンス、同じクレートの版の重複、取得元を見る（設定は `deny.toml`。CIだけで流す）。新しい依存を足すPRは、人のラベル `allow-new-dependency` が要る |
| テストが通るだけで何も確かめていない | `cargo-mutants` で、変えた行をわざと壊してもテストが落ちるか見る。CIがPRごとに流し、結果をジョブのサマリに載せるだけで、赤にはしない |
| 「できました」と言って確認を飛ばす | Claude Codeのフックで、終わる前に `./check.sh` を必ず流す（まだ入れていない） |

- 本当の壁はCI。フックはClaude Codeでしか効かず、編集の禁止もシェルのコマンドで抜けられる
- わざと違反したコードを用意し、検査がちゃんと赤になるかを確かめる。Rustは `tools/paint-check/tests/`、フロントは `web/tests/violations/` に置く

検査の設定として守るもの（PRの見張り `pr-guard` が、マージ先のブランチの検査を使って見る）:

- Rust: `clippy.toml`、`rustfmt.toml`、`rust-toolchain.toml`、`deny.toml`、`deps-allowed.toml`、`.cargo/config.toml`、`Cargo.toml` の `[lints]` / `[patch]` / `[replace]` / `[profile]`、`tools/paint-check/`
- フロント: `web/vite.config.ts`、`web/tsconfig.json`、`web/e2e/vitest.config.ts`、`web/lint/`、`web/checks/`、`web/.storybook/`、`web/tests/violations/`、検査そのもののテスト（`web/tests/` の `lint-violations` / `checks` / `order` / `pipeline` の `.test.ts` と `tree.ts`）、`web/package.json` の `scripts` や `engines` など
- 共通: `check.sh`、`.github/`、`tests/golden/`、`acceptance.json` の `passes` 以外

`./check.sh` は次の順で流す。基準は、CIで成功した回の秒数（`./check.sh` が最後に出す数）の中央値が1分以内であること（2026-12-29 決定）。2026-12-29の48回は中央値が48秒で、44回は1分以内、4回は61〜67秒だった。手元のMacでは117〜140秒かかるが、基準には入れない。

1. 書式（`cargo fmt`、`vp fmt`）
2. 画面のビルド（`vp build`）。`paint` に埋め込むので、Rustのビルドより先
3. 静的解析（`cargo clippy`、`vp check`）
4. 自作チェック（`paint-check`、`web/checks/`）
5. テスト（`cargo test`、`vp test`）。`paint` を動かすバックのE2Eも、ここに入る
6. ゴールデン画像（`cargo test -p paint-cli --test golden`）。`tests/golden/` の見本15個の操作列を本物の `paint` で動かし、`expected.png` と各チャンネル±1以内で比べる。この比較は5では飛ばす。置き方と直し方は `docs/golden-images.md`

CIのジョブ（`check` のほかは、CIだけで流す）:

| ジョブ | すること | 動くとき |
|---|---|---|
| `check` | `./check.sh` と同じ | PRとmain |
| `storybook` | Storybookのビルドと操作テスト | PRとmain |
| `e2e` | 本物の `paint serve` をChromiumで開く | PRとmain |
| `deny` | `cargo-deny` | PRとmain |
| `pr-guard` | 検査の設定、大きさ、新しい依存、テストの減り | PR |
| `mutants` | 変えたRustの行への `cargo-mutants`。赤にしない。40分で打ち切る | PR |
| `UI Review capture` | 画面の撮影と見比べ（5章） | PR |

`cargo-deny` と `cargo-mutants` は、版とSHA-256を固定した公式のバイナリをCIで取る。手元には入れなくてよい。

## 5. PRで見るもの
3つのページを作る。

| ページ | 中身 | 見る場所 |
|---|---|---|
| 画面の差分 | Storybookを変更前と後で撮影して見比べる。変わった画面ごとに、ボットのコメントでチェックを付けて承認する | PRのArtifactsタブと、Actionsの成果物 `ui-review-report` |
| 絵の差分 | ゴールデン画像の見本 / 今の出力 / 差分。比較が落ちたときだけ作る | `check` ジョブのサマリと、成果物 `golden-report` |
| テスト結果 | `./check.sh` で流したテストの成功・失敗の一覧（JUnit形式も付ける） | `check` ジョブのサマリと、成果物 `test-report` |

画面の差分の決まり（手順と限界は `docs/ui-review.md`）:

- workflowは3本。PRのコードを動かす撮影（`ui-review.yml`）は読み取りの権限だけにし、書き込みの権限を持つ公開（`ui-review-publish.yml`）と承認（`ui-review-approve.yml`）は、mainのスクリプトだけを動かす
- 比べる相手は、PRの枝がbaseから分かれた所（merge-base）
- 違う画素が全体の0.001%以下なら、描画のぶれとして「変化なし」にする
- 全部にチェックが付くか、変わった画面が無ければ、状態「UI Review」が成功になる。チェックを数えるのは、書き込みの権限がある人の分だけ
- 撮影の結果はPRのコードが作るので、本物の画像かどうかまでは確かめられない。フォークからのPRでは動かさない

PRの説明は固定の4点: できるようになったこと（3行以内）、実行したコマンド、設計書のどの章か、`acceptance.json` のどれが通ったか。

- Pull request artifactsはパブリックプレビューで、見る人がFeature previewで有効にする。無効でも、Actionsの成果物とチェックリストのコメントで見られる
- マージを止めるには、状態「UI Review」とCIのジョブを必須チェックにする（リポジトリの設定で、人が決める）。非公開リポジトリではGitHub Proか有料の組織プランが要る

## 6. コードを読めるように（RustもReactも）
`syntax-comments` スキルを毎回のPRで使う。

- 初めて出る書き方は詳しく、2回目からは短く、行の上に書く
- 対象はRust、TypeScript/React、Tailwindのクラス、ワークフローなどの設定ファイル
- `docs/rust-guide.md` と `docs/react-guide.md` に、読む順番と記号の表を置く
- Reactの新しい書き方は、昔の何の代わりかも書く
- コードとコメントはコミットを分ける
- 難しい書き方（複雑なライフタイム、自作マクロ、凝ったジェネリクス）は避け、使うならPRに理由を書く

## 7. アップデートに追従する（Dependabot）
設定は `.github/dependabot.yml`。

- 週1回（月曜）、Cargo・npm・GitHub Actionsを見る
- マイナーとパッチは1つのPRにまとめ、メジャーは分ける。Storybook関係とTailwind関係は、それぞれ1つの組にする
- 公開から7日待ってから上げる。セキュリティの更新は待たない
- `Cargo.lock` と `package-lock.json` を入れ、Rustの版は `rust-toolchain.toml` で固定する
- CIのActionは、コミットのSHAで固定する。上げるPRは `.github/` を触るので、ラベル `allow-config` が要る
- テストが全部通り、画面も絵も変わらなければマージしてよい。自動マージは最初は入れない

## 8. 受け入れ条件と役割
- `acceptance.json` に合格基準を並べ、最初は全部 `"passes": false`。実装側が変えてよいのは `passes` だけ
- 新しいゴールデン画像は、実装と別のPRで足す。実装の直しで今ある見本が変わるときだけ、直しと見本の更新を同じPRにする（分けると検査が通らないため）。PR本文に、変わった見本・理由・前と後の差（画素の数と、差の最大）を書き、人が前と後の絵を見て `allow-config` を付ける
- 人の承認が必ず要るのは、画面の差分、ゴールデン画像、設計書の変更、上の表でラベルが要るもの
- 流れ: Sonnet（高）で実装 → `check.sh` → Opus（低）でレビュー → 直し → 構文コメント → 人が見る
- レビューの往復は2回まで。同じ指摘が2回出たら、リンターかテストに変える
- 1PR = 1コマンドか1部品。300行の数え方から、コメントとテストは除く

## 置くファイル
`AGENTS.md`（地図だけ、100行以内）、`DESIGN.md`、`acceptance.json`、`check.sh`、`rust-toolchain.toml`、`deps-allowed.toml`、`deny.toml`、`crates/`、`tests/golden/`（見本の絵）、`tools/`（自作の検査）、`web/`（画面と、`web/scripts/` のPRの結果をまとめるスクリプト）、`docs/`、`.github/`

## やらないこと
文書を見回る常駐エージェント、品質スコア、複数ブラウザのE2E、カバレッジの目標値、重複コードと使っていないコードの検出（困ってから）

## 確かめたこと（2026-12-29、main）
- この組み合わせは動いていて、mainの `check` / `storybook` / `e2e` / `deny` の4つのジョブが通る
- PRでは `mutants` が4〜6分、`UI Review capture` が1分あまりで終わった
- Oxlintの設定とTypeScriptの自作ルール、`vitest/valid-title` での日本語の判定、Vite PlusでのReact CompilerとTailwindの組み合わせも動く
- 宣言の順番の自作チェックは、RustとReactの両方にある

## まだ確かめていないこと
- 変更の大きいPRで、`mutants` が40分に収まるか
- 画面が本当に変わったPRでの、チェックリストの承認の流れ
- 7日、300行、60行、往復2回、1分以内は、この規模に合わせた目安

## 参考
- [OpenAI: ハーネスエンジニアリング](https://openai.com/ja-JP/index/harness-engineering/)
- [Anthropic: Effective harnesses for long-running agents](https://www.anthropic.com/engineering/effective-harnesses-for-long-running-agents)
- [martinfowler.com: Harness engineering for coding agent users](https://www.martinfowler.com/articles/harness-engineering.html)
- [Harness Engineering Best Practices](https://nyosegawa.com/en/posts/harness-engineering-best-practices-2026/)
- [Claude Code・Codexの品質を守るハーネス設計5層](https://zenn.dev/yamato_snow/articles/claude-code-codex-harness-engineering)
- [Claude Codeのフック](https://code.claude.com/docs/en/hooks-guide)
- [React: You Might Not Need an Effect](https://react.dev/learn/you-might-not-need-an-effect)、[useRef](https://react.dev/reference/react/useRef)
- [Tailwind CSSをViteで使う](https://tailwindcss.com/docs/installation/using-vite)
- [Oxlintの自作ルール](https://oxc.rs/docs/guide/usage/linter/js-plugins.html)
- [cargo-mutants](https://mutants.rs/pr-diff.html)、[cargo-deny](https://github.com/EmbarkStudios/cargo-deny)
- [Dependabotの設定項目](https://docs.github.com/en/code-security/reference/supply-chain-security/dependabot-options-reference)
- [Pull request artifacts](https://blog.github.com/changelog/2026-12-15-pull-request-artifacts-public-preview/)
