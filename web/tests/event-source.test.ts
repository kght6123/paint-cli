import { describe, expect, test } from 'vitest';
import { appendItem, viewReducer } from '../src/hooks/eventLog.ts';
import type { EventItem } from '../src/hooks/eventLog.ts';
import { createEventSourceStore } from '../src/hooks/useEventSource.ts';
import type { EventHandlers, OpenEventSource } from '../src/hooks/useEventSource.ts';

// 本物の EventSource の代わりに、開いた回数・閉じた回数・渡された handlers を覚える偽物を作る。
function fakeOpen() {
    const log = { opened: 0, closed: 0 };
    const handlers: EventHandlers[] = [];
    const open: OpenEventSource = (_url, given) => {
        log.opened += 1;
        handlers.push(given);
        return () => {
            log.closed += 1;
        };
    };

    return { open, log, handlers };
}

function item(id: string): EventItem {
    return { id, data: `データ ${id}` };
}

describe('appendItem（項目を足す）', () => {
    test('上限を超えたら、古いものから捨てる', () => {
        const items = [item('1'), item('2')];

        const result = appendItem(items, item('3'), 2);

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
        store.subscribe(() => calls.push(1));

        handlers[0]?.onOpen();

        expect(store.getSnapshot().status).toBe('open');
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

        expect(store.getSnapshot()).toBe(store.getSnapshot());
    });

    test('エラーのあと、ブラウザが再接続するなら接続中、諦めたら切断になる', () => {
        const { open, handlers } = fakeOpen();
        const store = createEventSourceStore('/events', open);
        store.subscribe(() => {});
        handlers[0]?.onOpen();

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
        expect(store.getSnapshot()).toEqual({ status: 'connecting', items: [item('1')] });
    });
});
