// 画面の差分の 1 枚の HTML（scripts/ui-review/render-html.mts）のテスト。report.json と画像ファイルから、外を読み込まない HTML を作る。
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { renderHtml } from '../scripts/ui-review/render-html.mts';
import type { Report, ReportStory } from '../scripts/ui-review/report.mts';

const made: string[] = [];

// 一時フォルダに、report.json の場所と、画像の見本（中身は 1 文字）を作る。
function makeRoot(): string {
    const root = mkdtempSync(join(tmpdir(), 'paint-ui-html-'));
    made.push(root);
    mkdirSync(join(root, 'images'));
    ['b', 'h', 'd'].forEach((kind) => writeFileSync(join(root, 'images', `s.${kind}.jpg`), kind));
    return root;
}

// Partial<型> は、その型の項目を全部「あってもなくてもよい」にした型。{ ...既定の値, ...extra } で、一部だけ上書きした見本を作る。
function story(extra: Partial<ReportStory>): ReportStory {
    return {
        id: 's',
        title: 'T',
        name: 'N',
        status: 'changed',
        headHash: 'h1',
        diffPixels: 10,
        diffRatio: 0.0123,
        unstable: false,
        base: 'images/s.b.jpg',
        head: 'images/s.h.jpg',
        diff: 'images/s.d.jpg',
        ...extra,
    };
}

// commentUrl: string | null = null は、型と初期値（渡されなければ null）。
async function render(report: Partial<Report>, commentUrl: string | null = null): Promise<string> {
    const root = makeRoot();
    const full: Report = { baseSha: 'abcdef1234', headSha: '1234567890', stories: [], errors: [], ...report };
    return renderHtml({ report: full, reportPath: join(root, 'report.json'), pr: '7', commentUrl });
}

afterEach(() => {
    made.splice(0).forEach((dir) => rmSync(dir, { force: true, recursive: true }));
});

describe('変わった画面のカード', () => {
    test('変更は、変更前・変更後・差分の画像を data URI で埋め込み、3 つの表示の切り替えを持つ', async () => {
        const html = await render({ stories: [story({})] });

        expect(html).toContain(`src="data:image/jpeg;base64,${btoa('b')}"`);
        expect(html).toContain(`src="data:image/jpeg;base64,${btoa('d')}"`);
        expect(html).toContain('並べて表示');
        expect(html).toContain('スライダー');
        expect(html).toContain('差分 1.23%');
        expect(html).toContain('<span class="badge changed">変更</span>');
    });

    test('追加は、片方の画像だけで、切り替えも差分も出さない', async () => {
        const html = await render({ stories: [story({ status: 'added', base: undefined, diff: undefined })] });

        expect(html).toContain('変更前の画像なし');
        expect(html).not.toContain('スライダー');
        expect(html).toContain('<span class="badge added">追加</span>');
    });

    test('画面名の中の記号は文字にして、HTML を壊させない', async () => {
        const html = await render({ stories: [story({ title: '<b>A</b>', name: '"x"' })] });

        expect(html).toContain('&lt;b&gt;A&lt;/b&gt;');
        expect(html).toContain('&quot;x&quot;');
        expect(html).not.toContain('<b>A</b>');
    });

    test('画像が落ち着かないまま撮った画面には、警告を出す', async () => {
        const html = await render({ stories: [story({ unstable: true })] });

        expect(html).toContain('画像が落ち着かないまま撮影');
    });
});

describe('ページ全体', () => {
    test('状態ごとの件数と、短くした SHA を出す', async () => {
        const stories = [story({}), story({ id: 'u', status: 'unchanged' }), story({ id: 'v', status: 'unchanged' })];

        const html = await render({ stories });

        expect(html).toContain('<li>変更 1</li><li>追加 0</li><li>削除 0</li><li>変化なし 2</li><li>エラー 0</li>');
        expect(html).toContain('base <code>abcdef1</code> → head <code>1234567</code>');
    });

    test('変化が無ければ、その旨を書き、カードを出さない', async () => {
        const html = await render({ stories: [story({ status: 'unchanged' })] });

        expect(html).toContain('見た目の変化はありません');
        expect(html).not.toContain('class="card"');
    });

    test('撮影エラーは、承認できないことを添えて一覧にする', async () => {
        const html = await render({ errors: [{ id: 'e--x', message: 'Timeout <1>' }] });

        expect(html).toContain('撮影できなかった見本（1）');
        expect(html).toContain('e--x: Timeout &lt;1&gt;');
    });

    test('チェックリストのコメントの URL があればリンクにし、外のサイトでも開き方を限る', async () => {
        const html = await render({}, 'https://example.test/c');

        expect(html).toContain(
            '<a href="https://example.test/c" target="_blank" rel="noopener">PR のチェックリスト</a>',
        );
    });

    test('外のファイルを読み込まない（link・外の script・http の画像を持たない）', async () => {
        const html = await render({ stories: [story({})] });

        expect(html).not.toMatch(/<link|<script|src="https?:/);
    });
});

describe('ノイズとみなした見本の件数', () => {
    test('noiseCount があれば、「ノイズとみなした」件数を、変化なしとは別に出す', async () => {
        const html = await render({ stories: [story({ status: 'unchanged', noise: true })], noiseCount: 1 });

        expect(html).toContain('<li>ノイズ（変化なしに含む） 1</li>');
    });

    test('noiseCount が無い・0 なら、ノイズの件数は出さない', async () => {
        expect(await render({ stories: [story({})] })).not.toContain('ノイズ');
        expect(await render({ stories: [story({})], noiseCount: 0 })).not.toContain('ノイズ');
    });
});
