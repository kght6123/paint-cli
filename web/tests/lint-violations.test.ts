// node:... は、Node に入っている部品。spawnSync は、別のコマンドを動かして終わるまで待つ。
import { spawnSync } from 'node:child_process';
// readdirSync は、フォルダの中身の一覧を読む。
import { readdirSync, readFileSync } from 'node:fs';
// join はパスをつなぐ。relative は、あるパスを別のパスからの相対に直す。
import { join, relative } from 'node:path';
// describe は、テストをまとめる。test は 1 つのテスト。expect は、値を確かめる（assert）。
import { describe, expect, test } from 'vitest';

// Oxlint が JSON で返す指摘 1 件の形。help は、直し方（無いこともあるので ? が付く）。
type Diagnostic = { code: string; filename: string; message: string; severity: string; help?: string };

// import.meta.dirname は、このファイルのあるフォルダ。join(..., '..') で、1つ上（web/）を指す。
const ROOT = join(import.meta.dirname, '..');
const VIOLATIONS = 'tests/violations';
const IMPORTS = 'eslint(no-restricted-imports)';
// 止まるはずの規則の名前と、エラー文（message か help）に入るはずの文字。名前だけでなく文字も見て、狙った規則で止まったことを確かめる。
// [code: string, text: string] は、名前つきのタプル（長さが決まった配列）。
type Expected = [code: string, text: string];
// paint/no-global-api は、window.fetch や window['fetch']、const { fetch } = window を止める自作ルール。
const GLOBAL_API = 'paint(no-global-api)';
const API = 'API を呼んでよいのは pages だけ';
const BANNED_REACT = '使う関数の名前を書いて読み込んで';
// 自作の文字検索（checks/no-suppress.mts）が、このファイルを見つけないよう、止める文字は割って書く。
const CASES: Record<string, Expected> = {
    'react/context-provider.tsx': ['paint(no-context-element)', 'ThemeContext.Provider'],
    'react/context-consumer.tsx': ['paint(no-context-element)', 'ThemeContext.Consumer'],
    'react/dangerously.tsx': ['react(no-danger)', 'dangerouslySetInnerHTML'],
    'react/explicit-any.ts': ['typescript(no-explicit-any)', 'Unexpected `any`'],
    'react/ts-ignore.ts': ['typescript(ban-ts-comment)', ['@ts', '-ignore'].join('')],
    'react/ts-expect-error-described.ts': ['typescript(ban-ts-comment)', ['@ts', '-expect-error'].join('')],
    'react/ts-nocheck.ts': ['typescript(ban-ts-comment)', ['@ts', '-nocheck'].join('')],
    'react/console-log.ts': ['eslint(no-console)', 'Unexpected console statement'],
    'react/long-function.ts': ['eslint(max-lines-per-function)', 'Maximum allowed is 60'],
    'react/test-only.test.ts': ['vitest(no-focused-tests)', 'focused'],
    'react/test-skip.test.ts': ['vitest(no-disabled-tests)', 'Disabled'],
    'react/test-english-title.test.ts': ['vitest(valid-title)', '日本語'],
    'react/default-import.tsx': [IMPORTS, BANNED_REACT],
    'react/namespace-import.tsx': [IMPORTS, BANNED_REACT],
    'react/default-with-named.tsx': [IMPORTS, BANNED_REACT],
    'react/alias-import.tsx': [IMPORTS, 'useReducer'],
    'react/react-dom-default.tsx': [IMPORTS, '必要なものだけ名前で'],
    'react/flush-sync.tsx': [IMPORTS, 'flushSync は使えません'],
    'react/test-utils.tsx': [IMPORTS, 'Storybook か Vitest'],
    'react/test-renderer.tsx': [IMPORTS, 'Storybook か Vitest'],
    'react/multiline-import.tsx': [IMPORTS, 'useReducer'],
    'react/split-imports.tsx': [IMPORTS, 'useReducer'],
    'react/dynamic-import-react.tsx': ['paint(no-dynamic-import)', 'react は動的な読み込み'],
    'react/dynamic-import-react-dom.tsx': ['paint(no-dynamic-import)', 'react-dom は動的な読み込み'],
    'react/dynamic-import-template.tsx': ['paint(no-dynamic-import)', 'react は動的な読み込み'],
    'react/module-require.ts': ['paint(no-dynamic-import)', 'require は使えません'],
    'react/create-require.ts': ['paint(no-dynamic-import)', 'require は使えません'],
    'components/atoms/navigator-send-beacon.tsx': [GLOBAL_API, 'navigator.sendBeacon'],
    'components/atoms/window-navigator-send-beacon.tsx': [GLOBAL_API, 'window.navigator.sendBeacon'],
    'components/atoms/global-this-window-fetch.tsx': [GLOBAL_API, 'globalThis.window.fetch'],
    'components/atoms/default-view-fetch.tsx': [GLOBAL_API, 'document.defaultView.fetch'],
    'components/atoms/destructure-window-fetch.tsx': [GLOBAL_API, 'window から fetch を取り出す'],
    'components/atoms/window-computed-fetch.tsx': [GLOBAL_API, "window['fetch']"],
    'react/require-react.ts': ['paint(no-dynamic-import)', 'require は使えません'],
    'components/atoms/imports-molecule.tsx': [IMPORTS, 'atoms は molecules を読み込めません'],
    'components/atoms/imports-organism.tsx': [IMPORTS, 'atoms は organisms を読み込めません'],
    'components/atoms/imports-page.tsx': [IMPORTS, 'atoms は pages を読み込めません'],
    'components/atoms/imports-api.tsx': [IMPORTS, API],
    'components/atoms/index-import-molecule.tsx': [IMPORTS, 'atoms は molecules を読み込めません'],
    'components/atoms/index-import-api.tsx': [IMPORTS, API],
    'components/atoms/dynamic-import-api.tsx': [IMPORTS, API],
    'components/atoms/dynamic-import-molecule.tsx': [IMPORTS, 'atoms は molecules を読み込めません'],
    'components/atoms/calls-fetch.tsx': ['eslint(no-restricted-globals)', 'fetch'],
    'components/atoms/window-fetch.tsx': [GLOBAL_API, 'window.fetch'],
    'components/atoms/global-this-fetch.tsx': [GLOBAL_API, 'globalThis.fetch'],
    'components/molecules/imports-organism.tsx': [IMPORTS, 'molecules は organisms を読み込めません'],
    'components/molecules/imports-api.tsx': [IMPORTS, API],
    'components/molecules/index-import-organism.tsx': [IMPORTS, 'molecules は organisms を読み込めません'],
    'components/molecules/window-xhr.tsx': [GLOBAL_API, 'window.XMLHttpRequest'],
    'components/organisms/imports-template.tsx': [IMPORTS, 'organisms は templates を読み込めません'],
    'components/organisms/imports-api.tsx': [IMPORTS, API],
    'components/organisms/self-event-source.tsx': [GLOBAL_API, 'self.EventSource'],
    'components/templates/imports-page.tsx': [IMPORTS, 'templates は pages を読み込めません'],
    'components/templates/imports-api.tsx': [IMPORTS, API],
    'components/templates/uses-event-source.tsx': ['eslint(no-restricted-globals)', 'EventSource'],
    'components/templates/window-websocket.tsx': [GLOBAL_API, 'window.WebSocket'],
    'components/templates/dynamic-import-page.tsx': [IMPORTS, 'templates は pages を読み込めません'],
    'hooks/imports-component.tsx': [IMPORTS, 'hooks は atoms を読み込めません'],
    'hooks/imports-page.tsx': [IMPORTS, 'hooks は pages を読み込めません'],
};

function listFiles(dir: string): string[] {
    const entries = readdirSync(join(ROOT, dir), { withFileTypes: true });
    // flatMap は、1つずつ配列に直してから、1本の配列につなぐ。フォルダなら、中を自分自身で読む（再帰）。
    return entries.flatMap((entry) =>
        entry.isDirectory() ? listFiles(join(dir, entry.name)) : [join(dir, entry.name)],
    );
}

// Oxlint（vp lint）を動かして、指摘の一覧を返す。
// --no-ignore=config で ignorePatterns を無視し、--format json で JSON にする。env は、子のコマンドに渡す環境変数。
// as { ... } は、型をこう見なすという書き方（JSON.parse は型を知らないため）。
function runLint(): Diagnostic[] {
    const bin = join(ROOT, 'node_modules/.bin/vp');
    const run = spawnSync(bin, ['lint', '--no-ignore=config', '--format', 'json', VIOLATIONS], {
        cwd: ROOT,
        encoding: 'utf8',
        env: { ...process.env, PAINT_LINT_VIOLATIONS: '1' },
        maxBuffer: 64 * 1024 * 1024,
    });
    // JSON にならないのは、設定の誤りなどで検査が始まらなかったとき。理由（stderr と出力）をそのまま見せる。
    if (!run.stdout.startsWith('{')) throw new Error(`${run.stderr}${run.stdout}`);
    return (JSON.parse(run.stdout) as { diagnostics: Diagnostic[] }).diagnostics;
}

// ここから、読み込んだときに 1 回だけ動かす。違反ファイルを全部まとめて 1 回で検査する。
const diagnostics = runLint();
const files = listFiles(VIOLATIONS).map((file) => relative(VIOLATIONS, file));
// startsWith は、先頭が一致するか。ok/ の下は通るはずのファイル、それ以外は違反のファイル。
const okFiles = files.filter((file) => file.startsWith('ok/'));
const badFiles = files.filter((file) => !file.startsWith('ok/'));

// 1つのファイルについて、重さが error の指摘だけを取り出す。(d) => 条件 は、1つずつ条件を調べる関数。
function errorsOf(file: string): Diagnostic[] {
    return diagnostics.filter((d) => d.filename === join(VIOLATIONS, file) && d.severity === 'error');
}

// 表に無いファイルは「react から名前を1つ読み込む」見本。読み込む名前が、エラー文に入るはず。
// 正規表現 /.../.exec(文) は、合った所を返す（無ければ null）。`?.` は、null でなければ中身を読む。
// \w+ は、英数字の並び。(...) で囲んだ所が、[1] に入る。
function expectedOf(file: string): Expected {
    const named = /import \{ (\w+) \} from 'react'/.exec(readFileSync(join(ROOT, VIOLATIONS, file), 'utf8'));
    return CASES[file] ?? [IMPORTS, named?.[1] ?? file];
}

describe('わざと違反したファイルは、全部赤になる', () => {
    test.each(badFiles)('%s は、決めた規則と、決めたエラー文で止まる', (file) => {
        const [code, text] = expectedOf(file);
        const hits = errorsOf(file).filter((d) => d.code === code);
        // 同じ規則の指摘の message と help をつなぎ、その中に text が入っているかを見る。
        expect(hits.map((d) => `${d.message} ${d.help ?? ''}`).join('\n')).toContain(text);
    });

    test('止めた import には、日本語で直し方が付く', () => {
        const restricted = badFiles.flatMap((file) => errorsOf(file)).filter((d) => d.code === IMPORTS);
        expect(restricted.every((d) => /[ぁ-ん]/.test(d.help ?? ''))).toBe(true);
    });

    test('react の複数行の import と、分けた import は、禁止の名前だけを止める', () => {
        expect(errorsOf('react/multiline-import.tsx').length).toBe(1);
        expect(errorsOf('react/split-imports.tsx').length).toBe(1);
    });
});

describe('通ってよい書き方は、止まらない', () => {
    test.each(okFiles)('%s は、何も指摘されない', (file) => {
        const found = diagnostics.filter((d) => d.filename === join(VIOLATIONS, file));
        expect(found).toEqual([]);
    });
});
