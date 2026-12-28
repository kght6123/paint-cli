// node:... は、Node に入っている部品。spawnSync は、別のコマンドを動かして終わるまで待つ。
import { spawnSync } from 'node:child_process';
// readdirSync は、フォルダの中身の一覧を読む。
import { readdirSync } from 'node:fs';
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
// 名前の決まりどおり（react/*.tsx と、段ごとの *.tsx）なら no-restricted-imports。それ以外の違反だけ、ここに書く。
// Record<string, string> は、「文字 → 文字」の表の型。キーは violations/ からの相対パス、値は止まるはずの規則の名前。
const OTHER_CODES: Record<string, string> = {
    'react/context-provider.tsx': 'paint(no-context-element)',
    'react/context-consumer.tsx': 'paint(no-context-element)',
    'react/dangerously.tsx': 'react(no-danger)',
    'react/explicit-any.ts': 'typescript(no-explicit-any)',
    'react/ts-ignore.ts': 'typescript(ban-ts-comment)',
    'react/console-log.ts': 'eslint(no-console)',
    'react/long-function.ts': 'eslint(max-lines-per-function)',
    'react/test-only.test.ts': 'vitest(no-focused-tests)',
    'react/test-skip.test.ts': 'vitest(no-disabled-tests)',
    'react/test-english-title.test.ts': 'vitest(valid-title)',
    'components/atoms/calls-fetch.tsx': 'eslint(no-restricted-globals)',
    'components/templates/uses-event-source.tsx': 'eslint(no-restricted-globals)',
};

// フォルダの下のファイルを、すべて並べる。`: string[]` は、文字の配列を返すという意味。
// { withFileTypes: true } は、名前だけでなくファイルかフォルダかも一緒に読む指定。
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

// test.each(配列)(名前, 関数) は、配列の要素ごとに 1 つずつテストを作る。%s に要素が入る。
// ?? は、左が無ければ（undefined なら）右を使う。toContain は、配列に含まれるかを確かめる。
describe('わざと違反したファイルは、全部赤になる', () => {
    test.each(badFiles)('%s は、決めた規則で止まる', (file) => {
        const expected = OTHER_CODES[file] ?? IMPORTS;
        const codes = errorsOf(file).map((d) => d.code);
        expect(codes).toContain(expected);
    });

    test('止めた import には、日本語で直し方が付く', () => {
        // every は、すべての要素が条件を満たすか。/[ぁ-ん]/ は正規表現で、ひらがなが 1 文字あるか。
        const helps = badFiles.filter((file) => OTHER_CODES[file] === undefined).flatMap((file) => errorsOf(file));
        const restricted = helps.filter((d) => d.code === IMPORTS);
        expect(restricted.every((d) => /[ぁ-ん]/.test(d.help ?? ''))).toBe(true);
    });

    test('react の複数行の import と、分けた import は、禁止の名前だけを止める', () => {
        // 配列の要素から message だけを取り出し（map）、改行でつないで 1 つの文字にする（join）。
        const messages = (file: string) =>
            errorsOf(file)
                .map((d) => d.message)
                .join('\n');
        expect(errorsOf('react/multiline-import.tsx').length).toBe(1);
        expect(errorsOf('react/split-imports.tsx').length).toBe(1);
        expect(messages('react/split-imports.tsx')).toContain('useState');
    });
});

// toEqual([]) は、中身が空の配列と等しいか。何も指摘されないことを確かめる。
describe('通ってよい書き方は、止まらない', () => {
    test.each(okFiles)('%s は、何も指摘されない', (file) => {
        const found = diagnostics.filter((d) => d.filename === join(VIOLATIONS, file));
        expect(found).toEqual([]);
    });
});
