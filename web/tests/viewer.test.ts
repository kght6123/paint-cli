import { describe, expect, test } from 'vitest';
import { CURRENT, imageUrl, latestRevision, parseRevision, viewerReducer } from '../src/hooks/viewer.ts';

describe('viewerReducer（どの絵を見るか）', () => {
    test('いまの状態（CURRENT）を選ぶと、現在の絵に戻る', () => {
        const state = viewerReducer({ selected: 'cp-0001' }, { type: 'select', id: CURRENT });

        expect(state.selected).toBe(CURRENT);
    });

    test('履歴を選ぶと、そのチェックポイントの絵に替わる', () => {
        const state = viewerReducer({ selected: CURRENT }, { type: 'select', id: 'cp-0002' });

        expect(state.selected).toBe('cp-0002');
    });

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
