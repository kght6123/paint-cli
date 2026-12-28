import { describe, expect, test } from 'vitest';
import { canvasOf, fitStyle, layerStyle } from '../src/hooks/stage.ts';

// toEqual で、style の項目（aspectRatio と width）の文字が、そのとおりか確かめる。
describe('fitStyle（絵の縦横比を保って、舞台に収める大きさ）', () => {
    test('縦横比と、舞台の幅・高さに収まる幅を返す', () => {
        expect(fitStyle(320, 200)).toEqual({ aspectRatio: '320 / 200', width: 'min(100cqw, 1.600000 * 100cqh)' });
    });
});

// 大きさが 0 のとき、0 で割ると Infinity になり、min(100cqw, Infinity * 100cqh) は使えない CSS になる。舞台いっぱいの大きさに置き換える。
describe('fitStyle（大きさが 0 のとき）', () => {
    test('高さが 0 でも、無効な CSS を作らず、舞台いっぱいにする', () => {
        expect(fitStyle(320, 0)).toEqual({ width: '100cqw', height: '100cqh' });
        expect(fitStyle(0, 0)).toEqual({ width: '100cqw', height: '100cqh' });
    });
});

// DESIGN §5 の diff と同じ決まり: 幅も高さも大きいほうの台紙に、左上を合わせて重ねる。
describe('canvasOf（2 枚を重ねる台紙の大きさ）', () => {
    test('幅も高さも、大きいほうになる', () => {
        expect(canvasOf({ width: 64, height: 40 }, { width: 32, height: 80 })).toEqual({ width: 64, height: 80 });
    });
});

describe('layerStyle（台紙の中での、絵の置き場所）', () => {
    test('左上に合わせ、台紙に対する割合の大きさにする（引き伸ばさない）', () => {
        const canvas = { width: 64, height: 80 };

        expect(layerStyle({ width: 32, height: 40 }, canvas)).toEqual({
            left: 0,
            top: 0,
            width: '50%',
            height: '50%',
        });
        expect(layerStyle(canvas, canvas)).toEqual({ left: 0, top: 0, width: '100%', height: '100%' });
    });
});
