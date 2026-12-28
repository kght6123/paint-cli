import { describe, expect, test } from 'vitest';
import { FIT, fitScale, isPixelated, wheelFactor, zoomLabel, zoomReducer } from '../src/hooks/zoom.ts';
import type { ZoomState } from '../src/hooks/zoom.ts';

// FIT_SCALE は、テストで使う「画面に合わせたときの倍率」（2 倍）。free(scale, x, y) は、拡大している状態を作る小さな関数（x と y の既定値は 0）。
const FIT_SCALE = 2;
const free = (scale: number, x = 0, y = 0): ZoomState => ({ fit: false, scale, x, y });

describe('fitScale（画面に合わせたときの倍率）', () => {
    test('幅と高さのうち、先に収まる小さいほうに合わせる', () => {
        expect(fitScale(640, 400, 320, 100)).toBe(2);
        expect(fitScale(640, 100, 320, 200)).toBe(0.5);
    });

    test('絵の大きさが 0 のときは 1', () => {
        expect(fitScale(640, 400, 0, 0)).toBe(1);
    });
});

// toBe は同じ物か（FIT のような決まった値は、新しく作らず同じものを返す）、toEqual は中身が等しいか。
describe('zoomReducer（拡大の状態）', () => {
    test('最初は、画面に合わせた状態', () => {
        expect(FIT).toEqual({ fit: true, scale: 1, x: 0, y: 0 });
    });

    test('等倍にすると、画素 1 つが 1 の大きさで、真ん中に置く', () => {
        expect(zoomReducer(FIT, { type: 'actual' })).toEqual(free(1));
    });

    test('画面に合わせると、拡大も移動も戻る', () => {
        expect(zoomReducer(free(8, 30, -20), { type: 'fit' })).toBe(FIT);
    });

    test('画面に合わせた状態から拡大すると、そのときの倍率に掛けた倍率になる', () => {
        const state = zoomReducer(FIT, { type: 'zoomBy', factor: 2, px: 0, py: 0, fit: FIT_SCALE });

        expect(state).toEqual(free(4));
    });

    test('カーソルの下の点は、拡大しても同じ場所に残る', () => {
        const state = zoomReducer(free(4), { type: 'zoomBy', factor: 2, px: 100, py: 50, fit: FIT_SCALE });

        expect(state).toEqual(free(8, -100, -50));
    });

    // 大きい絵は、画面に合わせた倍率（fit）が 1 より小さい（ここでは 0.5）。下限はその fit で、それより小さくはならず、画面に合わせた状態に戻る。
    test('大きい絵は、画面に合わせた倍率より小さくはならず、画面に合わせた状態に戻る', () => {
        const zoom = (state: ZoomState) => zoomReducer(state, { type: 'zoomBy', factor: 0.5, px: 0, py: 0, fit: 0.5 });

        expect(zoom(free(0.6))).toBe(FIT);
        expect(zoom(FIT)).toBe(FIT);
    });
});

describe('zoomReducer（小さい絵の下限）', () => {
    // 小さい絵（64×40）は、画面に合わせると 10 倍（fit = 10）。等倍（1）にしてから拡大・縮小しても、画面に合わせた状態に戻らない。倍率の下限は、画面に合わせた倍率と 1 の小さいほう。
    test('小さい絵で等倍にしたあと、拡大しても、画面に合わせた状態に戻らない', () => {
        const zoom = (factor: number) => zoomReducer(free(1), { type: 'zoomBy', factor, px: 0, py: 0, fit: 10 });

        expect(zoom(1.5)).toEqual(free(1.5));
        expect(zoom(1 / 1.5)).toEqual(free(1));
    });

    // 小さい絵（fit = 10）を画面に合わせた状態から、縮め続ける。縮めた結果が、元より大きくなってはいけない（以前は、等倍（1）以下で画面に合わせた状態（10 倍）に戻って、大きく跳んだ）。下限の等倍（1）に着いたら、そこで止まる。
    test('小さい絵を縮め続けても、元より大きくならず、等倍で止まる', () => {
        const sizes: number[] = [];
        let state: ZoomState = FIT;
        for (let step = 0; step < 10; step += 1) {
            state = zoomReducer(state, { type: 'zoomBy', factor: 1 / 1.5, px: 0, py: 0, fit: 10 });
            sizes.push(state.fit ? 10 : state.scale);
        }

        expect(sizes.every((size, index) => size <= (sizes[index - 1] ?? 10))).toBe(true);
        expect(state).toEqual(free(1));
        expect(zoomReducer(state, { type: 'zoomBy', factor: 0.5, px: 0, py: 0, fit: 10 })).toBe(state);
    });

    test('倍率には上限があり、上限では同じ状態のまま', () => {
        const top = zoomReducer(free(40), { type: 'zoomBy', factor: 100, px: 0, py: 0, fit: FIT_SCALE });

        expect(top.scale).toBe(64);
        expect(zoomReducer(top, { type: 'zoomBy', factor: 2, px: 0, py: 0, fit: FIT_SCALE })).toBe(top);
    });

    // 小さい絵（fit が 64 より大きい）では、上限の 64 倍より、最初から大きく見えている。拡大の操作で、64 倍に縮んではいけない。窓を狭めて fit が下がったあと（150 倍で拡大中に、fit が 40 になった）も同じ。
    // toBe は同じ物か。縮まない（倍率が同じ）ときは、新しい状態を作らず、受け取った状態をそのまま返す。(state, fit) => ... は、引数 2 つのアロー関数。
    test('64 倍より大きく見えているとき、拡大しても縮まない', () => {
        const zoom = (state: ZoomState, fit: number) =>
            zoomReducer(state, { type: 'zoomBy', factor: 1.5, px: 0, py: 0, fit });
        const wide = free(150);
        const edge = free(100);

        expect(zoom(FIT, 100)).toBe(FIT);
        expect(zoom(wide, 40)).toBe(wide);
        expect(zoom(edge, 100)).toBe(edge);
    });

    // 150 倍を半分（factor 0.5）にすると 75 倍。上限 64 に切り下げられない。
    test('64 倍より大きく見えているとき、縮小は今までどおり動く', () => {
        const state = zoomReducer(free(150), { type: 'zoomBy', factor: 0.5, px: 0, py: 0, fit: 40 });

        expect(state).toEqual(free(75));
    });

    test('拡大しているときだけ、ドラッグした分だけ移動する', () => {
        expect(zoomReducer(free(4, 10, 10), { type: 'pan', dx: 5, dy: -3 })).toEqual(free(4, 15, 7));
        expect(zoomReducer(FIT, { type: 'pan', dx: 5, dy: -3 })).toBe(FIT);
    });
});

// toBeGreaterThan と toBeLessThan は、「より大きい」「より小さい」。toBeCloseTo は小数の誤差を許す。
describe('wheelFactor（ホイールの回転から、拡大の掛け率）', () => {
    // deltaMode は、deltaY の単位。0 は画素、1 は行（1 行 = 16 画素として換算）、2 はページ（1 ページ = 400 画素として換算）。
    test('行やページ単位のホイールは、画素に換算する', () => {
        expect(wheelFactor(-3, 1)).toBeCloseTo(wheelFactor(-48, 0));
        expect(wheelFactor(-1, 2)).toBeCloseTo(wheelFactor(-400, 0));
        expect(wheelFactor(-100, 0)).toBe(wheelFactor(-100));
    });

    test('上に回す（deltaY が負）と拡大、下に回すと縮小で、同じ量なら逆数', () => {
        expect(wheelFactor(-100)).toBeGreaterThan(1);
        expect(wheelFactor(100)).toBeLessThan(1);
        expect(wheelFactor(-100) * wheelFactor(100)).toBeCloseTo(1);
    });
});

describe('isPixelated と zoomLabel（画素が見える表示と、倍率の文字）', () => {
    test('4 倍以上に拡大したときだけ、画素が見える表示', () => {
        expect(isPixelated(free(3.9), 1)).toBe(false);
        expect(isPixelated(free(4), 1)).toBe(true);
    });

    // 画面に合わせた状態は、倍率が（絵の大きさと表示領域で決まる）fit の倍率。小さい絵を画面に合わせて大きく見せるときも、4 倍以上なら画素が見える表示。
    test('画面に合わせた状態でも、実際の倍率（fit の倍率）が 4 倍以上なら、画素が見える表示', () => {
        expect(isPixelated(FIT, 1.44)).toBe(false);
        expect(isPixelated(FIT, 7.2)).toBe(true);
    });

    test('画面に合わせた状態はその文字、拡大していれば % で出す', () => {
        expect(zoomLabel(FIT)).toBe('画面に合わせる');
        expect(zoomLabel(free(1.5))).toBe('150%');
    });
});
