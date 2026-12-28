import { describe, expect, test } from 'vitest';
import { CURRENT } from '../src/hooks/viewer.ts';
import { INITIAL_WIPE, keyRatio, pointerRatio, wipeReducer } from '../src/hooks/wipe.ts';

describe('wipeReducer（ワイプ比較の状態）', () => {
    test('最初は閉じていて、境目は真ん中、後ろは現在', () => {
        expect(INITIAL_WIPE).toEqual({ open: false, before: undefined, after: CURRENT, ratio: 0.5 });
    });

    test('切り替えると、開いたり閉じたりする', () => {
        const opened = wipeReducer(INITIAL_WIPE, { type: 'toggle' });

        expect(opened.open).toBe(true);
        expect(wipeReducer(opened, { type: 'toggle' }).open).toBe(false);
    });

    test('前と後ろのチェックポイントを選べる', () => {
        const picked = wipeReducer(wipeReducer(INITIAL_WIPE, { type: 'before', id: 'cp-0001' }), {
            type: 'after',
            id: 'cp-0002',
        });

        expect(picked.before).toBe('cp-0001');
        expect(picked.after).toBe('cp-0002');
    });

    test('境目は 0 から 1 の間に収める', () => {
        expect(wipeReducer(INITIAL_WIPE, { type: 'ratio', ratio: 0.25 }).ratio).toBe(0.25);
        expect(wipeReducer(INITIAL_WIPE, { type: 'ratio', ratio: -3 }).ratio).toBe(0);
        expect(wipeReducer(INITIAL_WIPE, { type: 'ratio', ratio: 7 }).ratio).toBe(1);
    });

    test('同じ値を選び直しても、同じ状態のまま', () => {
        const state = wipeReducer(INITIAL_WIPE, { type: 'ratio', ratio: 0.3 });

        expect(wipeReducer(state, { type: 'ratio', ratio: 0.3 })).toBe(state);
        expect(wipeReducer(state, { type: 'after', id: CURRENT })).toBe(state);
    });
});

describe('pointerRatio（ポインターの位置から境目の割合）', () => {
    test('左端を 0、右端を 1 として割合にする', () => {
        expect(pointerRatio(100, 100, 200)).toBe(0);
        expect(pointerRatio(200, 100, 200)).toBe(0.5);
        expect(pointerRatio(300, 100, 200)).toBe(1);
    });

    test('はみ出しても 0 から 1 に収める', () => {
        expect(pointerRatio(0, 100, 200)).toBe(0);
        expect(pointerRatio(900, 100, 200)).toBe(1);
    });

    test('幅が 0 のときは真ん中にする', () => {
        expect(pointerRatio(10, 10, 0)).toBe(0.5);
    });
});

describe('keyRatio（キーで境目を動かす）', () => {
    test('左右の矢印で 5% ずつ動く', () => {
        expect(keyRatio('ArrowLeft', 0.5)).toBeCloseTo(0.45);
        expect(keyRatio('ArrowRight', 0.5)).toBeCloseTo(0.55);
    });

    test('Home と End は両端に動く', () => {
        expect(keyRatio('Home', 0.5)).toBe(0);
        expect(keyRatio('End', 0.5)).toBe(1);
    });

    test('ほかのキーは何もしない', () => {
        expect(keyRatio('a', 0.5)).toBeUndefined();
    });
});
