// describe はテストをまとめる箱、test は 1 つのテスト、expect は「こうなるはず」と確かめる道具（lint-violations.test.ts で説明済み）。
import { describe, expect, test } from 'vitest';
import { appendItem, viewReducer } from '../src/hooks/eventLog.ts';
import type { EventItem } from '../src/hooks/eventLog.ts';
import { createEventSourceStore, openEventSource } from '../src/hooks/useEventSource.ts';
import type { EventHandlers, OpenEventSource } from '../src/hooks/useEventSource.ts';

// 本物の EventSource の代わりに、開いた回数・閉じた回数・渡された handlers を覚える偽物を作る。
// 偽の「接続を開く関数」。開いた回数・閉じた回数・渡された受け口を覚え、テストから確かめられるようにする。
function fakeOpen() {
    // 回数を数える入れ物。log.opened += 1 は log.opened に 1 を足す。
    const log = { opened: 0, closed: 0 };
    // EventHandlers[] は EventHandlers の配列。接続を開くたびに、渡された受け口を後ろへ足す（push）。
    const handlers: EventHandlers[] = [];
    const open: OpenEventSource = (_url, given) => {
        log.opened += 1;
        handlers.push(given);
        return () => {
            log.closed += 1;
        };
    };

    // { open, log, handlers } は { open: open, ... } の省略形。
    return { open, log, handlers };
}

// テスト用の項目を作る。`データ ${id}` はテンプレート文字列。
function item(id: string): EventItem {
    return { id, data: `データ ${id}` };
}

describe('appendItem（項目を足す）', () => {
    test('上限を超えたら、古いものから捨てる', () => {
        const items = [item('1'), item('2')];

        // 上限 2 で 3 つめを足すと、古い 1 つめが捨てられる。
        const result = appendItem(items, item('3'), 2);

        // toEqual は「中身が等しい」。.map((entry) => entry.id) は、各項目から id だけを取り出した配列を作る。
        expect(result.map((entry) => entry.id)).toEqual(['2', '3']);
    });

    test('元の配列は変えない', () => {
        const items = [item('1')];

        appendItem(items, item('2'), 10);

        expect(items).toEqual([item('1')]);
    });
});

describe('viewReducer（一時停止の状態）', () => {
    test('一時停止すると、そのときの一覧を固定する', () => {
        const items = [item('1')];

        const state = viewReducer({ frozen: undefined }, { type: 'pause', items });

        expect(state.frozen).toEqual(items);
    });

    test('再開すると、固定をやめる', () => {
        const state = viewReducer({ frozen: [item('1')] }, { type: 'resume' });

        expect(state.frozen).toBeUndefined();
    });
});

describe('createEventSourceStore（SSE の状態の入れ物）', () => {
    test('最初の購読で接続を開き、最後の購読が外れたら閉じる', () => {
        const { open, log } = fakeOpen();
        const store = createEventSourceStore('/events', open);

        const first = store.subscribe(() => {});
        const second = store.subscribe(() => {});
        first();

        expect(log).toEqual({ opened: 1, closed: 0 });

        second();

        expect(log).toEqual({ opened: 1, closed: 1 });
    });

    test('購読する前は接続を開かず、接続中の空の状態を返す', () => {
        const { open, log } = fakeOpen();
        const store = createEventSourceStore('/events', open);

        expect(log.opened).toBe(0);
        expect(store.getSnapshot()).toEqual({ status: 'connecting', items: [] });
    });

    test('開いたら接続済みになり、購読者に知らせる', () => {
        const { open, handlers } = fakeOpen();
        const store = createEventSourceStore('/events', open);
        const calls: number[] = [];
        // 購読者として、呼ばれるたびに calls へ 1 を足す関数を渡す。
        store.subscribe(() => calls.push(1));

        // handlers[0] は最初に渡された受け口。?. は「あれば呼ぶ」。
        handlers[0]?.onOpen();

        expect(store.getSnapshot().status).toBe('open');
        // toHaveLength(n) は、配列の長さが n であること。
        expect(calls).toHaveLength(1);
    });

    test('届いた項目を、上限までためる', () => {
        const { open, handlers } = fakeOpen();
        const store = createEventSourceStore('/events', open, 2);
        store.subscribe(() => {});

        handlers[0]?.onItem(item('1'));
        handlers[0]?.onItem(item('2'));
        handlers[0]?.onItem(item('3'));

        expect(store.getSnapshot().items.map((entry) => entry.id)).toEqual(['2', '3']);
    });
});

describe('createEventSourceStore（状態の読み方）', () => {
    test('変わらない間は、同じ状態の値を返し続ける', () => {
        const { open, handlers } = fakeOpen();
        const store = createEventSourceStore('/events', open);
        store.subscribe(() => {});
        handlers[0]?.onItem(item('1'));

        // toBe は「同じ値（同じオブジェクト）」。useSyncExternalStore は、変わらない間は同じ値が返ることを前提にしている。
        expect(store.getSnapshot()).toBe(store.getSnapshot());
    });

    test('サーバーが id を送らないメッセージが続いても、id が重ならない', () => {
        const { open, handlers } = fakeOpen();
        const store = createEventSourceStore('/events', open);
        store.subscribe(() => {});

        handlers[0]?.onItem({ id: '', data: 'a' });
        handlers[0]?.onItem({ id: '', data: 'b' });
        handlers[0]?.onItem({ id: 'x', data: 'c' });
        handlers[0]?.onItem({ id: 'x', data: 'd' });

        const ids = store.getSnapshot().items.map((entry) => entry.id);
        // new Set(配列) は、同じ値を 1 つにまとめた集まり。.size は、その数。4 つとも別の id なら 4 になる。
        expect(new Set(ids).size).toBe(4);
        expect(ids[2]).toBe('x');
    });

    test('エラーのあと、ブラウザが再接続するなら接続中、諦めたら切断になる', () => {
        const { open, handlers } = fakeOpen();
        const store = createEventSourceStore('/events', open);
        store.subscribe(() => {});
        handlers[0]?.onOpen();

        // onError(false) は「エラーだが、ブラウザは再接続する」、onError(true) は「再接続を諦めた」。
        handlers[0]?.onError(false);
        expect(store.getSnapshot().status).toBe('connecting');

        handlers[0]?.onError(true);
        expect(store.getSnapshot().status).toBe('closed');
    });

    test('購読し直したときは、前の項目を残したまま接続し直す', () => {
        const { open, handlers, log } = fakeOpen();
        const store = createEventSourceStore('/events', open);
        const stop = store.subscribe(() => {});
        handlers[0]?.onItem(item('1'));
        stop();

        store.subscribe(() => {});

        expect(log.opened).toBe(2);
        // 最後の購読が外れても、ためた項目は残る。
        expect(store.getSnapshot()).toEqual({ status: 'connecting', items: [item('1')] });
    });
});

// 偽の EventSource（SourceLike と同じ形）を作る。new Map<string, (event: Event) => void>() は、出来事の名前から受け口を引く表。null as (() => void) | null は、最初は null で、型は「関数か null」だと言い張る書き方。
describe('openEventSource（名前つきの出来事も受ける）', () => {
    // 本物の EventSource の代わりの偽物。addEventListener で付けた受け口を、名前ごとに覚える。
    function fakeSource() {
        const listeners = new Map<string, (event: Event) => void>();
        const source = {
            readyState: 1,
            closed: false,
            onopen: null as (() => void) | null,
            onmessage: null as ((event: MessageEvent) => void) | null,
            onerror: null as (() => void) | null,
            addEventListener: (name: string, listener: (event: Event) => void) => listeners.set(name, listener),
            close: () => {
                source.closed = true;
            },
        };

        return { source, listeners };
    }

    // listeners.get('project')?.(...) は、表から project の受け口を取り出し（無ければ何もしない）、呼ぶ。new MessageEvent('project', { data, lastEventId }) は、サーバーから届いたときと同じ形の出来事を作る。lastEventId が空なのは、paint serve が id: を送らないため（入れ物が local-連番に替える）。
    test('event: project の出来事を、項目として受け取る', () => {
        const { source, listeners } = fakeSource();
        const items: EventItem[] = [];
        const stop = openEventSource(
            '/api/events',
            { onOpen: () => {}, onItem: (entry) => items.push(entry), onError: () => {} },
            () => source,
        );

        listeners.get('project')?.(new MessageEvent('project', { data: '{"project_revision":4}', lastEventId: '' }));

        expect(items).toEqual([{ id: '', data: '{"project_revision":4}' }]);
        stop();
        expect(source.closed).toBe(true);
    });
});
