import { describe, expect, test } from 'vitest';
import { bboxStyle, describeDiff, parseDiff } from '../src/hooks/diff.ts';

const valid = {
    from: { checkpoint_id: 'cp-0001' },
    changed_pixels: 704,
    bbox: { x: 8, y: 8, w: 32, h: 22 },
    size_changed: false,
    canvas: { width: 64, height: 40 },
    regions: { added: [], changed: ['r1'], removed: [] },
};

describe('parseDiff（API の答えを確かめて読む）', () => {
    test('形が合っていれば、必要な項目だけ取り出す', () => {
        expect(parseDiff(valid)).toEqual({
            changed_pixels: 704,
            bbox: { x: 8, y: 8, w: 32, h: 22 },
            size_changed: false,
            canvas: { width: 64, height: 40 },
            regions: { added: [], changed: ['r1'], removed: [] },
        });
    });

    test('差が無いとき（bbox が null）も読める', () => {
        expect(parseDiff({ ...valid, changed_pixels: 0, bbox: null })?.bbox).toBeNull();
    });

    test.each([
        ['null', null],
        ['画素数が文字', { ...valid, changed_pixels: '1' }],
        ['bbox が配列', { ...valid, bbox: [] }],
        ['bbox の幅が無い', { ...valid, bbox: { x: 0, y: 0, h: 1 } }],
        ['canvas が無い', { ...valid, canvas: undefined }],
        ['regions が id の並びでない', { ...valid, regions: { added: 'a', changed: [], removed: [] } }],
        ['大きさの違いが数', { ...valid, size_changed: 1 }],
    ])('形が合わない答え（%s）は undefined', (_name, value) => {
        expect(parseDiff(value)).toBeUndefined();
    });
});

describe('describeDiff（比べた結果の説明）', () => {
    const diff = parseDiff(valid);

    test('変わった画素と範囲と領域の数を出す', () => {
        expect(describeDiff(diff!)).toBe('変更 704 画素 ・ 範囲 (8, 8) 32×22 ・ 領域 追加 0 ・ 変更 1 ・ 削除 0');
    });

    test('bbox が null なら、変更なし', () => {
        expect(describeDiff({ ...diff!, changed_pixels: 0, bbox: null })).toBe('変更なし');
    });

    test('大きさが違うときは、そのことを先に出す', () => {
        expect(describeDiff({ ...diff!, size_changed: true })).toMatch(/^大きさが違います ・ 変更 704 画素/);
    });
});

describe('bboxStyle（枠の位置を、絵に対する割合にする）', () => {
    test('絵の左上と大きさを、% で返す', () => {
        expect(bboxStyle({ x: 8, y: 10, w: 32, h: 20 }, { width: 64, height: 40 })).toEqual({
            left: '12.5%',
            top: '25%',
            width: '50%',
            height: '50%',
        });
    });
});
