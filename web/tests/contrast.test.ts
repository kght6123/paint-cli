import { describe, expect, test } from 'vitest';
import { contrastRatio, overColor } from '../src/hooks/contrast.ts';

// toBeCloseTo(値, 桁) は、小数の誤差を許して近いか。toBeLessThan は「より小さい」。const stage: [number, number, number] は、3 つの数のタプルの型を書いた変数。
describe('contrastRatio（文字と背景の明るさの差）', () => {
    test('黒と白は 21、同じ色は 1', () => {
        expect(contrastRatio([0, 0, 0], [255, 255, 255])).toBeCloseTo(21, 5);
        expect(contrastRatio([120, 130, 140], [120, 130, 140])).toBeCloseTo(1, 5);
    });

    test('順番を入れ替えても同じ', () => {
        expect(contrastRatio([31, 35, 40], [247, 245, 240])).toBeCloseTo(
            contrastRatio([247, 245, 240], [31, 35, 40]),
            10,
        );
    });

    // 既知の値: #777777 と白は、約 4.48（WCAG の AA の 4.5 にわずかに届かない）。
    test('既知の値と合う', () => {
        expect(contrastRatio([119, 119, 119], [255, 255, 255])).toBeCloseTo(4.48, 2);
    });

    test('暗い背景に暗い文字は 4.5 に届かない（hover の崩れの再現）', () => {
        const stage: [number, number, number] = [14, 16, 20];
        const hovered = overColor([31, 35, 40, 0.1], stage);

        expect(contrastRatio([31, 35, 40], hovered)).toBeLessThan(4.5);
    });
});

describe('overColor（半透明の色を、背景に重ねた色）', () => {
    test('透明度 1 はそのまま、0 は背景のまま', () => {
        expect(overColor([10, 20, 30, 1], [200, 200, 200])).toEqual([10, 20, 30]);
        expect(overColor([10, 20, 30, 0], [200, 200, 200])).toEqual([200, 200, 200]);
    });

    test('半分の透明度は、2 つの真ん中', () => {
        expect(overColor([0, 0, 0, 0.5], [200, 100, 50])).toEqual([100, 50, 25]);
    });
});
