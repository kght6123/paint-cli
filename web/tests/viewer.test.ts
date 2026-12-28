// describe はテストをまとめる箱、test は 1 つのテスト、expect は「こうなるはず」と確かめる道具（lint-violations.test.ts で説明済み）。
import { describe, expect, test } from 'vitest';
// ../src/hooks/viewer.ts の関数と定数を読む。reducer は React に頼らない関数なので、画面を出さずにテストできる。
import { CURRENT, imageUrl, latestRevision, parseProject, parseRevision, viewerReducer } from '../src/hooks/viewer.ts';

describe('viewerReducer（どの絵を見るか）', () => {
    test('いまの状態（CURRENT）を選ぶと、現在の絵に戻る', () => {
        const state = viewerReducer({ selected: 'cp-0001' }, { type: 'select', id: CURRENT });

        expect(state.selected).toBe(CURRENT);
    });

    // toBe は「同じ値」（オブジェクトは同じ物か）を、toEqual は「中身が等しい」を確かめる。
    test('履歴を選ぶと、そのチェックポイントの絵に替わる', () => {
        const state = viewerReducer({ selected: CURRENT }, { type: 'select', id: 'cp-0002' });

        expect(state.selected).toBe('cp-0002');
    });

    // 同じ履歴を選び直したら、新しいオブジェクトを作らず、元の物（before）をそのまま返す。toBe は同一かを見る。
    test('同じ履歴をもう一度選んでも、同じ値のまま', () => {
        const before = { selected: 'cp-0002' };

        expect(viewerReducer(before, { type: 'select', id: 'cp-0002' })).toBe(before);
    });
});

describe('imageUrl（絵の道）', () => {
    test('いまの絵には、版を付けて、版が変わると道も変わる', () => {
        expect(imageUrl(CURRENT, 4)).toBe('/api/image?cp=current&v=4');
        expect(imageUrl(CURRENT, 5)).not.toBe(imageUrl(CURRENT, 4));
    });

    test('チェックポイントの絵は、版が変わっても同じ道（中身が変わらない）', () => {
        expect(imageUrl('cp-0001', 4)).toBe('/api/image?cp=cp-0001');
        expect(imageUrl('cp-0001', 9)).toBe(imageUrl('cp-0001', 4));
    });
});

describe('parseRevision（SSE の data から版を読む）', () => {
    test('project_revision の数を返す', () => {
        expect(parseRevision('{"project_revision":7}')).toBe(7);
    });

    // test.each([...])('名前 %s', (値) => ...) は、並べた値ごとに同じテストを動かす。%s は、値が名前に入る。toBeUndefined は、undefined か。
    test.each([
        '',
        'x',
        '{}',
        '[]',
        'null',
        '{"project_revision":"7"}',
        '{"project_revision":-1}',
        '{"project_revision":1.5}',
    ])('読めない data（%s）は undefined', (data) => {
        expect(parseRevision(data)).toBeUndefined();
    });
});

describe('latestRevision（出来事の並びから、いちばん新しい版）', () => {
    // { id, data } のオブジェクトの配列。3 つめの data は JSON として読めないので飛ばされ、5 が答えになる。
    test('後ろから読んで、読める最初の版を返す', () => {
        const items = [
            { id: '1', data: '{"project_revision":4}' },
            { id: '2', data: '{"project_revision":5}' },
            { id: '3', data: 'こわれた' },
        ];

        expect(latestRevision(items)).toBe(5);
    });

    test('出来事が無ければ undefined', () => {
        expect(latestRevision([])).toBeUndefined();
    });
});

// parseProject は、API の JSON（unknown）の形を確かめる。valid は正しい形の見本（regions のような余計な項目を含む）。
describe('parseProject（API の答えを確かめて読む）', () => {
    const checkpoint = {
        id: 'cp-0001',
        name: '下描き',
        seq: 1,
        project_revision: 2,
        restored_from: null,
        width: 4,
        height: 3,
    };
    const valid = { width: 4, height: 3, project_revision: 5, checkpoints: [checkpoint], regions: [] };

    test('形が合っていれば、必要な項目だけ取り出す', () => {
        expect(parseProject(valid)).toEqual({ width: 4, height: 3, project_revision: 5, checkpoints: [checkpoint] });
    });

    // test.each([[名前, 値], ...])('... (%s)', (_name, value) => ...) は、組ごとに同じテストを動かす。_name の _ は、使わない引数の印。{ ...valid, width: '4' } は、valid の項目を取り込み、width だけ文字に替えた、壊れた見本。
    test.each([
        ['null', null],
        ['配列', []],
        ['幅が文字', { ...valid, width: '4' }],
        ['版が無い', { ...valid, project_revision: undefined }],
        ['チェックポイントが配列でない', { ...valid, checkpoints: {} }],
        ['チェックポイントの id が数', { ...valid, checkpoints: [{ ...checkpoint, id: 1 }] }],
        ['戻した元が数', { ...valid, checkpoints: [{ ...checkpoint, restored_from: 1 }] }],
    ])('形が合わない答え（%s）は undefined', (_name, value) => {
        expect(parseProject(value)).toBeUndefined();
    });
});
