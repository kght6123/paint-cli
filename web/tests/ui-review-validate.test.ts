// 撮影結果（成果物）の検査（scripts/ui-review/validate.mts）のテスト。成果物は PR のコードが作る、信用できないデータなので、形・大きさ・id・画像の場所を厳しく確かめる。
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { imageFile, storyIdProblem } from '../scripts/ui-review/story-id.mts';
import { parseTarget, validateCapture } from '../scripts/ui-review/validate.mts';

const made: string[] = [];

afterEach(() => {
    made.splice(0).forEach((dir) => rmSync(dir, { force: true, recursive: true }));
});

// JPEG の先頭の 3 バイト（FF D8 FF）に、少しの中身を足したもの。
const JPEG = Buffer.concat([Buffer.from([0xff, 0xd8, 0xff]), Buffer.from('xxxx')]);

// 正しい見本 1 件（画像つき）。extra で一部だけ替えた見本を作る。
function story(extra: Record<string, unknown> = {}): Record<string, unknown> {
    return {
        id: 'a--one',
        title: 'A',
        name: 'One',
        status: 'changed',
        headHash: 'a'.repeat(64),
        diffPixels: 10,
        diffRatio: 0.01,
        unstable: false,
        base: 'images/a--one.base.jpg',
        head: 'images/a--one.head.jpg',
        diff: 'images/a--one.diff.jpg',
        ...extra,
    };
}

// 撮影結果のフォルダを作る。report.json と、見本の画像（images/a--one.{base,head,diff}.jpg）を書く。
function capture(stories: Record<string, unknown>[] = [story()], extra: Record<string, unknown> = {}): string {
    const dir = mkdtempSync(join(tmpdir(), 'paint-ui-validate-'));
    made.push(dir);
    mkdirSync(join(dir, 'images'));
    ['base', 'head', 'diff'].forEach((kind) => writeFileSync(join(dir, `images/a--one.${kind}.jpg`), JPEG));
    const report = { baseSha: 'abc1234', headSha: 'def5678', stories, errors: [], ...extra };
    writeFileSync(join(dir, 'report.json'), JSON.stringify(report));
    return dir;
}

describe('正しい撮影結果', () => {
    test('そのまま通り、中身が読める', async () => {
        const report = await validateCapture(capture());

        expect(report.stories.map((item) => item.id)).toEqual(['a--one']);
        expect(report.stories[0]?.diff).toBe('images/a--one.diff.jpg');
    });

    test('画像が無い見本（変化なし・追加の base など）と、noiseCount・errors も通る', async () => {
        const plain = story({ status: 'unchanged', base: undefined, head: undefined, diff: undefined, noise: true });
        const report = await validateCapture(
            capture([plain], { noiseCount: 1, errors: [{ id: 'bad-one', message: '失敗' }] }),
        );

        expect(report.noiseCount).toBe(1);
        expect(report.errors).toEqual([{ id: 'bad-one', message: '失敗' }]);
    });
});

describe('撮影が付けた名前を、検査が読み戻す', () => {
    // 本物の Storybook の id の形（. と - と _ を含む）。画像は、撮影と同じ imageFile で名前を付ける。
    test.each(['components-atoms-button--primary', 'v1.2-card--wide_layout', 'a.b.c--d'])(
        'id「%s」の見本は、撮影の名前の画像つきで通る',
        async (id) => {
            const dir = mkdtempSync(join(tmpdir(), 'paint-ui-validate-'));
            made.push(dir);
            mkdirSync(join(dir, 'images'));
            // as const は、並びを「この 3 つの文字だけ」の型として読ませる（imageFile の kind の型に合わせる）。
            const kinds = ['base', 'head', 'diff'] as const;
            kinds.forEach((kind) => writeFileSync(join(dir, imageFile(id, kind)), JPEG));
            // { base: ..., head: ..., diff: ... } は、名前と値の組を持つ値（オブジェクト）。story({ id, ...files }) の ... は、中身を並べて広げる。
            const files = { base: imageFile(id, 'base'), head: imageFile(id, 'head'), diff: imageFile(id, 'diff') };
            const report = { baseSha: null, headSha: null, stories: [story({ id, ...files })], errors: [] };
            writeFileSync(join(dir, 'report.json'), JSON.stringify(report));

            const checked = await validateCapture(dir);

            // toBeNull は、null であること（使えない理由が無い）。toEqual は、中身が同じこと。
            expect(storyIdProblem(id)).toBeNull();
            expect(checked.stories.map((item) => item.id)).toEqual([id]);
        },
    );
});

describe('report.json の形と大きさ', () => {
    test('report.json が無い・JSON が壊れている・配列でなければ、止まる', async () => {
        const empty = mkdtempSync(join(tmpdir(), 'paint-ui-validate-'));
        made.push(empty);
        await expect(validateCapture(empty)).rejects.toThrow('report.json');

        const broken = capture();
        writeFileSync(join(broken, 'report.json'), '{');
        await expect(validateCapture(broken)).rejects.toThrow('JSON');

        await expect(validateCapture(capture([], { stories: 'x' }))).rejects.toThrow('stories');
    });

    test('大きすぎる report.json・見本の数・画像の合計は、止まる', async () => {
        const dir = capture();
        await expect(validateCapture(dir, { reportBytes: 10 })).rejects.toThrow('大きすぎ');
        await expect(validateCapture(dir, { stories: 0 })).rejects.toThrow('多すぎ');
        await expect(validateCapture(dir, { totalBytes: 10 })).rejects.toThrow('合計');
        await expect(validateCapture(dir, { imageBytes: 5 })).rejects.toThrow('大きすぎ');
    });

    test.each([
        ['状態が決まった 4 つのどれでもない', { status: 'weird' }],
        ['id に空白や --> や ../ が入っている', { id: 'a b' }],
        ['id が空', { id: '' }],
        ['id が長すぎる', { id: 'a'.repeat(201) }],
        ['指紋が sha256（64 文字の 16 進）でない', { headHash: 'zzz' }],
        ['違う画素の割合が 1 を超える', { diffRatio: 2 }],
        ['違う画素が負', { diffPixels: -1 }],
        ['unstable が真偽でない', { unstable: 'no' }],
        ['title が文字でない', { title: 1 }],
        ['name が長すぎる', { name: 'n'.repeat(301) }],
    ])('見本の項目が不正（%s）なら、止まる', async (_label, extra) => {
        await expect(validateCapture(capture([story(extra)]))).rejects.toThrow('見本');
    });

    test('同じ id が 2 つあれば、止まる', async () => {
        await expect(validateCapture(capture([story(), story()]))).rejects.toThrow('重複');
    });

    test('errors の id・message が不正なら、止まる', async () => {
        await expect(validateCapture(capture([], { errors: [{ id: 'a b', message: 'x' }] }))).rejects.toThrow('errors');
        await expect(validateCapture(capture([], { errors: [{ id: 'ok', message: 1 }] }))).rejects.toThrow('errors');
    });
});

describe('画像の場所と中身', () => {
    test.each([
        ['images/ の外', '../report.json'],
        ['絶対のパス', '/etc/passwd'],
        ['途中に ..', 'images/../report.json'],
        ['種類（diff）が合わない', 'images/a--one.head.jpg'],
        ['拡張子が違う', 'images/a--one.diff.png'],
    ])('画像の場所が不正（%s）なら、止まる', async (_label, path) => {
        await expect(validateCapture(capture([story({ diff: path })]))).rejects.toThrow('画像');
    });

    test('画像が無い・シンボリックリンク・JPEG でないものは、止まる', async () => {
        const missing = capture();
        rmSync(join(missing, 'images/a--one.diff.jpg'));
        await expect(validateCapture(missing)).rejects.toThrow('画像');

        const link = capture();
        rmSync(join(link, 'images/a--one.diff.jpg'));
        symlinkSync('/etc/hosts', join(link, 'images/a--one.diff.jpg'));
        await expect(validateCapture(link)).rejects.toThrow('画像');

        const text = capture();
        writeFileSync(join(text, 'images/a--one.diff.jpg'), 'not a jpeg');
        await expect(validateCapture(text)).rejects.toThrow('JPEG');
    });
});

describe('画像の id と images/ フォルダ', () => {
    test('画像の名前の id が、その見本の id と違えば、止まる（ほかの見本の画像を借りられない）', async () => {
        const dir = capture([story({ id: 'other', diff: 'images/a--one.diff.jpg' })]);

        await expect(validateCapture(dir)).rejects.toThrow('画像');
    });

    test('images/ フォルダ自体がシンボリックリンクなら、止まる', async () => {
        const dir = capture();
        const elsewhere = mkdtempSync(join(tmpdir(), 'paint-ui-validate-'));
        made.push(elsewhere);
        ['base', 'head', 'diff'].forEach((kind) => writeFileSync(join(elsewhere, `a--one.${kind}.jpg`), JPEG));
        rmSync(join(dir, 'images'), { force: true, recursive: true });
        symlinkSync(elsewhere, join(dir, 'images'));

        await expect(validateCapture(dir)).rejects.toThrow('images');
    });
});

describe('公開の対象（PR の番号と head の SHA）', () => {
    test('数字だけの番号と、40 文字の小文字の 16 進の SHA は、通る', () => {
        expect(parseTarget('12', 'a'.repeat(40))).toEqual({ pr: 12, head: 'a'.repeat(40) });
    });

    test.each([
        ['', 'a'.repeat(40)],
        ['0x1', 'a'.repeat(40)],
        ['1; rm', 'a'.repeat(40)],
        ['0', 'a'.repeat(40)],
        ['12', 'abc'],
        ['12', 'A'.repeat(40)],
        ['12', `${'a'.repeat(39)}/`],
    ])('番号 %j・SHA %j は、止まる', (pr, head) => {
        expect(() => parseTarget(pr, head)).toThrow('PR');
    });
});
