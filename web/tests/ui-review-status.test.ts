// 見本ごとの状態（変更・追加・削除・変化なし）を決める部品（scripts/ui-review/status.mts）のテスト。
import { describe, expect, test } from 'vitest';
import { initialStatus, noiseLimit, pickStatus } from '../scripts/ui-review/status.mts';

describe('ノイズとみなす画素数の上限', () => {
    test.each([
        ['', 50],
        [undefined, 50],
        ['abc', 50],
        ['-1', 50],
        ['1.5', 50],
        ['0', 0],
        ['10', 10],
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
    test('違う画素が 0 なら変化なし、1 つ以上なら変更', () => {
        expect(pickStatus(null, 0, 50)).toEqual({ status: 'unchanged', noise: false });
        expect(pickStatus(null, 500, 50)).toEqual({ status: 'changed', noise: false });
    });

    test('違いが上限以下ならノイズとして、変化なしにして、印を付ける', () => {
        expect(pickStatus(null, 50, 50)).toEqual({ status: 'unchanged', noise: true });
        expect(pickStatus(null, 51, 50)).toEqual({ status: 'changed', noise: false });
    });

    test('追加・削除・先に決まった状態は、画素の数で変わらない', () => {
        expect(pickStatus('added', null, 50)).toEqual({ status: 'added', noise: false });
        expect(pickStatus('removed', null, 50)).toEqual({ status: 'removed', noise: false });
        expect(pickStatus('unchanged', 999, 50)).toEqual({ status: 'unchanged', noise: false });
    });
});
