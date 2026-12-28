# Reactで使う関数・使わない関数

最終更新: 2026-12-29（React 19.3の公式ドキュメントで確認。Oxlintの設定は、mainで動いている形に合わせた）

**使わない関数を並べて、Oxlintで止める。** 一覧に無いものは自由に使えるので、Reactに新しい関数が出たらすぐ使える。

## 使わないもの

### 公式が「新しいコードには勧めない」としているもの

| 使わない | 代わり |
|---|---|
| `Component` / `PureComponent`（クラス） | 関数の部品 |
| `forwardRef` | `ref` を普通のpropsとして受け取る |
| `createRef` | `useRef` |
| `Children` / `cloneElement` / `isValidElement` | 配列や部品をpropsで渡す |
| `createElement` | JSX |
| `<Context.Provider>` / `<Context.Consumer>` | `<Context value={...}>` / `use` |

### React 19で削除、または非推奨になったもの

| 使わない | 代わり |
|---|---|
| `propTypes`、関数の部品の `defaultProps` | TypeScriptの型と、引数の既定値 |
| `ReactDOM.render` / `hydrate` / `findDOMNode` | `createRoot` / `useRef` |
| `react-test-renderer`、`react-dom/test-utils` | StorybookとVitestのテスト |
| `MutableRefObject`（型） | `RefObject` |

### 今も使えるが、このプロジェクトでは使わないもの

| 使わない | 理由と代わり |
|---|---|
| `useState` | 本人の決定。画面に出る値は `useReducer`、出ない値は `useRef` |
| `useEffect` / `useLayoutEffect` / `useInsertionEffect` / `useEffectEvent` | 公式も「抜け道」と呼ぶ。代わりは「ハーネス設計」の表。`useEffectEvent` はエフェクト専用なので、一緒に外す |
| `useMemo` / `useCallback` / `memo` | React Compilerに任せる |
| `useContext` | `use` で同じことができる |
| `useImperativeHandle` | 親が子を直接操作する書き方。propsで渡す |
| `flushSync` | 公式が、遅くなるので最後の手段としている |
| `dangerouslySetInnerHTML` | 画像の名前などを表示する画面なので、文字をHTMLとして入れない |

## Oxlintの設定
`vp check` の中身はOxlintなので、`web/vite.config.ts` の `lint` から読み込む。一覧の正本は `web/lint/rules.ts`、自作のルールは `web/lint/paint-plugin.ts`。別のリンターは足さない。`importNames` に書いたものだけが止まる。下は要点（段ごとの制限と、エラー文の一部は省いた）。

```ts
rules: {
    'no-restricted-imports': ['error', {
        paths: [
            { name: 'react', importNames: ['default'], message: '使う関数の名前を書いて読み込んでください。' },
            { name: 'react', importNames: ['useState'], message: '画面に出る値は useReducer、出ない値は useRef を使ってください。' },
            {
                name: 'react',
                importNames: ['useEffect', 'useLayoutEffect', 'useInsertionEffect', 'useEffectEvent'],
                message: '描画中の計算、イベントの中、useSyncExternalStore、後片付けを返す ref のどれかに置き換えてください。',
            },
            { name: 'react', importNames: ['useMemo', 'useCallback', 'memo'], message: 'React Compiler に任せてください。' },
            { name: 'react', importNames: ['useContext'], message: 'use を使ってください。' },
            { name: 'react', importNames: ['forwardRef', 'useImperativeHandle'], message: 'ref や値を props で渡してください。' },
            { name: 'react', importNames: ['createRef'], message: 'useRef を使ってください。' },
            {
                name: 'react',
                importNames: ['Component', 'PureComponent', 'createElement', 'cloneElement', 'isValidElement', 'Children'],
                message: '関数の部品と JSX で書いてください。',
            },
            { name: 'react-dom', importNames: ['default', 'flushSync'], message: '必要なものだけ名前で読み込んでください。flushSync は使えません。' },
            { name: 'react-dom/test-utils', message: 'Storybook か Vitest のテストで書いてください。' },
            { name: 'react-test-renderer', message: 'Storybook か Vitest のテストで書いてください。' },
        ],
    }],
    'react/no-danger': 'error',
    'react/no-clone-element': 'error',
    'paint/no-context-element': 'error', // <Context.Provider> と <Context.Consumer>
    'paint/no-dynamic-import': ['error', { modules: ['react', 'react-dom'] }], // import() と require
    'typescript/no-explicit-any': 'error',
    'typescript/ban-ts-comment': ['error', { 'ts-expect-error': true, 'ts-ignore': true, 'ts-nocheck': true }],
    'no-console': 'error',
    'max-lines-per-function': ['error', { max: 60 }],
    'vitest/no-focused-tests': 'error',
    'vitest/no-disabled-tests': 'error',
    'vitest/valid-title': ['error', { mustMatch: { /* describe / test / it の名前に日本語を含める */ } }],
}
```

- Atomic Designの段ごとの制限も、同じ `no-restricted-imports` を使う。段ごとの設定が上の一覧を消してしまわないよう、一覧はTypeScriptの定数にして、すべての段の設定に入れる。型だけの読み込み（`import type`）は通す（`allowTypeImports: true`）
- `pages` より下の段では、`fetch` / `XMLHttpRequest` / `EventSource` / `WebSocket` と、`window.fetch` のような呼び方も止める（`paint/no-global-api`）。`hooks/` は、SSEを購読するので止めない
- `oxlint-disable` のコメントを無効にする設定は、公式の一覧に見当たらない。`web/checks/no-suppress.mts` で文字を探して止める（`check.sh` で流れる）
- `Context.Provider` は名前がコンテキストごとに違うので、`forbid-elements` ではなく、自作のルール `paint/no-context-element` で止める
- `import * as React from 'react'` は、`importNames` の指定だけで止まる。[Oxlint本体のテスト結果](https://github.com/oxc-project/oxc/blob/main/crates/oxc_linter/src/snapshots/eslint_no_restricted_imports.snap)に、同じ書き方がエラーになる例がある。動的な読み込み（`import()`）と `require` は止まらないので、自作のルールを足した

**動いている。** 禁止の書き方をわざと書いたファイルを `web/tests/violations/` に置き、`web/tests/lint-violations.test.ts` が、全部エラーになることを毎回確かめる。次の3つも、このテストで見ている。

1. `import React from 'react'` と `import * as React from 'react'` は、この設定で止まる
2. 同じ `react` を何行かに分けた書き方も、段ごとの設定も、全部効く
3. `use` や `useReducer`、`import type` は通る

## 一覧の見直し
禁止の一覧は、古くなると漏れる。DependabotがReactの版を上げるPRを出したときに、公式の [Legacy React APIs](https://react.dev/reference/react/legacy) を見て、増えたものを足す。

## 例外: エラーの受け止め
エラーを受け止める部品（Error Boundary）だけは、今もクラスでしか書けない。自分でクラスを書かず、公式も勧めている `react-error-boundary` を使い、`pages` の外側に1か所だけ置く。今はまだ入れていない。読み込みの失敗は、例外ではなく結果の値として受け取って表示している。

## 参考
- [Legacy React APIs](https://react.dev/reference/react/legacy)
- [React 19 Upgrade Guide](https://react.dev/blog/2024/04/25/react-19-upgrade-guide)
- [React 19.3](https://react.dev/blog/2026/09/09/react-19-3)
- [createContext](https://react.dev/reference/react/createContext)、[useImperativeHandle](https://react.dev/reference/react/useImperativeHandle)、[flushSync](https://react.dev/reference/react-dom/flushSync)
- [Component（Error Boundary）](https://react.dev/reference/react/Component)
- [no-restricted-imports（Oxlint）](https://oxc.rs/docs/guide/usage/linter/rules/eslint/no-restricted-imports)、[Oxlintのルール一覧](https://oxc.rs/docs/guide/usage/linter/rules)
