import { useSyncExternalStore } from 'react';
import { appendItem } from './eventLog.ts';
import type { EventItem, EventSnapshot } from './eventLog.ts';

// SSE の接続を作る側が受け取る、出来事の受け口。onError の closed は、ブラウザが再接続を諦めたか。
export type EventHandlers = {
    readonly onOpen: () => void;
    readonly onItem: (item: EventItem) => void;
    readonly onError: (closed: boolean) => void;
};

// 接続を開いて、閉じる関数を返す。テストと Storybook は、本物の代わりに偽物を渡す。
export type OpenEventSource = (url: string, handlers: EventHandlers) => () => void;

// useSyncExternalStore に渡す 2 つの関数。
export type EventSourceStore = {
    readonly subscribe: (listener: () => void) => () => void;
    readonly getSnapshot: () => EventSnapshot;
};

// 本物の EventSource で、SSE（サーバーから届く出来事の流れ）を受け取る。
export function openEventSource(url: string, handlers: EventHandlers): () => void {
    const source = new EventSource(url);

    source.onopen = handlers.onOpen;
    source.onmessage = (event) => handlers.onItem({ id: event.lastEventId, data: event.data });
    source.onerror = () => handlers.onError(source.readyState === EventSource.CLOSED);

    return () => source.close();
}

// SSE の状態の入れ物。最初の購読で接続を開き、最後の購読が外れたら閉じる。
export function createEventSourceStore(
    url: string,
    open: OpenEventSource = openEventSource,
    limit = 100,
): EventSourceStore {
    const listeners = new Set<() => void>();
    let snapshot: EventSnapshot = { status: 'connecting', items: [] };
    let close: (() => void) | undefined = undefined;

    function update(next: EventSnapshot) {
        snapshot = next;
        listeners.forEach((listener) => listener());
    }

    function connect() {
        snapshot = { ...snapshot, status: 'connecting' };
        close = open(url, {
            onOpen: () => update({ ...snapshot, status: 'open' }),
            onItem: (item) => update({ ...snapshot, items: appendItem(snapshot.items, item, limit) }),
            onError: (closed) => update({ ...snapshot, status: closed ? 'closed' : 'connecting' }),
        });
    }

    function subscribe(listener: () => void) {
        listeners.add(listener);
        if (listeners.size === 1) connect();

        return () => {
            listeners.delete(listener);
            if (listeners.size > 0) return;
            close?.();
            close = undefined;
        };
    }

    return { subscribe, getSnapshot: () => snapshot };
}

// 入れ物の今の状態を読む。状態が変わると、この部品が描き直される。
export function useEventSource(store: EventSourceStore): EventSnapshot {
    return useSyncExternalStore(store.subscribe, store.getSnapshot);
}
