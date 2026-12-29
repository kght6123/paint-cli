// 見本の id に許す文字（撮影と検査が同じものを読む）と、画像の場所の名前（scripts/ui-review/story-id.mts）のテスト。
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { runCapture } from '../scripts/ui-review/run-capture.mts';
import { IMAGE_RE, STORY_ID_CHARS, assertStoryIds, imageFile, storyIdProblem } from '../scripts/ui-review/story-id.mts';

// 本物の Storybook の id の形（小文字・数字・- と --）と、. や _ を含む形。
const REAL_IDS = ['components-atoms-button--primary', 'example-page--logged-out', 'v1.2-card--wide_layout', 'a'];

describe('見本の id', () => {
    test.each(REAL_IDS)('本物の Storybook の id「%s」は通る', (id) => {
        expect(storyIdProblem(id)).toBeNull();
    });

    test.each([
        ['空', ''],
        ['空白を含む', 'a b'],
        ['/ を含む', 'a/b'],
        ['< を含む', 'a<b'],
        ['日本語を含む', 'ボタン--主'],
        ['- で始まる', '-a'],
        ['201 文字', 'a'.repeat(201)],
    ])('合わない id（%s）は、理由を返す', (_name, id) => {
        const reason = storyIdProblem(id);
        expect(reason).not.toBeNull();
        expect(reason).toContain(STORY_ID_CHARS);
    });

    test('合わない id があれば、どの id がなぜだめかを書いた例外で止まる', () => {
        expect(() => assertStoryIds(['ok--a', 'bad id', 'x/y'])).toThrow(/見本の id が使えません.*bad id/s);
        expect(() => assertStoryIds(['ok--a', 'bad id'])).toThrow(STORY_ID_CHARS);
        expect(() => assertStoryIds(REAL_IDS)).not.toThrow();
    });
});

describe('画像の場所', () => {
    test.each(REAL_IDS)('撮影が付ける名前は、検査が id と種類を読み戻せる（id「%s」）', (id) => {
        const found = IMAGE_RE.exec(imageFile(id, 'head'));
        expect(found?.[1]).toBe(id);
        expect(found?.[2]).toBe('head');
    });

    test('id の . は、画像の名前でも . のまま残る（_ に変えない）', () => {
        expect(imageFile('v1.2-card--wide', 'diff')).toBe('images/v1.2-card--wide.diff.jpg');
    });
});

describe('撮影は、合わない id を撮る前に止める', () => {
    const made: string[] = [];

    afterEach(() => {
        made.splice(0).forEach((dir) => rmSync(dir, { force: true, recursive: true }));
    });

    test('head の Storybook に合わない id があれば、どの id がなぜだめかを書いて、撮らずに失敗する', async () => {
        const root = mkdtempSync(join(tmpdir(), 'paint-ui-id-'));
        made.push(root);
        const head = join(root, 'head');
        mkdirSync(head);
        const entries = { 'a b': { id: 'a b', type: 'story', title: 'T', name: 'N' } };
        writeFileSync(join(head, 'index.json'), JSON.stringify({ entries }));

        const run = runCapture({ head, out: join(root, 'out'), noiseRatio: 0 });

        await expect(run).rejects.toThrow(/見本の id が使えません.*a b/s);
    });
});
