# Reactで使う関数・使わない関数

最終更新: 2026-12-26（React 19.3の公式ドキュメントで確認）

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

## Oxlintの設定（案）
`vp check` の中身はOxlintなので、`web/vite.config.ts` の `lint` に書く。別のリンターは足さない。`importNames` に書いたものだけが止まる。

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
    'react/forbid-elements': ['error', { forbid: [/* Context.Provider と Context.Consumer。部品名で指定する */] }],
    'typescript/no-explicit-any': 'error',
    'typescript/ban-ts-comment': 'error',
    'no-console': 'error',
    'max-lines-per-function': ['error', { max: 60 }],
    'vitest/no-focused-tests': 'error',
    'vitest/no-disabled-tests': 'error',
}
```

- Atomic Designの段ごとの制限も、同じ `no-restricted-imports` を使う。段ごとの設定が上の一覧を消してしまわないよう、一覧はTypeScriptの定数にして、すべての段の設定に入れる
- `oxlint-disable` のコメントを無効にする設定は、公式の一覧に見当たらない。`check.sh` で文字を探して止める
- `Context.Provider` は名前がコンテキストごとに違うので、`forbid-elements` で足りなければ、自作のチェックに入れる
- `import * as React from 'react'` は、`importNames` の指定だけで止まる見込み。[Oxlint本体のテスト結果](https://github.com/oxc-project/oxc/blob/main/crates/oxc_linter/src/snapshots/eslint_no_restricted_imports.snap)に、同じ書き方がエラーになる例がある。自作のチェックは足さない

**まだ動かしていない。** 土台（フロント）のPRで、一覧の関数をわざと書いたファイルを用意し、全部エラーになることを確かめる。特に次の3つを見る。

1. `import React from 'react'` と `import * as React from 'react'` が、この設定でも止まるか
2. 同じ `react` を何行かに分けた書き方と、段ごとの設定が、全部効くか
3. `use` や `useReducer`、`import type` は通るか

## 一覧の見直し
禁止の一覧は、古くなると漏れる。DependabotがReactの版を上げるPRを出したときに、公式の [Legacy React APIs](https://react.dev/reference/react/legacy) を見て、増えたものを足す。

## 例外: エラーの受け止め
エラーを受け止める部品（Error Boundary）だけは、今もクラスでしか書けない。自分でクラスを書かず、公式も勧めている `react-error-boundary` を使い、`pages` の外側に1か所だけ置く。

## 参考
- [Legacy React APIs](https://react.dev/reference/react/legacy)
- [React 19 Upgrade Guide](https://react.dev/blog/2024/04/25/react-19-upgrade-guide)
- [React 19.3](https://react.dev/blog/2026/09/09/react-19-3)
- [createContext](https://react.dev/reference/react/createContext)、[useImperativeHandle](https://react.dev/reference/react/useImperativeHandle)、[flushSync](https://react.dev/reference/react-dom/flushSync)
- [Component（Error Boundary）](https://react.dev/reference/react/Component)
- [no-restricted-imports（Oxlint）](https://oxc.rs/docs/guide/usage/linter/rules/eslint/no-restricted-imports)、[Oxlintのルール一覧](https://oxc.rs/docs/guide/usage/linter/rules)
