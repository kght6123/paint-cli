import { describe, expect, test } from 'vitest';
import { CURRENT } from '../src/hooks/viewer.ts';
import type { CheckpointInfo } from '../src/hooks/viewer.ts';
import {
    INITIAL_WIPE,
    chooseCompare,
    compareOptions,
    keyRatio,
    pictureSize,
    pointerRatio,
    wipeReducer,
    wipeText,
} from '../src/hooks/wipe.ts';

// describe はテストをまとめる箱、test は 1 つのテスト、expect は「こうなるはず」と確かめる道具（lint-violations.test.ts と viewer.test.ts で説明済み）。toEqual は中身が等しいか、toBe は同じ値か、toBeCloseTo は小数の誤差を許して近いか、toBeUndefined は undefined か。reducer は React に頼らない関数なので、画面を出さずにテストできる。
describe('wipeReducer（ワイプ比較の状態）', () => {
    test('最初は閉じていて、境目は真ん中、後ろは現在', () => {
        expect(INITIAL_WIPE).toEqual({ open: false, before: undefined, after: CURRENT, ratio: 0.5 });
    });

    // { type: 'toggle' } は reducer に送る操作。opened.open が true なら開いている。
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

    // 範囲の外（-3 と 7）の値は、0 と 1 に収まる。
    test('境目は 0 から 1 の間に収める', () => {
        expect(wipeReducer(INITIAL_WIPE, { type: 'ratio', ratio: 0.25 }).ratio).toBe(0.25);
        expect(wipeReducer(INITIAL_WIPE, { type: 'ratio', ratio: -3 }).ratio).toBe(0);
        expect(wipeReducer(INITIAL_WIPE, { type: 'ratio', ratio: 7 }).ratio).toBe(1);
    });

    // toBe は、同じオブジェクトそのものか。同じ値を送ったとき、新しい state を作らず、元の state が返る。
    test('同じ値を選び直しても、同じ状態のまま', () => {
        const state = wipeReducer(INITIAL_WIPE, { type: 'ratio', ratio: 0.3 });

        expect(wipeReducer(state, { type: 'ratio', ratio: 0.3 })).toBe(state);
        expect(wipeReducer(state, { type: 'after', id: CURRENT })).toBe(state);
    });
});

// pointerRatio(ポインターの位置, 絵の左端, 絵の幅)。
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

// toBeCloseTo は、0.5 - 0.05 のような小数の足し引きの誤差を許す。
describe('keyRatio（キーで境目を動かす）', () => {
    test('左右の矢印で 5% ずつ動く', () => {
        expect(keyRatio('ArrowLeft', 0.5)).toBeCloseTo(0.45);
        expect(keyRatio('ArrowRight', 0.5)).toBeCloseTo(0.55);
    });

    test('Home と End は両端に動く', () => {
        expect(keyRatio('Home', 0.5)).toBe(0);
        expect(keyRatio('End', 0.5)).toBe(1);
    });

    test('PageUp と PageDown は、10% ずつ大きく動く', () => {
        expect(keyRatio('PageUp', 0.5)).toBeCloseTo(0.6);
        expect(keyRatio('PageDown', 0.5)).toBeCloseTo(0.4);
    });

    test('ほかのキーは何もしない', () => {
        expect(keyRatio('a', 0.5)).toBeUndefined();
    });
});

// checkpoint(id, name) は、テストで使う、チェックポイント 1 つを作る小さな関数（: CheckpointInfo は、戻り値の型）。
describe('compareOptions（比べる相手の選択肢）', () => {
    const checkpoint = (id: string, name: string): CheckpointInfo => ({
        id,
        name,
        seq: 1,
        project_revision: 1,
        restored_from: null,
        width: 4,
        height: 3,
    });

    test('現在を先頭に、チェックポイントを新しい順に並べる。名前が空なら id', () => {
        const options = compareOptions([checkpoint('cp-0001', '下描き'), checkpoint('cp-0002', '')]);

        expect(options).toEqual([
            { id: CURRENT, title: '現在' },
            { id: 'cp-0002', title: 'cp-0002' },
            { id: 'cp-0001', title: '下描き' },
        ]);
    });
});

// スライダーの aria-valuetext（読み上げる文）。数字だけでなく、何が何%か分かる。
describe('wipeText（境目の読み上げる文）', () => {
    test('前の絵と後ろの絵が、それぞれ何%見えているか', () => {
        expect(wipeText(0.25)).toBe('前の絵 25%、後ろの絵 75%');
    });
});

// 消えたチェックポイントが選ばれたまま（rollback などで履歴が変わったとき）は、選択を外して、初めの状態（前は最新のチェックポイント、後ろは現在）に戻す。
describe('chooseCompare（選んだ id が、いまの履歴にあるか）', () => {
    const list = [
        { id: 'cp-0001', name: '下描き', seq: 1, project_revision: 1, restored_from: null, width: 4, height: 3 },
        { id: 'cp-0002', name: '色', seq: 2, project_revision: 2, restored_from: null, width: 8, height: 6 },
    ];

    test('履歴にある id は、そのまま使う', () => {
        const wipe = { ...INITIAL_WIPE, before: 'cp-0001', after: 'cp-0002' };

        expect(chooseCompare(wipe, list)).toEqual({ before: 'cp-0001', after: 'cp-0002' });
    });

    test('消えた id は外し、前は最新、後ろは現在に戻す', () => {
        const wipe = { ...INITIAL_WIPE, before: 'cp-0099', after: 'cp-0098' };

        expect(chooseCompare(wipe, list)).toEqual({ before: 'cp-0002', after: CURRENT });
    });

    test('チェックポイントが無ければ、前も現在になる', () => {
        expect(chooseCompare(INITIAL_WIPE, [])).toEqual({ before: CURRENT, after: CURRENT });
    });
});

describe('pictureSize（id の絵の大きさ）', () => {
    test('チェックポイントはその大きさ、現在はプロジェクトの大きさ', () => {
        const project = {
            width: 64,
            height: 40,
            project_revision: 1,
            checkpoints: [
                { id: 'cp-0001', name: '', seq: 1, project_revision: 1, restored_from: null, width: 32, height: 20 },
            ],
        };

        expect(pictureSize(project, 'cp-0001')).toEqual({ width: 32, height: 20 });
        expect(pictureSize(project, CURRENT)).toEqual({ width: 64, height: 40 });
    });
});
