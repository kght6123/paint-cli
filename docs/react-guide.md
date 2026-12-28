# React・TypeScript・Tailwind のコードの読み方

`web/` のファイルには、1行ずつ構文の意味をコメントで書いています。同じ書き方は、最初に出てきたところで詳しく説明し、2回目からは短くしています。上から順に読むと、前に出た説明を使って読み進められます。

## 読む順番

1. **web/mise.toml、web/.gitignore:** 道具の版をそろえる設定（`[tools]`）と、git に入れないもの。`#` のコメント、`node_modules/`（ライブラリ）、`dist/`（ビルドの出力）。
2. **web/vite.config.ts:** Vite Plus の設定。`import`（既定と名前つき）、`const`、`export default`、`{ }`（オブジェクト）、`[ ]`（配列）、アロー関数 `() =>`、`!値`、`lazyPlugins`。`lint` が Oxlint、`fmt` が書式、`test` が Vitest の設定。
3. **web/lint/rules.ts:** 禁止の一覧と、Atomic Design の段ごとの制限。`type`、`import type`、`as const`、`(typeof X)[number]`、`.map`、`.filter`、`...`（展開）、テンプレート文字列、`条 ? A : B`。
4. **web/lint/paint-plugin.ts:** 自作の Oxlint ルール。`defineRule`、`create` が返す「ノードの名前: 関数」、早めの `return`。`<Context.Provider>` を止める。
5. **web/src/main.tsx:** 画面の入口。JSX、部品（大文字で始まる関数）、`className` と Tailwind のクラス、`createRoot`、`StrictMode`、`throw`。
6. **web/index.html、web/src/styles.css:** HTML の骨組みと、Tailwind v4 の `@import 'tailwindcss'`、`@theme`（独自の色）。
7. **web/tests/lint-violations.test.ts:** 違反ファイルが全部赤になるかを確かめるテスト。`describe` / `test` / `expect`、`test.each`、`spawnSync`、`Record<K, V>`、`??`、`flatMap`、正規表現。
8. **（修正 1 回目）web/lint/rules.ts と paint-plugin.ts の足した部分:** フォルダ自体の読み込み（`'../molecules'`）を止める `folderPattern`、`window.fetch` を止める `no-restricted-properties`（`flatMap`）、`import('react')` と `require` を止める自作ルール（`ImportExpression`、`CallExpression`、`schema` と `options`、`as` で型を見なす）。テストは `[code, text]` のタプルの表で、エラー文まで照合する（`?.`、`exec`）。
9. **（修正 2 回目）web/lint/paint-plugin.ts の足した部分:** `import()` の中の式の無いテンプレート文字（`` import(`react`) ``）、`module.require` と `createRequire(...)(...)`、global の鎖（`window.navigator.sendBeacon`、`document.defaultView?.fetch`）、`const { fetch } = window`（`ObjectPattern`）を止める自作ルール `no-global-api`。AST の型は `ESTree`、鎖をたどる再帰、`new Set` と `.has`、`window['fetch']` の `Literal`。
10. **（その2）web/checks/files.mts、no-js.mts、no-suppress.mts、stories.mts:** 自作の検査。`readdirSync`、`new Set`、再帰（自分を呼ぶ関数）、`flatMap`、正規表現（`\.`、`(a|b)`、`$`）、`filter` / `map`、`find`、`?:`、引数の既定値。
11. **（その2）web/checks/run.mts:** 検査の入口。`process.argv`、タプルの型、分割代入（`([name, check]) =>`）、`process.exitCode`。
12. **（その2）web/checks/component-order.mts:** 部品の中の順番と `let x;` の禁止。`import ts from 'typescript'`（構文木）、`as const`、`type` と `readonly`、ユニオン型（`A | undefined`）、型ガード（`ts.isXxx`）、`?.`、`let`、`slice` / `findIndex` / `forEach`、ビット演算 `&`、`void 式`。
13. **（その2）web/check.sh、web/tests/tree.ts、checks.test.ts、order.test.ts、pipeline.test.ts:** 段ごとの入口（bash の `case`、配列、`"${command[@]}"`）と、わざと違反した木を一時フォルダに作って検査するテスト。`afterEach`、`Record`、`test.each`、`spawnSync`、`matchAll`。
14. **（その2・修正 1 回目）web/checks/files.mts、no-js.mts、no-suppress.mts、stories.mts、component-order.mts の足した部分:** 除外するフォルダの絞り込み（`SKIPPED_ANYWHERE` と `SKIPPED_AT_TOP`）、正規表現の `i`（大文字小文字を区別しない）、シンボリックリンクを名前だけ見る（`isSymbolicLink`）、ストーリーの中身の確認（`(?!default\b)` は「あとが default ではない」）、1 つの文に並ぶ宣言（`some`）、`export default` と `memo(...)` で包んだ部品（`ts.isExportAssignment`、`unwrap`）。テストは `symlinkSync` でリンクを作る。
15. **（その2・修正 2 回目）web/checks/component-order.mts、stories.mts、no-suppress.mts の足した部分:** `unwrap` が自分を呼んで、`memo(forwardRef(...))` の二重の包みをほどく（再帰）。ストーリーの名前つき export は、`(const|let|function|async\s+function|class)` の正規表現で、値の export だけを数える（`export type`・`export {}`・`export * from` は数えない）。`.TS`・`.Tsx` のような大文字の拡張子は、正規表現の `i` で見る。
16. **（その3）web/.storybook/、web/src/components/atoms/Button.tsx と Button.stories.tsx:** Storybook の設定（`StorybookConfig`、`mergeConfig`、`storybookTest`、`new URL('.', import.meta.url)`）、`Record<K, V>`、`Omit`、交差型 `A & B`、分割代入と `...props`、Tailwind の `disabled:`・`hover:`・`border-ink/30`。ストーリーは `satisfies Meta<typeof 部品>`、`StoryObj`、`fn()`（スパイ）、`play`（`async` / `await`、`within`、`getByRole`、`userEvent.click`、`expect`）。

17. **（その3）web/src/hooks/eventLog.ts、useEventSource.ts、web/src/components/organisms/EventLog.tsx、EventLog.stories.tsx、web/tests/event-source.test.ts:** ひな形（下の「ひな形」）。`readonly`、ユニオン型と `A | undefined`、型の絞り込み（`action.type === 'pause'`）、関数を返す関数の型（`() => () => void`）、`new Set<() => void>()`、`let x: A | undefined = undefined`、`useSyncExternalStore`、`use(Promise)` と `Suspense`、`useReducer`、`ReturnType<typeof f>`、`loaders` と `loaded`、`findByText` / `queryByText` / `waitFor`、`as`（型の指定）、`.some`、`+= 1`、`new Set(配列).size`（修正 1 回目）。

18. **（U1: 画面の埋め込み）web/check.sh の `build` の段と web/tests/pipeline.test.ts の足した部分:** `web/check.sh build` が `npx vp build` を流して `web/dist` を作る（`case` の 1 つの場合）。ルートの `check.sh` が、`cargo clippy` より前にこれを流し、Rust 側の `build.rs` が `dist` を読んで埋め込む。テストは、`script.indexOf(文)` で、文が出る位置の順番を比べる（`indexOf` は最初の位置、無ければ `-1`）。`(text: string) => …` は、文字を受け取るアロー関数。

19. **（U2: 閲覧の部品）web/src/hooks/viewer.ts、web/src/samples/sample.ts、web/src/components/molecules/HistoryItem.tsx、organisms/History.tsx・Canvas.tsx と、それぞれの .stories.tsx、web/tests/viewer.test.ts、styles.css の暗い配色:** `type` で形に名前を付ける（`readonly`、`string | null`、ユニオン `A | B`）、reducer（`(state, action) => 次の state`。同じ値なら同じ state を返す）、`unknown` と型の述語 `value is Record<string, unknown>`、`try / catch`、`.map / .filter / .at(-1)`、`[...配列].reverse()`（コピーして逆順）、テンプレート文字列。部品は props の分割代入、`aria-pressed`・`aria-label`、`<figure>` と `<img>`。Tailwind は `flex-col`・`gap-*`・`min-h-0`・`flex-1`・`object-contain`・`shadow-black/60`・`bg-accent/15`（色の濃さ）・`hover:`・`border-transparent`。ストーリーは `getAllByRole`・`toHaveAttribute`・`toHaveBeenLastCalledWith`・`getBoundingClientRect`、`decorators` で外側の箱を足す。Vitest は `test.each`・`toBe` と `toEqual` の違い。

20. **（U3: データの読み込み）web/src/hooks/projectLoader.ts、viewer.ts の `parseProject`、useEventSource.ts の `openEventSource`（`event: project` を受ける）、web/src/components/templates/ViewerLayout.tsx と、それぞれのテスト:** 判別つきユニオン（`{ kind: 'ok' } | { kind: 'error' }`。`kind` を調べると使える項目が決まる）、`Promise<T>` と `.then(成功, 失敗)`（失敗を投げずに値にする）、`new Map<K, V>()`（入れた順を覚える表。古いものから捨てる）、クロージャ（関数が、外の `cache` を覚えたまま使う）、分割代入の名前替え `{ a: b }`、型の述語、`unknown` を確かめてから使う。`ReactNode` で、はめ込む場所を props で受ける。Tailwind は `h-screen`・`justify-between`・`min-w-0`・`shrink-0`・`overflow-y-auto`。テストは `async` / `await`、`Array.from({ length })`、`as` で言い張る偽物、`new MessageEvent(...)`。

21. **（修正 1 回目: 失敗は覚えず読み直す）web/src/hooks/projectLoader.ts、web/tests/project-loader.test.ts:** 失敗の結果は、`retryMs` だけ同じ約束を返したあと、表から消して購読者に知らせる（`setTimeout(関数, ミリ秒)`、`version += 1`）。`createThrottledFetch` は、取得を `intervalMs` あけて 1 つずつにし、待つ間の呼び出しを 1 回にまとめる（`shared ??= ...`、`new Promise<void>((resolve) => setTimeout(resolve, wait))`、`Math.max`、`Date.now()`）。`async` / `try` / `catch` / `await`、項目名の後ろの `?`、分割代入の既定値、`new Set<型>()`、購読の入れ物（`subscribe` は「やめる関数」を返す）。テストは `vi.useFakeTimers()`、`advanceTimersByTimeAsync`、`vi.fn<() => void>()`、`Promise.all`、`void 式`。

22. **（修正 2 回目: 取得を 1 本ずつにする）web/src/hooks/projectLoader.ts の `createThrottledFetch`、web/tests/project-loader.test.ts:** 走っている取得の約束（`running`）が終わってから次を始める（`running.then(begin)`）。待っている取得（`waiting`）は、まだ始まっていない間だけ共有し、取得を始めるときに空にする。待ち時間が 0 のときはタイマーを使わずに始める（`if (ms === 0) return start();`）。`let running: Promise<ProjectResult | void> = Promise.resolve()` は、最初は「終わっている約束」。テストは、`[] as number[]`、`Math.max`、`toEqual([0, 300])`。

23. **（U4: ProjectPage）web/src/pages/api.ts、ProjectPage.tsx、ProjectPage.stories.tsx、main.tsx:** `async function` と `await fetch(...)`（API を呼んでよいのは pages だけ）、`throw new Error`、`response.ok`。部品は `use(loader.load(版))`（版が変わると新しい Promise になり、現在の絵を読み直す）、`useDeferredValue`（読み込み中の間、古い画面を残す）、`useReducer`、`result.kind` で分ける早めの `return`、`checkpoint?.width ?? project.width`、props の既定値 `resolveImage = imageUrl`（ストーリーで見本の絵に差し替える）。入れ物と読み込みは、部品の外（`main.tsx` の一番上）で 1 回だけ作る。ストーリーは、偽の SSE を流して「選ぶと絵が替わる」「変更を受けたら履歴と現在の絵が更新される」「履歴の絵を見ている間は替わらない」「読み込み中」「失敗」を確かめる（`ReturnType<typeof 関数>`、`new Promise(() => {})`）。SSE は `event: project` の名前つきの出来事（ひな形の `onmessage` では受けられない）。（修正 1 回目）`useSyncExternalStore(loader.subscribe, loader.getVersion)` は、返す値を使わず、失敗を捨てたとき部品を描き直すきっかけにだけ使う（`useEffect` は使わない）。ストーリーは、`createFixture` の第 2 引数で `LoaderOptions` を渡し、`Object.assign(fixture, { log })` で道具に項目を足し、`for (const x of [...])` で知らせを間をあけて流し、`toBeLessThan` で取得の回数を確かめる。

24. **（V1: ワイプの舞台）web/src/hooks/wipe.ts、stage.ts、useWipeDrag.ts、web/src/components/molecules/Stage.tsx、organisms/WipeStage.tsx と、それぞれのストーリーとテスト:** `switch (action.type)` と `case`（種類ごとの行き先。`case` の中の `const` は `{ }` で囲む）、`Math.min` / `Math.max` で割合を収める、`Record<string, number>` の表を `moves[key]` で引く（無ければ `undefined`）、`CSSProperties` と `style`（境目のようにドラッグで変わる値と、絵の縦横比のようにクラスで書けない値だけ）、`useRef`（画面に出ない値。つかんだ位置のずれ）、`PointerEvent` / `KeyboardEvent`、`setPointerCapture`（ポインターが外へ出ても動きを受け続ける）、`getBoundingClientRect()`、名前が `use` で始まる自作のフック、`{...drag}`（属性をまとめて渡す）、`role="slider"` と `aria-valuenow`。Tailwind は `absolute inset-0`・`pointer-events-none`・`select-none`・`-translate-x-1/2`・`touch-none`・`focus-visible:ring-2`・`[container-type:size]`（クラスで項目を直接書く）。CSS の `cqw` / `cqh`（`container-type: size` の箱の幅・高さの 1%）で、絵を縦横比を保って舞台に収める。ストーリーは `userEvent.pointer`（押す・動かす・離す）と `userEvent.keyboard`。

25. **（V1 修正 1 回目: 大きさが違う 2 枚）web/src/hooks/stage.ts の `Size`・`canvasOf`・`layerStyle` と `fitStyle` の 0 の扱い、hooks/wipe.ts の `PageUp` / `PageDown` と `wipeText`、components/organisms/WipeStage.tsx、そのストーリーとテスト:** 2 枚の大きさが違うときは、引き伸ばさず、DESIGN §5 の diff と同じ決まりで重ねる（台紙 = 幅も高さも大きいほう、左上を合わせ、足りない所は透明）。台紙の大きさは `Math.max`、絵は `left: 0; top: 0` と、台紙に対する割合の `width` と `height`（`style`）で置く。前の絵を切り取る `clipPath` は、台紙いっぱいの覆いに掛ける（絵が小さくても、境目は台紙の割合）。`Number.isFinite(割り算の結果)` は、0 で割った `Infinity` と `NaN` を見分ける（`Infinity * 100cqh` は無効な CSS）。`aria-valuetext` は、スライダーが読み上げる文。`PageUp` と `PageDown` は、矢印の 2 倍（10%）動かす。ストーリーは、`Demo` の props を `args` で替える（`Sizes`）、`el.style.width`、`toBeCloseTo(値, 0)`。

26. **（V1: ワイプで比べる画面）web/src/hooks/wipe.ts の `compareOptions`、web/src/components/molecules/CheckpointSelect.tsx、organisms/ComparePanel.tsx、templates/ViewerLayout.tsx の `actions`、web/src/pages/ProjectPage.tsx の `WipeView` と `ProjectView`、それぞれのストーリーとテスト:** `<select>` と `<option>`（`value` と `onChange`、`event.target.value`）、分割代入の rest（`{ a, b, ...rest }` と `{...rest}` で残りを渡す）、`a ?? b ?? c`、`.at(-1)?.id`、`({ ... })`（オブジェクトを返すアロー関数）、`[{ ... }, ...配列]`、`Dispatch<操作の型>`、`actions = null`（書かなかったときの既定値）、`aria-pressed` と `disabled`。見る絵と、ワイプの状態は、読み込みの失敗をまたいで覚えておくため `ProjectBody` が持ち、`ProjectView`（読み込めたときの画面）へ渡す。ストーリーは `userEvent.selectOptions`、`toHaveValue`、`toBeDisabled`、`toHaveBeenCalledWith`。

27. **（V1b 修正 1 回目: 消えたチェックポイントが選ばれたまま）web/src/hooks/wipe.ts の `chooseCompare` と `pictureSize`、web/src/pages/ProjectPage.tsx の `WipeView`、components/organisms/ComparePanel.tsx の `beforeSize` と `afterSize`:** 選んでいる id が履歴に残っているかを `some` で確かめ、消えていたら選択を外して初めの状態（前は最新のチェックポイント、後ろは現在）に戻す。`wipe` の状態そのものは書き換えない（描くときだけ読み替える）ので、履歴が戻ってくれば、選び直しなしで続けられる。`const { before, after } = 関数()` は、返ってきたオブジェクトから 2 つの項目を取り出す。絵の大きさは、`pictureSize(project, id)` で 1 枚ずつ求め、`WipeStage` に `beforeSize` と `afterSize` として渡す（大きさが違っても、引き伸ばさない）。

28. **（V1b 修正 2 回目: 下に出す大きさ）web/src/components/organisms/ComparePanel.tsx、web/src/components/molecules/CheckpointSelect.tsx:** 下に出す大きさは、2 枚を重ねる台紙の大きさ（`canvasOf` = 幅も高さも大きいほう）。後ろの絵の大きさだけを出すと、前のほうが大きいとき、舞台の大きさと合わない。`import { canvasOf, type Size } from '...'` は、値の `canvasOf` と、型だけの `Size` を、1 行で読む書き方（`type` を付けた名前は、実行時には消える）。ストーリーは、前を 640×100、後ろを 320×200 にして、下に 640×200 が出ることを確かめる。

29. **（V2: 変更範囲の枠）web/src/hooks/diff.ts、diffLoader.ts、web/src/components/atoms/BboxFrame.tsx、organisms/WipeStage.tsx と ComparePanel.tsx の `overlay` / `note`、web/src/pages/api.ts の `fetchDiff`、ProjectPage.tsx の `DiffFrame` / `DiffNote` / `diffParts`、それぞれのストーリーとテスト:** 型の述語（`value is Bbox`）と `.every`、`Array.isArray`、`x?.kind`（無ければ `undefined`）、入れ子の `条件 ? A : 条件 ? B : C`、`new Map<K, V | undefined>()`（値が `undefined` = 取得中）と `.has` / `.get` / `.set` / `.delete`、`new Set<() => void>()` と `forEach`、クロージャで入れ物の中に結果を閉じ込める、`useSyncExternalStore(subscribe, () => peek(...))`（見るだけで取得が始まり、届いたら知らせて描き直す）、`{...オブジェクト}`（項目を props として全部渡す）、`encodeURIComponent`、割合（%）で位置と大きさを決める `style`。Tailwind は `border-2`・`border-dashed`・`border-amber-300`・`pointer-events-none`。`/api/diff` の `regions` は、数でなく領域の id の並び（`added`・`changed`・`removed`）。比べた結果は `use` + `Suspense` でなく `useSyncExternalStore` で読む（ストーリーを順に流すと、`Suspense` の再描き直しが届かず止まることがあったため。止まる原因は、まだ調べていない = 未解明）。失敗の読み直しは、接続の失敗と 5xx だけを、間隔を倍にして 3 回まで行い、4xx と、形が違う答えは読み直さない（`httpError(メッセージ, status)` で `status` を持つ `Error` を作り、`'status' in error` で調べる）。読み直す間も、失敗の結果は表に残す（`undefined` に戻さないので、表示がちらつかない）。枠は `border` でなく `outline`（`outline-2 outline-dashed`）にして箱の外側に描き、小さい変更範囲でも中の絵を隠さない。

30. **（V2 修正 2 回目: やり尽くしたあとの読み直し）web/src/hooks/diffLoader.ts の `gaveUp` と `peek`、そのテスト:** 3 回の読み直しをやり尽くした組は、`gaveUp`（`Map<キー, 時刻>`）に、`Date.now()` を入れて覚える。次に見た（`peek` した）とき、やり尽くしてから `retryMs` の 8 倍たっていれば、回数を 0 に戻して読み直す。見るたびには読み直さない（描き直しのたびに叩く無限ループにしない）。4xx と、形が違う答えは `gaveUp` に入れないので、読み直さない。`results.set(key, results.get(key))` は、あれば同じ値のまま、無ければ `undefined`（取得中）を入れる書き方。読み直す間も、失敗の結果は残る（ちらつかない）。テストは `vi.useFakeTimers()` で時間を進める（`advanceTimersByTimeAsync`）。

31. **（V3: 拡大確認）web/src/hooks/zoom.ts、stage.ts の `stageStyle`、useZoomGestures.ts、web/src/components/molecules/ZoomControls.tsx と Stage.tsx、organisms/Canvas.tsx・WipeStage.tsx・ComparePanel.tsx、web/src/pages/ProjectPage.tsx の `zooming`、それぞれのストーリーとテスト:** 拡大の状態（`fit` と、`scale`・`x`・`y`）を reducer で持つ（`Math.min`・`Math.exp`、`switch` と `case`、倍率が変わらなければ同じ `state` を返す）。カーソルの下の点を動かさない計算（`x = px - (px - x) × 新倍率 ÷ 元の倍率`）。`useRef<HTMLDivElement>(null)` と `ref={view}`（要素を測る入れ物）、`useRef` に前回のポインター位置、`WheelEvent` と `PointerEvent`、`setPointerCapture`、`event.stopPropagation()`（外の操作に伝えない）、`a ?? b`。`style` は、拡大のようにドラッグ・ホイールで変わる値（大きさ・`transform: translate(calc(-50% + 10px), ...)`）。Tailwind は `overflow-hidden`・`touch-none`・`left-1/2 top-1/2`・`bg-panel/90`・`[image-rendering:pixelated]`（`image-rendering` は子の絵に受け継がれる）。ストーリーは `fireEvent.wheel`、`getComputedStyle(要素).imageRendering`、`getByRole('group', { name })`、`toBeCloseTo`。倍率ボタンの文字は記号（＋ と －）なので、`aria-label` で名前を付ける。

32. **（V3 修正 1 回目: 小さい絵の拡大とホイール）web/src/hooks/zoom.ts の `zoomReducer` の下限と `wheelFactor`、web/src/hooks/useZoomGestures.ts の `wheel`、web/src/components/templates/ViewerLayout.tsx、web/src/pages/ProjectPage.tsx の `wipeProps`:** 倍率の下限は `Math.min(fit, 1)`（画面に合わせた倍率と、等倍の小さいほう）。小さい絵は、画面に合わせた倍率が 1 より大きいので、等倍から拡大・縮小しても、画面に合わせた状態に戻らない。`[1, 16, 400][deltaMode] ?? 1` は、配列を番号で引き、範囲外（`undefined`）なら 1（ホイールの単位が、画素・行・ページのどれでも、画素に換算する）。React の `onWheel` は passive で `preventDefault` が呼べないので、外側の `ViewerLayout` を `overflow-hidden`（はみ出しを隠し、スクロールさせない）にして、ホイールでページが動かないようにした。`{...wipeProps}` は、まとめた値のオブジェクトを props として全部渡す書き方（`dispatch: wipeDispatch` は項目名の付け替え）。

33. **（V3 修正 2 回目: 小さい絵を縮めたとき）web/src/hooks/zoom.ts の `zoomReducer` と、そのテスト:** 倍率の下限は `Math.min(fit, 1)`（画面に合わせた倍率と 1 の小さいほう）で、`Math.max(下限, ...)` で、下限より小さくしない。大きい絵（`fit` が 1 以下）は、下限まで縮めたら画面に合わせた状態（`FIT`）に戻る。小さい絵（`fit` が 1 より大きい）は、`FIT` に戻すと、縮めたのに大きくなって跳ぶので、下限の等倍（1）で止める（下限のままなら、同じ `state` を返す）。テストは、`for` で縮め続け、縮めるたびに、見える大きさが元以下なことを `every` で確かめる。

34. **（V3b: 画面に合わせた状態の画素表示）web/src/hooks/useZoomGestures.ts の `view` と `fit`、web/src/hooks/zoom.ts の `isPixelated`、web/src/components/molecules/Stage.tsx、そのストーリー `SmallFit`:** 画面に合わせた状態でも、小さい絵は大きく見える。実際の倍率（`fitScale` = 表示領域 ÷ 絵）が 4 倍以上なら、`image-rendering: pixelated` にする。表示領域の大きさは、描いたあとにしか分からないので、`ResizeObserver`（要素の大きさが変わるたびに知らせる）で測り、測った値は画面に出るので `useReducer((_: number, next: number) => next, 1)`（受けた値をそのまま次の状態にする reducer）で持つ。`ref` に関数（`view(node)`）を渡すと、要素が付いたとき `node` を受け取り、返した関数が、外れるとき呼ばれる（`useEffect` なしで、始めと後片付けを書ける）。ストーリーは、測ったあとに変わるので `waitFor` で待つ。

35. **（V3b 修正 1 回目: ref の関数を作り直さない）web/src/hooks/useZoomGestures.ts の `view`、web/src/components/molecules/Stage.stories.tsx の `Observer`:** `ref` に渡す関数は、関数の中身が同じでも、描くたびに新しい関数になると、React は、前の関数の後片付け（`observer.disconnect()`）と、新しい関数の呼び出しをやり直し、`ResizeObserver` が毎回作り直される。`useCallback` は使えないので、React Compiler（`vite.config.ts` で有効）に任せる。Compiler は、使っている値（`width` と `height`）が変わったときだけ、関数を作り直す。ストーリーは、`loaders`（描く前に動く）で `ResizeObserver` を、作られた回数を数える `class extends` に差し替え、拡大ボタンを 3 回押して描き直しても 1 回だけなことを確かめる。コンパイラを切る（`'use no memo'`）と 5 回になって落ちる。

36. **（V4: 本物の paint serve を動かす E2E）web/e2e/vitest.config.ts、harness.ts、serve.e2e.ts、web/package.json の `e2e`、`.github/workflows/ci.yml` の `e2e` ジョブ:** ふだんのテスト（`vp test run`、`*.test.ts`）とは別に、名前を `*.e2e.ts` にして `npm run e2e` だけで動かす。偽のサーバーは使わず、cargo で作った本物の `paint` を一時フォルダで `init`・`checkpoint`・`serve --port 0` まで動かし、最初の 1 行の JSON から番号（port）を読む（`new Promise((resolve, reject) => ...)`、`spawn` と `execFileSync`、`stdio: ['ignore', 'pipe', 'ignore']`）。絵は `node:zlib` で作った単色の PNG（`Buffer`、`deflateSync`、`crc32`）。ブラウザは `playwright` の `chromium.launch()`（`@playwright/test` は入れず、Vitest から使う）。`beforeAll` / `afterAll` / `afterEach` で、起動と後片付けを対にする。`expect.poll(() => 値)` と `waitFor` は、画面が変わるまで待つ。`locator.evaluate(関数, 引数)` は、関数をブラウザの中で動かす（外の変数は使えない）。名前は日本語（「開く」「拡大する」「履歴を切り替える」「ワイプで比べる」「変更範囲が出る」）。CI の `e2e` ジョブは、`ci.yml` を触るので PR に `allow-config` ラベルが要る。使う action は SHA で固定し、権限は `contents: read` のまま。止めるとき（`stop`）は、子に終わるよう頼み（`kill`）、`'exit'` が来るまで待ってから、一時フォルダを消す（5 秒たっても終わらなければ `SIGKILL`）。起動の 1 行を読む `data` の listener は、1 行読めたら `off` で外し、あとの出力は `resume()` で読み捨てる。標準エラーは、後ろの 8192 文字だけ覚える（`slice(-n)`）。CI の cargo のキャッシュは、`target` が毎回変わるので、`key` の最後に `github.sha` を付けて毎回保存し、`restore-keys` で前回の分を戻す。待ち方は `expect.poll`（描き直しを待って繰り返し調べる）。枠の位置は、画面の長さを画素に直し、±1 画素の差を許して比べる。後片付けは、`startServe` の途中の失敗でも子と一時フォルダを片付け（`try { ... } catch (error) { stop(); throw error; }`）、`afterEach` で開いたタブを閉じ、失敗したテストでは `paint serve` の標準エラーを出す。起動の 1 行は、改行まで届くのを待って読む。CI の `e2e` ジョブには、npm（`setup-node` の `cache: npm`）と、cargo・Chromium（SHA 固定の `actions/cache`。`key` は、`Cargo.lock` や `package-lock.json` の中身から決める）のキャッシュを付けた。手元では `cd web && npm run build && cd .. && cargo build -p paint-cli && cd web && npm run e2e`（別の `paint` を使うときは `PAINT_BIN`）。
37. **現在との比較（web/src/hooks/diffLoader.ts の `peek`・`latest`、pages/ProjectPage.tsx の `diffParts`・`DiffProps`、web/e2e/serve.e2e.ts）:** `GET /api/diff` が `current` を受けるようになったので、現在（current）との比較でも枠と数を出す。`peek(from, to, revision)` の `revision` は、いまのプロジェクトの版（`project.project_revision`）。`from` か `to` が `CURRENT`（`"current"`）のときだけ、`key` を `` `${pair} ${revision}` ``（テンプレート文字列）にして、現在の絵が変わるたびに別の組として読み直す。チェックポイントどうしは、版が変わっても同じ `key`。新しい版の結果が届くまでは、`results.get(key) ?? latest.get(pair)` の `??`（左が `undefined` のときだけ右）で、組ごとの最新の成功（`latest`）を返す。`useSyncExternalStore` の `getSnapshot` は、同じ値を返し続けるので描き直しは止まる。`ProjectPage` の `diffParts(props: DiffProps)` は、`{...props}`（JSX のスプレッド）で `DiffFrame` と `DiffNote` に同じ props を渡す。新しい Tailwind のクラスは無い。E2E は、本物の `paint serve` を開いたまま `served.run('fill', ...)`（チェックポイントは作らない）を 2 回流し、`expect.poll` と `getByText(/変更 800 画素/)` で、枠と数が新しくなるまで待つ。枠の位置は `framePixels` で絵の画素に直し、`gap` で期待との差（±1 画素まで）を比べる。
38. **遅れて届く古い応答（web/src/hooks/diffLoader.ts の `Latest`・`remember`、tests/diff-loader.test.ts）:** `latest` は、組ごとの最新の成功を `{ revision, result }` で持つ（`type Latest = Map<string, {...}>`）。`remember` は、`revision >= (latest.get(pair)?.revision ?? revision)` のときだけ入れる。`?.` は、無ければ `undefined`、`??` は、左が `undefined` のときだけ右なので、まだ無ければ自分の版と比べて入れる。版 5 の応答が版 6 の応答より後に届いても、版 6 のまま。長い関数（60 行まで）に収めるため、この判定は `createDiffLoader` の外の関数にした。テストは、`new Promise((resolve) => resolvers.push(resolve))` で、約束を果たす関数を取っておき、版 6、版 5 の順に呼んで、届く順番を入れ替える。
39. **入力と上限の修正（web/src/hooks/{useZoomGestures,useWipeDrag,zoom,diffLoader}.ts）:** ドラッグは、押したボタンが主ボタン（`event.button` が 0。ペンとタッチも 0）のときだけ始める。右・中ボタンは `begin` の先頭で `return` する（早期 return）。`zoomBy` の上限は、`Math.max(MAX_SCALE, action.fit, base)`（64 倍、画面に合わせた倍率、いまの倍率の最大）。小さい絵は最初から 64 倍より大きく見えるので、拡大で 64 倍に縮めない。`diffLoader` の表（`results`・`latest`・`gaveUp`）は、`trim<V>`（`Map` のいちばん古いキーを、見ている組を除いて捨てる）で `KEEP`（20）件以内にする。`createTables` は、表と「いま見ている組」をまとめて持ち、`show` で見る組を替え、`tidy` で整える。捨てた組の遅れた結果と読み直しは、`results.has(key)` が偽なので、表に戻さない。ジェネリクス `<V>`、`[...x]`（並びの展開）、`find`、`let`（入れ直せる名前）、`return { a, b }`（項目名の省略）を使う。
40. **ボタンの hover が読める（web/src/components/atoms/Button.tsx、styles.css の `--color-paper-dim`、hooks/contrast.ts、samples/readability.ts、Button.stories.tsx と HistoryItem.stories.tsx の `Readable`・`HoverReadable`、tests/contrast.test.ts、e2e/serve.e2e.ts の hover）:** 副ボタンの `hover:bg-ink/10` は、暗い色の 10% なので、暗い舞台の上では背景が暗いままで、暗い文字（`text-ink`）が読めなかった（明るさの比 1.19）。`hover:bg-paper-dim`（`@theme` に足した、少し濃い紙の色。透けない）にした。明るさの比（WCAG: 4.5 以上で読める）は、`contrastRatio`（相対輝度の式。`**`・`sort`・分割代入）と、半透明の色を背景に重ねる `overColor` の小さな関数にして、Vitest で確かめる。ストーリーの `userEvent.hover` は、本物の `:hover` を付けない（`matches(':hover')` が偽）ので、`readabilityIn` が、スタイルシートの `:hover` の規則を、目印のクラスに替えた写し（`replaceAll`）にして一時的に足し、要素にクラスを付けて、1 画素の `<canvas>` に祖先の背景と文字の色を塗り重ねて読む（Tailwind v4 の入れ子の `&:hover` もそのまま写せる）。E2E は、本物のポインター（`button.hover()`）で、本物の `paint serve` の 4 つのボタンを確かめる。押せないボタン（`opacity-50`）は、WCAG が比を求めないので、消えない下限（2）だけ確かめる。

## よく出てくる記号

| 書き方 | 意味 |
| --- | --- |
| `import { a } from 'x'` / `import a from 'x'` | `x` から名前 `a` を読み込む（既定の部品は `{ }` なし） |
| `import type { T } from 'x'` | 型だけを読み込む。実行時には消える |
| `export` / `export default` | 外のファイルから読み込めるようにする（既定は 1 つだけ） |
| `const x = 値` | 入れ直せない名前を作る |
| `(a) => 式` | アロー関数。引数 `a` を受け取り、`式` を返す |
| `{ a, b: 1, ...c }` | オブジェクト。`...c` は `c` の項目を取り込む |
| `[a, ...b]` | 配列。`...b` は `b` の要素を並べる |
| `条件 ? A : B` | 条件が真なら A、偽なら B |
| `a ?? b` | `a` が無ければ `b` |
| `` `...${x}...` `` | `x` を埋め込んだ文字 |
| `type T = { a: string; b?: number }` | 型に名前を付ける。`?` はあってもなくてもよい |
| `<Foo bar="x" />` | JSX。部品 `Foo` を、`bar` を渡して置く |
| `className="p-6 text-ink"` | Tailwind のクラスを空白で並べる（`p-6` は余白、`text-ink` は文字色） |

| `a \|\| b` / `a && b` | 「または」「かつ」。`&&` は、左が偽なら右を見ない |
| `a === undefined` | `undefined`（値が無い）かを調べる。`a?.b` は、a が無ければ b を読まず `undefined` |
| `(x: number) => string` | 関数の型。数を受け取り、文を返す |
| `A \| B`（型） | ユニオン型。A か B のどちらか |
| `/正規表現/.test(文)` | 文が正規表現に合うか。`^` 先頭、`$` 終わり、`.+` 1 文字以上 |
| `x satisfies T` | `x` が型 `T` の条件を満たすか確かめる。`x` の型は狭いまま |
| `async () => { await 処理; }` | `await` は、処理が終わるまで待ってから次へ進む。`async` の関数の中だけで使える |
| `A & B`（型） | 交差型。A の項目と B の項目の両方を持つ |
| `Promise<T>` | あとで `T` が届く約束の型。`use(promise)` で読むと、届くまで `Suspense` の fallback が出る |
| `x?.f()` | `x` があれば `f()` を呼ぶ。無ければ何もしない |

DB を触るコードは、この PR にはありません。

## ひな形（SSE を購読するフックと、それを使う部品）
書くときの見本です。`./check.sh`（`vp check`、自作の検査、Vitest）と、Storybook の操作テスト（`npm run test-storybook`）を通ることを確かめてから載せています。禁止の一覧（`docs/react-rules.md`）に当たりそうなときは、まずここを写してください。

| 置く場所 | 中身 | 使うもの |
|---|---|---|
| `web/src/hooks/eventLog.ts` | 型と reducer（`appendItem`、`viewReducer`）。React に頼らない関数 | Vitest（`web/tests/event-source.test.ts`） |
| `web/src/hooks/useEventSource.ts` | SSE の入れ物（`createEventSourceStore`）と、それを読むフック（`useEventSource`） | `useSyncExternalStore` |
| `web/src/components/organisms/EventLog.tsx` | 履歴を `use` で読み、新着をフックで受け、一時停止を `useReducer` で持つ部品 | `use`、`Suspense`、`useReducer`、atom の `Button` |
| `web/src/components/organisms/EventLog.stories.tsx` | 操作テスト。偽の SSE を `loaders` で作り、`play` から出来事を流す | Storybook、`storybook/test` |

- **`useEffect` の代わり:** 外の流れ（SSE）は、入れ物に `subscribe` と `getSnapshot` を持たせ、`useSyncExternalStore` で読む。接続は、最初の購読で開き、最後の購読が外れたら閉じる。部品の中で接続を開閉しない。
- **`getSnapshot` は、変わらない間は同じ値を返す。** 状態は新しいオブジェクトに替えるときだけ作り直す。毎回新しいオブジェクトを返すと、描き直しが止まらない。
- **読み込みは `use` + `Suspense`:** `pages` が `fetch` して Promise を作り、部品へ props で渡す。部品は `use(initial)` で読む。`Suspense` で包むのは、部品の外側（見本では `EventLog` が `EventLogBody` を包む）。
- **画面に出る値は `useReducer`:** reducer は React に頼らない関数にして、Vitest で直接テストする。
- **テストしやすくする:** 本物の `EventSource` は `openEventSource` の 1 か所だけ。入れ物は `open` を引数で受け取るので、テストと Storybook は偽物を渡す。
- **部品の中の順番:** フック → 計算した値 → イベントの関数 → JSX。
- **`key` の id:** サーバーが `id:` を送らないと、`event.lastEventId` は空か前の値のままになる。入れ物は、id が空か、一覧にもう有るときは、`local-連番` の id に替える（`receive`）。部品の `key={item.id}` は、この id が重ならないことに頼っている。
- **注意（`connect` が `snapshot` を替える）:** `subscribe` の中の `connect` は、接続を始めるとき `snapshot` を新しいオブジェクトに替える（`status` を `connecting` にする）。購読し直すたびに、状態の値が 1 回替わる。`getSnapshot` は、替えたあとは同じ値を返すので描き直しは止まるが、`subscribe` が読む側の描画中に呼ばれる前提では書かないこと。
- **注意（`closed` のあとは再接続しない）:** ブラウザが再接続を諦める（`onError(true)`）と状態は `closed` になるが、入れ物は全員の購読が外れるまで接続し直さない。再接続したいときは、部品の側で購読を外してから付け直す（`key` を替えて部品を作り直す）か、入れ物に再接続の操作を足す。ひな形には入れていない。
- **ストーリーで「出ていない」を確かめる:** 固定の待ち時間（`setTimeout`）は使わない。確かめたい出来事のあとに、別の目に見える出来事（例: 「切断」）を流し、それが見えるまで待ってから「出ていない」を確かめる。同じ入れ物の更新は順番に描かれるので、あとの出来事が見えたら、前の出来事の描き直しも終わっている。

## 仕様として決めたこと
- **同じ段どうしの読み込みは止めない。** `./Other` も `../atoms/Other`（atoms の中から）も通る。`no-restricted-imports` のパターンでは、`./Other` と `../atoms/Other` を見分けられず、片方だけ止めると書き方で結果が変わってしまうため、そろえた。止めるのは「自分より上の段」だけ（`web/tests/violations/ok/components/atoms/UsesSiblingByName.tsx`）。
- **`import()` は、Oxlint の `no-restricted-imports` が段・API・名前を指定しない path を止める。** `importNames` つきの path（`react`、`react-dom`）の `import('react')` と、`require` だけは自作ルール `paint/no-dynamic-import` で止める。
- **環境変数 `PAINT_LINT_VIOLATIONS=1` は、違反ファイルのテストだけが付ける。** 付けたまま `vp check` を動かすと、型の検査が切れて型の誤りを見逃す（確認済み）。`check.sh` と CI では付けない。

## 自作の検査（その2）で決めたこと
- **ストーリーが要る部品:** `web/src/components/{atoms,molecules,organisms,templates}/` と `web/src/pages/` の `.tsx`。`.stories.tsx`・`.test.tsx`・`web/tests/` の中は要らない（`web/src/components/atoms/tests/` のような、ほかの場所の `tests/` は、ふつうのフォルダとして見る）。`hooks/` と `main.tsx` も要らない。ストーリーの中身は、`export default` と、名前つきの値の `export`（`const`・`let`・`function`・`class`）が 1 つ以上要る（空のファイルは赤。`export type`・`export {}`・`export * from` は数えない）。
- **文字検索の対象:** リポジトリ全体の `.ts .tsx .mts .cts`。`web/tests/violations/`（わざと違反した見本）だけ見ない。止める文字は `oxlint-disable`・`eslint-disable`・`@ts-ignore`・`@ts-nocheck`・`@ts-expect-error`。JS のファイルの拡張子と、検査する `.ts` などの拡張子は、大文字小文字を区別せず（`.JS`・`.Tsx` も）、名前が JS のシンボリックリンクも見つける。`node_modules` と `.git` はどこでも、`target` と `dist` はリポジトリの一番上と `web/` の直下だけ見ない。自作の検査のソースは、止める文字を2つに割って書き、自分を見つけないようにしている。
- **部品の順番の検査（最小）:** 大文字で始まる関数で、中に JSX があるものを部品とみなす（`function`・`const 名前 = 関数`・`export default` の無名の関数・`memo(...)`／`forwardRef(...)` で包んだもの。二重の包みも）。1 つの文に宣言が並ぶ `const a = 1, b = useX();` も、どれかがフックならフックとして見る。本体の `const` と `function` を「フックの呼び出し → ほかの値 → 関数」に分け、後ろの種類のあとに前の種類が来たら赤。`return` より後ろの文も赤。`let x;`（値なしの let）は、`web/` の `src`・`lint`・`checks` の全部の `.ts .tsx .mts` で赤。
- **`./check.sh` の web の段:** `web/check.sh <fmt|lint|own|unit>` を、書式・静的解析・自作チェック・ユニットの各段で呼ぶ。Node の準備が無ければ、警告して飛ばさず失敗にする。

## JSON と、わざと違反したファイル
- `web/package.json`、`web/tsconfig.json`、`web/package-lock.json` は JSON でコメントを書けないので、説明を付けていません。`package.json` の `overrides` は、`vite` を Vite Plus が作った版に差し替える設定（`npm:...@版`）です。`tsconfig.json` の `strict: true` は型の検査を厳しくする設定、`allowJs: false` は JS のファイルを読ませない設定です。
- `web/tests/violations/` の97 個のファイルは、禁止の書き方をわざと 1 つずつ書いた見本です。説明は付けていません（1 ファイル 3 行ほどで、`ok/` の下は通ってよい見本）。普段の `vp check` では検査されず、`web/tests/lint-violations.test.ts` だけが読みます。
41. **後片付けは `try / finally`（web/src/samples/readability.ts の `readabilityIn`、Button.stories.tsx の `Cleanup`）:** 一時的に足した目印のクラスと `<style>` は、`try { ... return measure(element); } finally { classList.remove(...); style.remove(); }` で、測る途中で例外が出ても必ず外す（`finally` は、`return` のあとにも動く）。測る関数は引数 `measure`（既定は `readability`。`ReturnType<typeof readability>` で戻り値の型をそろえる）で差し替えられるので、ストーリーが、例外を投げる関数を渡して、`expect(() => ...).toThrow(...)` と、クラスと `<style>` の数が元のままなことを確かめる。
