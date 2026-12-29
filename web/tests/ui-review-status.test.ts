// 見本ごとの状態（変更・追加・削除・変化なし）を決める部品（scripts/ui-review/status.mts）のテスト。
import { describe, expect, test } from 'vitest';
import { initialStatus, noiseLimit, pickStatus } from '../scripts/ui-review/status.mts';

describe('ノイズとみなす違いの割合の上限', () => {
    test.each([
        ['', 0.00001],
        [undefined, 0.00001],
        ['abc', 0.00001],
        ['-1', 0.00001],
        ['2', 0.00001],
        ['NaN', 0.00001],
        ['0', 0],
        ['0.0001', 0.0001],
        ['1', 1],
    ])('環境変数が %j のとき、上限は %j', (value, expected) => {
        expect(noiseLimit(value)).toBe(expected);
    });
});

describe('比べる前の状態', () => {
    const png = Buffer.from('a');

    test('base が無ければ追加、head が無ければ削除', () => {
        expect(initialStatus(null, png)).toBe('added');
        expect(initialStatus(png, null)).toBe('removed');
    });

    test('2 枚が 1 バイトも違わなければ、比べずに変化なし', () => {
        expect(initialStatus(png, Buffer.from('a'))).toBe('unchanged');
    });

    test('2 枚が違えば、画素で比べるまで決めない（null）', () => {
        expect(initialStatus(png, Buffer.from('b'))).toBeNull();
    });
});

describe('比べたあとの状態', () => {
    // 800 × 600 画素の画像（480000 画素）で、1 文字の差し替え（約 40 画素）と、描画のぶれ（3 画素）の割合。
    const LIMIT = 0.00001;
    const oneGlyph = 40 / 480_000;
    const jitter = 3 / 480_000;

    test('違いの割合が 0 なら変化なし、0 より大きければ変更', () => {
        expect(pickStatus(null, 0, LIMIT)).toEqual({ status: 'unchanged', noise: false });
        expect(pickStatus(null, 0.02, LIMIT)).toEqual({ status: 'changed', noise: false });
    });

    test('1 文字の差し替え（約 40 画素 / 480000）は、ノイズにせず、変更として見つける', () => {
        expect(pickStatus(null, oneGlyph, LIMIT)).toEqual({ status: 'changed', noise: false });
    });

    test('描画のぶれ（3 画素 / 480000）は、ノイズとして変化なしにし、印を付ける', () => {
        expect(pickStatus(null, jitter, LIMIT)).toEqual({ status: 'unchanged', noise: true });
    });

    test('上限ちょうどはノイズ、わずかに超えれば変更。上限 0 なら、どんな違いもノイズにしない', () => {
        expect(pickStatus(null, LIMIT, LIMIT).noise).toBe(true);
        expect(pickStatus(null, LIMIT * 1.01, LIMIT).status).toBe('changed');
        expect(pickStatus(null, jitter, 0)).toEqual({ status: 'changed', noise: false });
    });

    test('追加・削除・先に決まった状態は、割合で変わらない', () => {
        expect(pickStatus('added', null, LIMIT)).toEqual({ status: 'added', noise: false });
        expect(pickStatus('removed', null, LIMIT)).toEqual({ status: 'removed', noise: false });
        expect(pickStatus('unchanged', 0.5, LIMIT)).toEqual({ status: 'unchanged', noise: false });
    });
});
