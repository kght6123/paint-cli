// 禁止の一覧と、Atomic Design の段ごとの制限（ハーネス設計 §2、docs/react-rules.md）。
// 一覧は定数にして、すべての段の no-restricted-imports に入れる。段ごとの設定は規則を丸ごと置き換えるので、入れ忘れると一覧が消える。

// `import type` は、型だけを読み込む書き方。実行するときは消える。
import type { DummyRuleMap, OxlintOverride } from 'vite-plus/lint';

// type は、型に名前を付ける。{ 名前: 型 } は、決まった項目を持つ値の形。
// 名前の後ろの ? は、あってもなくてもよい項目。string[] は、文字の配列。
type RestrictedPath = { name: string; importNames?: string[]; message: string };
// 上と同じ書き方。group は、止めたい読み込み先の目印（gitignore と同じ書き方）の配列。
type RestrictedPattern = { group: string[]; message: string };

// import type は実行時に何も呼ばないので通す（allowTypeImports）。
// const 名前: 型 = 値 は、型を書いて定数を作る。RestrictedPath[] は、RestrictedPath の配列。
// 次の { name, importNames, message } は、1つ読み込み先の禁止。importNames は、禁止する名前（default は、既定の読み込み）。
const REACT_PATHS: RestrictedPath[] = [
    {
        name: 'react',
        importNames: ['default'],
        message: '使う関数の名前を書いて読み込んでください（import { use } from "react"）。',
    },
    {
        name: 'react',
        importNames: ['useState'],
        message: '画面に出る値は useReducer、出ない値は useRef を使ってください。',
    },
    {
        name: 'react',
        importNames: ['useEffect', 'useLayoutEffect', 'useInsertionEffect', 'useEffectEvent'],
        message: '描画中の計算、イベントの中、useSyncExternalStore、後片付けを返す ref のどれかに置き換えてください。',
    },
    {
        name: 'react',
        importNames: ['useMemo', 'useCallback', 'memo'],
        message: 'React Compiler に任せてください。消してください。',
    },
    // 項目が短ければ、1行に書く。形は上と同じ（以降は説明を省く）。
    { name: 'react', importNames: ['useContext'], message: 'use を使ってください（use(Context)）。' },
    {
        name: 'react',
        importNames: ['forwardRef', 'useImperativeHandle'],
        message: 'ref や値を props で渡してください。',
    },
    { name: 'react', importNames: ['createRef'], message: 'useRef を使ってください。' },
    {
        name: 'react',
        importNames: ['Component', 'PureComponent', 'createElement', 'cloneElement', 'isValidElement', 'Children'],
        message: '関数の部品と JSX で書いてください。配列や部品は props で渡します。',
    },
    {
        name: 'react-dom',
        importNames: ['default', 'flushSync'],
        message: '必要なものだけ名前で読み込んでください。flushSync は使えません。',
    },
    { name: 'react-dom/test-utils', message: 'Storybook か Vitest のテストで書いてください。' },
    { name: 'react-test-renderer', message: 'Storybook か Vitest のテストで書いてください。' },
];

// export は、ほかのファイルが読み込めるようにする。.map((path) => ...) は、配列の1つずつに関数をかけて、新しい配列を作る。
// { ...path, 項目 } は、path の項目を全部コピーして、項目を足したオブジェクトを作る（... は展開）。
export const RESTRICTED_PATHS = REACT_PATHS.map((path) => ({ ...path, allowTypeImports: true }));

// as const は、中身を変えない・文字そのものを型にする印。下の Layer が、5つの名前のどれか、という型になる。
const LAYERS = ['atoms', 'molecules', 'organisms', 'templates', 'pages'] as const;
// (typeof LAYERS)[number] は、LAYERS の要素の型（5つの名前のどれか）。
type Layer = (typeof LAYERS)[number];

// フォルダの index 読み込み（'../molecules'）も止めるため、フォルダ自体と、その下の両方を書く。
// group に 2 つ書くと、どちらかに合えば止まる。'**/名前' は、フォルダ自体（'../molecules' の index 読み込み）、'**/名前/**' は、その下のファイル。
function folderPattern(name: string, message: string): RestrictedPattern {
    return { group: [`**/${name}`, `**/${name}/**`], message };
}

// API は src/api/ の中に置く決まり。pages 以外がそこを読み込むと止まる。
const API_PATTERN: RestrictedPattern = {
    group: ['**/api', '**/api/**'],
    message: 'API を呼んでよいのは pages だけです。データは pages から props で受け取ってください。',
};
// 直接通信する関数（global）も、pages 以外では使えない。['a', 'b'].map((name) => ({ ... })) の ({ }) は、オブジェクトを返す書き方。
const API_NAMES = ['fetch', 'XMLHttpRequest', 'EventSource', 'WebSocket'];
const API_GLOBALS = API_NAMES.map((name) => ({ name, message: API_PATTERN.message }));
// window.fetch のようなメンバーの書き方も止める。
// ['window', ...].flatMap(...) は、object ごとに作った配列を、1 本につなぐ。no-restricted-properties は、object.property の書き方を止める。
const API_PROPERTIES = ['window', 'globalThis', 'self'].flatMap((object) =>
    API_NAMES.map((property) => ({ object, property, message: API_PATTERN.message })),
);

// function は関数の定義。(layer: Layer) は引数と型、): string は戻り値の型。
// 条 ? A : B は、条件が真なら A、偽なら B。`...${値}...` は、値を埋め込んだ文字（テンプレート文字列）。
function layerGlob(layer: Layer): string {
    return layer === 'pages' ? '**/pages/**' : `**/components/${layer}/**`;
}

// 自分より上の段を読み込めなくする。同じ段どうしは、./X でも ../atoms/X でも止めない（パターンでは見分けられないので、そろえた）。
function upperPatterns(layer: Layer): RestrictedPattern[] {
    const uppers = LAYERS.slice(LAYERS.indexOf(layer) + 1);
    return uppers.map((upper) =>
        folderPattern(
            upper,
            `${layer} は ${upper} を読み込めません。使えるのは自分より下の段（atoms < molecules < organisms < templates < pages）だけです。必要なものは上の段から props で受け取ってください。`,
        ),
    );
}

// DummyRuleMap は、Oxlint の「規則の名前: 設定」の表の型。
// ['error', { ... }] は、[重さ, 設定] の組。ここで一覧（RESTRICTED_PATHS）を必ず入れる。
// import('...') は、no-restricted-imports が、名前を指定しない path と patterns なら止めてくれる。
// 止めてくれないのは、importNames つきの path（import('react') は、どの名前を使うか分からない）と、require('...')。
// その 2 つを paint/no-dynamic-import で止める。
function importRule(patterns: RestrictedPattern[]): DummyRuleMap {
    // new Set(配列) は、重複を取り除く。[...集合] で、配列に戻す。path.importNames は、あれば真（無ければ undefined で偽）。
    const modules = [...new Set(REACT_PATHS.filter((path) => path.importNames).map((path) => path.name))];
    return {
        'no-restricted-imports': ['error', { paths: RESTRICTED_PATHS, patterns }],
        'paint/no-dynamic-import': ['error', { modules }],
    };
}

// pages 以外の段。API の読み込みと、API を呼ぶ global も止める。
// .filter(...) は、条件が真の要素だけを残す。overrides は、files に合うファイルだけ規則を上書きする。
// 上書きは規則を丸ごと置き換えるので、importRule で一覧をもう一度入れている。
const layerOverrides: OxlintOverride[] = LAYERS.filter((layer) => layer !== 'pages').map((layer) => ({
    files: [layerGlob(layer)],
    rules: {
        // ...配列 は、配列を並べて展開する。オブジェクトの中の ...表 は、その表の項目を取り込む。
        ...importRule([...upperPatterns(layer), API_PATTERN]),
        'no-restricted-globals': ['error', ...API_GLOBALS],
        'no-restricted-properties': ['error', ...API_PROPERTIES],
    },
}));

// hooks は共通。components と pages は読み込めない。
// hooks は、どの段からも読み込まれてよい。反対に、hooks は部品を読み込めない。
const hooksOverride: OxlintOverride = {
    files: ['**/hooks/**'],
    rules: importRule(
        LAYERS.map((layer) =>
            folderPattern(
                layer,
                `hooks は ${layer} を読み込めません。hooks は共通なので、部品は hooks から読み込まず、部品が hooks を読み込んでください。`,
            ),
        ),
    ),
};

// 段ごとの上書きと hooks の上書きを、1つの配列にする。
export const LINT_OVERRIDES: OxlintOverride[] = [...layerOverrides, hooksOverride];

// どのファイルにも効く規則。値の 'error' は、違反したら失敗（赤）。
// paint/no-context-element は、lint/paint-plugin.ts の自作ルール。
export const LINT_RULES: DummyRuleMap = {
    ...importRule([]),
    'react/no-danger': 'error',
    'react/no-clone-element': 'error',
    'paint/no-context-element': 'error',
    'typescript/no-explicit-any': 'error',
    // 説明つきの @ts-expect-error も止める（true は、説明があっても禁止）。
    'typescript/ban-ts-comment': ['error', { 'ts-expect-error': true, 'ts-ignore': true, 'ts-nocheck': true }],
    'no-console': 'error',
    // ['error', { max: 60 }] は、重さと設定の組。1つの関数は 60 行まで。
    'max-lines-per-function': ['error', { max: 60 }],
    'vitest/no-focused-tests': 'error',
    'vitest/no-disabled-tests': 'error',
    // mustMatch は、テストの名前が合わなければならない形（正規表現）と、外れたときのエラー文。
    // [ぁ-んァ-ヶ一-龠] は、ひらがな・カタカナ・漢字のどれか 1 文字。
    'vitest/valid-title': [
        'error',
        {
            mustMatch: {
                describe: ['[ぁ-んァ-ヶ一-龠]', 'テストの名前には日本語を含めてください。'],
                test: ['[ぁ-んァ-ヶ一-龠]', 'テストの名前には日本語を含めてください。'],
                it: ['[ぁ-んァ-ヶ一-龠]', 'テストの名前には日本語を含めてください。'],
            },
        },
    ],
};
