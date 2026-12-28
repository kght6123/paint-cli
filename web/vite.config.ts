// import は、ほかのファイルから部品を読み込む書き方。'...' はその場所。from の前の名前が、使えるようになる。
// `import 名前 from` は、そのファイルの「既定の部品」を 1 つ読み込む。
import babel from '@rolldown/plugin-babel';
import tailwindcss from '@tailwindcss/vite';
// `{ }` で囲むと、名前を指定して読み込む。既定の部品と名前つきの部品は、`,` でつないで一度に読める。
import react, { reactCompilerPreset } from '@vitejs/plugin-react';
import { defineConfig, lazyPlugins } from 'vite-plus';
// './' で始まる場所は、このファイルからの相対。TypeScript のファイルは拡張子 .ts まで書く。
import { LINT_OVERRIDES, LINT_RULES } from './lint/rules.ts';

// tests/lint-violations.test.ts が、型の検査を切って tests/violations/ だけを検査するときに立てる
// const は、あとで入れ直せない名前（定数）。process.env は環境変数。=== は、型も含めて等しいか。
const onlyViolations = process.env.PAINT_LINT_VIOLATIONS === '1';

// export default は、このファイルが外へ渡す部品を 1 つ決める。vp は、これを設定として読む。
// defineConfig は、設定の項目名を補完して型を確かめてくれる関数。{ } は、名前: 値 を並べたオブジェクト。
export default defineConfig({
    // lint は、Oxlint（静的解析）の設定。vp check と vp lint が読む。
    lint: {
        // tests/violations は、わざと違反したファイル。普段は検査せず、tests/lint-violations.test.ts だけが読む
        // [ ] は配列（並び）。** は、フォルダをいくつ下ってもよいという意味の目印。
        ignorePatterns: ['dist/**', 'node_modules/**', 'tests/violations/**'],
        // jsPlugins は、自作のルール（TypeScript で書いたもの）を読み込む。
        jsPlugins: ['./lint/paint-plugin.ts'],
        // plugins は、使うルールの束。react と vitest は最初は切れているので、ここで入れる。
        plugins: ['typescript', 'react', 'vitest', 'oxc'],
        // denyWarnings は、警告も失敗にする。typeAware / typeCheck は、型の情報を使った検査と、型の誤りの検査。
        // `!値` は、真と偽をひっくり返す。違反ファイルを調べるときだけ、型の検査を切る。
        options: { denyWarnings: true, typeAware: !onlyViolations, typeCheck: !onlyViolations },
        // rules と overrides の中身は lint/rules.ts で作る。ここでは名前を渡すだけ。
        rules: LINT_RULES,
        overrides: LINT_OVERRIDES,
    },
    // fmt は、書式（フォーマッター）の設定。1行は120文字まで、字下げは4文字、文字は ' で囲む。
    fmt: {
        printWidth: 120,
        tabWidth: 4,
        singleQuote: true,
        ignorePatterns: ['dist/**', 'tests/violations/**'],
    },
    // test は、vp test（Vitest）の設定。exclude は、テストとして探さない場所。
    test: { exclude: ['node_modules/**', 'tests/violations/**'] },
    // plugins は、Vite に足す部品の並び。順番に動く。
    // lazyPlugins(() => [...]) は、「呼ばれたときに作る」という包み方。検査のときに重い部品を読まずに済む。
    // () => 値 は、アロー関数（引数なしで、右の値を返す関数）。
    // tailwindcss() は Tailwind v4。react() は React 用。babel({ presets: [...] }) は、React Compiler を通す。
    plugins: lazyPlugins(() => [tailwindcss(), react(), babel({ presets: [reactCompilerPreset()] })]),
});
