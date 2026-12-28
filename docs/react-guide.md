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

DB を触るコードは、この PR にはありません。

## JSON と、わざと違反したファイル
- `web/package.json`、`web/tsconfig.json`、`web/package-lock.json` は JSON でコメントを書けないので、説明を付けていません。`package.json` の `overrides` は、`vite` を Vite Plus が作った版に差し替える設定（`npm:...@版`）です。`tsconfig.json` の `strict: true` は型の検査を厳しくする設定、`allowJs: false` は JS のファイルを読ませない設定です。
- `web/tests/violations/` の約 60 個のファイルは、禁止の書き方をわざと 1 つずつ書いた見本です。説明は付けていません（1 ファイル 3 行ほどで、`ok/` の下は通ってよい見本）。普段の `vp check` では検査されず、`web/tests/lint-violations.test.ts` だけが読みます。
