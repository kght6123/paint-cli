// ゴールデン画像が落ちたときの1ページ（scripts/golden-report/）のテスト。名前ごとのフォルダ（見本・出力・差分・説明）を、1枚の HTML とサマリにまとめる。
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import {
    buildGoldenReport,
    readFailures,
    renderGoldenHtml,
    renderGoldenMarkdown,
} from '../scripts/golden-report/report.mts';

// made は、作った一時フォルダの場所を覚えておく（string[] は文字の並びの型）。afterEach で、自分で作ったものだけ消す。
const made: string[] = [];

// 一時フォルダに、見本のフォルダ1つ分を作る。files は「ファイル名: 中身」の表（Record<文, 文>）。: void は、値を返さない関数の型。mkdirSync の recursive は、途中のフォルダも作る。
function makeCase(root: string, name: string, files: Record<string, string>): void {
    mkdirSync(join(root, name), { recursive: true });
    Object.entries(files).forEach(([file, text]) => writeFileSync(join(root, name, file), text));
}

function makeRoot(): string {
    const root = mkdtempSync(join(tmpdir(), 'paint-golden-report-'));
    made.push(root);
    return root;
}

afterEach(() => {
    made.splice(0).forEach((dir) => rmSync(dir, { force: true, recursive: true }));
});

describe('落ちた見本の読み込み', () => {
    test('名前順に、説明と、有る絵だけを読む', () => {
        const root = makeRoot();
        makeCase(root, 'b_case', { 'problem.txt': 'b_case: 大きさが違います', 'expected.png': 'E', 'actual.png': 'A' });
        makeCase(root, 'a_case', {
            'problem.txt': 'a_case: 違いがあります',
            'expected.png': 'E',
            'actual.png': 'A',
            'diff.png': 'D',
        });

        const failures = readFailures(root);

        expect(failures.map((item) => item.name)).toEqual(['a_case', 'b_case']);
        expect(failures[0]?.images.map((image) => image.label)).toEqual(['見本', '出力', '差分']);
        expect(failures[1]?.images.map((image) => image.label)).toEqual(['見本', '出力']);
        expect(failures[0]?.problem).toBe('a_case: 違いがあります');
    });

    test('絵は PNG の data URI にして、1枚の HTML に埋め込める形で持つ', () => {
        const root = makeRoot();
        makeCase(root, 'x', { 'problem.txt': 'x', 'expected.png': 'E' });

        // btoa(文) は、文を base64 にする。テストでは、本物の PNG でなく 'E' のような 1 文字を絵の代わりにする。
        expect(readFailures(root)[0]?.images[0]?.source).toBe(`data:image/png;base64,${btoa('E')}`);
    });

    test('フォルダが無いときと空のときは、失敗が無い', () => {
        expect(readFailures(join(tmpdir(), `paint-golden-none-${process.pid}`))).toEqual([]);
        expect(readFailures(makeRoot())).toEqual([]);
    });
});

describe('サマリと HTML', () => {
    // 絵 1 枚だけを持つ、落ちた見本の見本。
    const failures = [
        {
            name: 'rect_fill',
            problem: 'rect_fill: ±1 を超える違いが 3 チャンネルあります',
            images: [{ label: '見本', source: 'data:image/png;base64,AA==' }],
        },
    ];

    test('Markdown は、名前と説明を出し、絵は成果物にあることを書く', () => {
        const text = renderGoldenMarkdown(failures);
        expect(text).toContain('## ゴールデン画像の差分');
        expect(text).toContain('rect_fill');
        expect(text).toContain('3 チャンネル');
        expect(text).toContain('golden-report');
    });

    test('HTML は、見本・出力・差分の絵を並べ、絵の拡大でも画素の粒が見える', () => {
        const html = renderGoldenHtml(failures);
        expect(html).toContain('<img src="data:image/png;base64,AA=="');
        expect(html).toContain('image-rendering:pixelated');
    });

    test('HTML は、名前や説明の中の記号を文字にして、スクリプトを持たない', () => {
        const html = renderGoldenHtml([{ name: '<b>', problem: '<script>x</script>', images: [] }]);
        expect(html).toContain('&lt;script&gt;x&lt;/script&gt;');
        expect(html).not.toContain('<script');
    });
});

describe('フォルダから1ページを作る', () => {
    test('落ちた見本があれば、index.html と summary.md を書き、まとめを返す', () => {
        const root = makeRoot();
        makeCase(root, 'rect_fill', {
            'problem.txt': 'rect_fill: 違い',
            'expected.png': 'E',
            'actual.png': 'A',
            'diff.png': 'D',
        });

        const summary = buildGoldenReport(root);

        expect(summary).toContain('rect_fill');
        expect(readFileSync(join(root, 'summary.md'), 'utf8')).toBe(summary);
        expect(readFileSync(join(root, 'index.html'), 'utf8')).toContain('<img');
    });

    test('落ちた見本が無ければ、何も書かず、空の文を返す（サマリに何も足さない）', () => {
        const root = makeRoot();

        expect(buildGoldenReport(root)).toBe('');
        expect(buildGoldenReport(join(root, 'none'))).toBe('');
        expect(existsSync(join(root, 'index.html'))).toBe(false);
    });
});
