// 画面の差分の承認チェックリスト（scripts/ui-review/checklist.mts）の、純粋な関数のテスト。コメントの本文を作り、読み戻し、状態表示を決める。
import { describe, expect, test } from 'vitest';
import { buildChecklist, parseChecklist, summarize } from '../scripts/ui-review/checklist.mts';
import type { Story } from '../scripts/ui-review/checklist.mts';

// 状態ごとに 1 件ずつの見本。removed の head の指紋は無い（null）。
const stories: Story[] = [
    { id: 'a--one', title: 'A', name: 'One', status: 'changed', headHash: 'aaa111' },
    { id: 'b--two', title: 'B', name: 'Two', status: 'added', headHash: 'bbb222' },
    { id: 'c--three', title: 'C', name: 'Three', status: 'removed', headHash: null },
    { id: 'd--four', title: 'D', name: 'Four', status: 'unchanged', headHash: 'ddd444' },
];

describe('チェックリストの本文を作って、読み戻す', () => {
    test('変化なしの見本は並ばず、ほかは未チェックで並ぶ', () => {
        const parsed = parseChecklist(buildChecklist({ stories, headSha: 'abc123', previousBody: '' }));

        expect(parsed.headSha).toBe('abc123');
        expect(parsed.items).toEqual([
            { id: 'a--one', hash: 'aaa111', checked: false },
            { id: 'b--two', hash: 'bbb222', checked: false },
            { id: 'c--three', hash: 'removed', checked: false },
        ]);
    });

    test('同じ見た目ならチェックを引き継ぎ、見た目が変わった画面だけ外れる', () => {
        const previous = buildChecklist({ stories, headSha: 'old', previousBody: '' }).replaceAll('- [ ]', '- [x]');
        const next = stories.map((story) => (story.id === 'a--one' ? { ...story, headHash: 'zzz999' } : story));

        const parsed = parseChecklist(buildChecklist({ stories: next, headSha: 'new', previousBody: previous }));

        expect(parsed.items.map((item) => [item.id, item.checked])).toEqual([
            ['a--one', false],
            ['b--two', true],
            ['c--three', true],
        ]);
    });

    test('大文字の X のチェックも承認として読む', () => {
        const parsed = parseChecklist('<!-- ui-review:head=ff00 -->\n- [X] **A** <!-- story=a hash=h1 -->');

        expect(parsed).toEqual({ headSha: 'ff00', items: [{ id: 'a', hash: 'h1', checked: true }] });
    });

    test('本文が無い（null）ときは、head も項目も空として読む', () => {
        expect(parseChecklist(null)).toEqual({ headSha: null, items: [] });
    });

    test('画面名の中の Markdown の記号は、ただの文字として出す', () => {
        const odd: Story[] = [{ id: 'x', title: 'A*B', name: '<i>', status: 'added', headHash: 'h' }];

        const body = buildChecklist({ stories: odd, headSha: 'abc', previousBody: '' });

        expect(body).toContain('A\\*B');
        expect(body).toContain('\\<i\\>');
    });

    test('変化が無いときは、その旨を書いて、成功になる', () => {
        // stories[3] as Story は、「並びの 3 番目は必ずある」と型に伝える書き方。
        const body = buildChecklist({ stories: [stories[3] as Story], headSha: 'abc', previousBody: null });

        expect(body).toContain('見た目の変化はありません');
        expect(summarize(parseChecklist(body).items).state).toBe('success');
    });
});

describe('状態表示を決める', () => {
    test('項目が 0 件なら成功、途中は保留、全部承認で成功', () => {
        expect(summarize([]).state).toBe('success');
        expect(
            summarize([
                { id: 'a', hash: 'h', checked: true },
                { id: 'b', hash: 'h', checked: false },
            ]),
        ).toEqual({
            state: 'pending',
            description: '1/2 画面を承認済み',
        });
        expect(summarize([{ id: 'a', hash: 'h', checked: true }]).state).toBe('success');
    });

    test('撮影エラーは承認できない行になり、チェックしても成功にならない', () => {
        const errors = [{ id: 'e--broken', message: 'Timeout' }];
        const body = buildChecklist({ stories: [stories[3] as Story], headSha: 'abc', previousBody: '', errors });

        const items = parseChecklist(body.replaceAll('- [ ]', '- [x]')).items;

        expect(items).toEqual([{ id: 'e--broken', hash: 'error', checked: true }]);
        expect(summarize(items).state).toBe('pending');
        expect(summarize(items).description).toContain('撮影エラー 1 件');
    });
});
