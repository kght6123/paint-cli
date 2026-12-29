// 変異テストの結果（scripts/mutants-report/）のテスト。cargo-mutants が書く mutants.out の txt を読み、ジョブのサマリ（Markdown）にまとめる。
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import {
    buildMutantsReport,
    parseMutants,
    readOutcomes,
    renderMutantsMarkdown,
} from '../scripts/mutants-report/report.mts';
import type { Outcomes } from '../scripts/mutants-report/report.mts';

const made: string[] = [];

function makeDir(files: Record<string, string>): string {
    const dir = mkdtempSync(join(tmpdir(), 'paint-mutants-report-'));
    made.push(dir);
    Object.entries(files).forEach(([name, text]) => writeFileSync(join(dir, name), text));
    return dir;
}

function outcomes(missed: string[], other: Partial<Outcomes> = {}): Outcomes {
    return { missed: parseMutants(missed.join('\n')), caught: [], timeout: [], unviable: [], ...other };
}

afterEach(() => {
    made.splice(0).forEach((dir) => rmSync(dir, { force: true, recursive: true }));
});

describe('変異の行の読み込み', () => {
    test('場所（ファイルと行）と変異の中身に分ける', () => {
        const mutants = parseMutants('crates/paint-domain/src/color.rs:12:5: replace clamp01 -> f32 with 0.0\n');

        expect(mutants).toEqual([
            { file: 'crates/paint-domain/src/color.rs', line: 12, text: 'replace clamp01 -> f32 with 0.0' },
        ]);
    });

    test('形が違う行は、場所なしで丸ごと中身にし、空の行は捨てる', () => {
        const mutants = parseMutants('\nなにかの行\n   \n');

        expect(mutants).toEqual([{ file: '', line: null, text: 'なにかの行' }]);
    });
});

describe('mutants.out の読み込み', () => {
    test('4つの txt を区分ごとに読み、無い区分は0件にする', () => {
        const dir = makeDir({
            'missed.txt': 'a.rs:1:1: replace f with ()\nb.rs:2:3: delete !\n',
            'caught.txt': 'c.rs:5:1: replace g with 1\n',
        });

        const found = readOutcomes(dir);

        expect(found?.missed.map((item) => item.file)).toEqual(['a.rs', 'b.rs']);
        expect(found?.caught).toHaveLength(1);
        expect(found?.timeout).toEqual([]);
        expect(found?.unviable).toEqual([]);
    });

    test('フォルダが無いときは、結果なしにする', () => {
        expect(readOutcomes(join(tmpdir(), `paint-mutants-none-${process.pid}`))).toBeNull();
    });
});

describe('サマリの文', () => {
    test('生き残った変異は、場所と中身を表にして出し、件数の表も付ける', () => {
        const text = renderMutantsMarkdown(
            outcomes(['a.rs:10:5: replace f -> bool with true'], {
                caught: parseMutants('b.rs:1:1: x\nb.rs:2:1: y'),
                unviable: parseMutants('c.rs:1:1: z'),
            }),
            '2',
        );

        expect(text).toContain('## 変異テスト（変えた行だけ）');
        expect(text).toContain('| 生き残った | 1 |');
        expect(text).toContain('| 捕まえた | 2 |');
        expect(text).toContain('| コンパイルできない | 1 |');
        expect(text).toContain('| `a.rs:10` | replace f -&gt; bool with true |');
        expect(text).toContain('失敗にはしません');
    });

    test('生き残りが無いときは、表を出さず、全部捕まえたと書く', () => {
        const text = renderMutantsMarkdown(outcomes([], { caught: parseMutants('b.rs:1:1: x') }), '0');

        expect(text).toContain('全ての変異をテストが捕まえました');
        expect(text).not.toContain('### 生き残った変異');
    });

    test('変異の対象が0件のときは、そう書く', () => {
        expect(renderMutantsMarkdown(outcomes([]), '0')).toContain('変異の対象になる行が 0 件');
    });
});

describe('サマリの文（理由と記号）', () => {
    test('Rust の変更が無くて飛ばしたときは、そう書き、件数の表は出さない', () => {
        const text = renderMutantsMarkdown(null, 'skip');

        expect(text).toContain('Rust のファイルの変更が無い');
        expect(text).not.toContain('| 区分 |');
    });

    test('終了コードごとに、理由を書く', () => {
        const base = outcomes([]);

        expect(renderMutantsMarkdown(base, '3')).toContain('時間切れ');
        expect(renderMutantsMarkdown(base, '4')).toContain('変異を入れる前のテストが失敗');
        expect(renderMutantsMarkdown(base, '5')).toContain('実行できませんでした（終了コード 5）');
        expect(renderMutantsMarkdown(null, 'unknown')).toContain('途中で止まりました');
    });

    test('表の中の記号は、Markdown と HTML として読まれないよう替える', () => {
        const text = renderMutantsMarkdown(outcomes(['a|b.rs:1:1: <b>x</b> `y` | z']), '2');

        expect(text).not.toContain('<b>');
        expect(text).toContain('&lt;b&gt;x&lt;/b&gt;');
        expect(text).toContain('\\|');
        expect(text).toContain("'y'");
    });

    test('生き残りが多いときは、先頭の分だけ出し、残りの数を書く', () => {
        const many = Array.from({ length: 60 }, (_, index) => `a.rs:${index + 1}:1: replace f with ()`);

        const text = renderMutantsMarkdown(outcomes(many), '2');

        expect(text).toContain('| `a.rs:50` |');
        expect(text).not.toContain('| `a.rs:51` |');
        expect(text).toContain('ほか 10 件');
    });
});

describe('フォルダからサマリまで', () => {
    test('mutants.out と終了コードから、サマリを作る', () => {
        const dir = makeDir({
            'missed.txt': 'a.rs:3:1: replace f with ()\n',
            'caught.txt': 'a.rs:4:1: replace g with ()\n',
        });

        const text = buildMutantsReport(dir, '2');

        expect(text).toContain('| 生き残った | 1 |');
        expect(text).toContain('| `a.rs:3` |');
    });

    test('mutants.out が無くて終了コードも分からないときは、途中で止まったと書く', () => {
        const dir = join(makeDir({}), 'none');

        expect(buildMutantsReport(dir, 'unknown')).toContain('途中で止まりました');
    });
});
