// 禁止の一覧と、Atomic Design の段ごとの制限（ハーネス設計 §2、docs/react-rules.md）。
// 一覧は定数にして、すべての段の no-restricted-imports に入れる。段ごとの設定は規則を丸ごと置き換えるので、入れ忘れると一覧が消える。

import type { DummyRuleMap, OxlintOverride } from 'vite-plus/lint';

type RestrictedPath = { name: string; importNames?: string[]; message: string };
type RestrictedPattern = { group: string[]; message: string };

// import type は実行時に何も呼ばないので通す（allowTypeImports）。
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

export const RESTRICTED_PATHS = REACT_PATHS.map((path) => ({ ...path, allowTypeImports: true }));

const LAYERS = ['atoms', 'molecules', 'organisms', 'templates', 'pages'] as const;
type Layer = (typeof LAYERS)[number];

const API_PATTERN: RestrictedPattern = {
    group: ['**/api/**'],
    message: 'API を呼んでよいのは pages だけです。データは pages から props で受け取ってください。',
};
const API_GLOBALS = ['fetch', 'XMLHttpRequest', 'EventSource', 'WebSocket'].map((name) => ({
    name,
    message: 'API を呼んでよいのは pages だけです。データは pages から props で受け取ってください。',
}));

function layerGlob(layer: Layer): string {
    return layer === 'pages' ? '**/pages/**' : `**/components/${layer}/**`;
}

// 自分と、自分より上の段を読み込めなくする。使えるのは、自分より下の段だけ。
function upperPatterns(layer: Layer): RestrictedPattern[] {
    const uppers = LAYERS.slice(LAYERS.indexOf(layer));
    return uppers.map((upper) => ({
        group: [`**/${upper}/**`],
        message: `${layer} は ${upper} を読み込めません。使えるのは自分より下の段（atoms < molecules < organisms < templates < pages）だけです。必要なものは上の段から props で受け取ってください。`,
    }));
}

function importRule(patterns: RestrictedPattern[]): DummyRuleMap {
    return { 'no-restricted-imports': ['error', { paths: RESTRICTED_PATHS, patterns }] };
}

// pages 以外の段。API の読み込みと、API を呼ぶ global も止める。
const layerOverrides: OxlintOverride[] = LAYERS.filter((layer) => layer !== 'pages').map((layer) => ({
    files: [layerGlob(layer)],
    rules: {
        ...importRule([...upperPatterns(layer), API_PATTERN]),
        'no-restricted-globals': ['error', ...API_GLOBALS],
    },
}));

// hooks は共通。components と pages は読み込めない。
const hooksOverride: OxlintOverride = {
    files: ['**/hooks/**'],
    rules: importRule(
        LAYERS.map((layer) => ({
            group: [`**/${layer}/**`],
            message: `hooks は ${layer} を読み込めません。hooks は共通なので、部品は hooks から読み込まず、部品が hooks を読み込んでください。`,
        })),
    ),
};

export const LINT_OVERRIDES: OxlintOverride[] = [...layerOverrides, hooksOverride];

export const LINT_RULES: DummyRuleMap = {
    ...importRule([]),
    'react/no-danger': 'error',
    'react/no-clone-element': 'error',
    'paint/no-context-element': 'error',
    'typescript/no-explicit-any': 'error',
    'typescript/ban-ts-comment': 'error',
    'no-console': 'error',
    'max-lines-per-function': ['error', { max: 60 }],
    'vitest/no-focused-tests': 'error',
    'vitest/no-disabled-tests': 'error',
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
