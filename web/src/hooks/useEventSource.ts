// useSyncExternalStore は「React の外にある値（ここでは SSE の状態）を、描画に使う」ためのフック（use で始まる React の道具）。
import { useSyncExternalStore } from 'react';
// ./eventLog.ts は、同じフォルダのファイル。拡張子 .ts まで書く。
import { appendItem } from './eventLog.ts';
import type { EventItem, EventSnapshot } from './eventLog.ts';

// SSE の接続を作る側が受け取る、出来事の受け口。onError の closed は、ブラウザが再接続を諦めたか。
// () => void は「引数なしで、何も返さない関数」の型。(item: EventItem) => void は「EventItem を受け取る関数」の型。
export type EventHandlers = {
    readonly onOpen: () => void;
    readonly onItem: (item: EventItem) => void;
    readonly onError: (closed: boolean) => void;
};

// EventSource のうち、使う部分だけの型。テストでは、同じ形の偽物を渡す。
export type SourceLike = {
    readyState: number;
    onopen: ((event: Event) => void) | null;
    onmessage: ((event: MessageEvent) => void) | null;
    onerror: ((event: Event) => void) | null;
    addEventListener: (name: string, listener: (event: Event) => void) => void;
    close: () => void;
};

// 接続を開いて、閉じる関数を返す。テストと Storybook は、本物の代わりに偽物を渡す。
// 関数を返す関数の型は、=> が 2 つ並ぶ（右の () => void が、返す関数の型）。
export type OpenEventSource = (url: string, handlers: EventHandlers) => () => void;

// useSyncExternalStore に渡す 2 つの関数。
// subscribe は「変わったら知らせて」の登録（解除する関数を返す）、getSnapshot は今の状態を返す。
export type EventSourceStore = {
    readonly subscribe: (listener: () => void) => () => void;
    readonly getSnapshot: () => EventSnapshot;
};

// 本物の EventSource で、SSE（サーバーから届く出来事の流れ）を受け取る。
// paint serve は event: project という名前つきの出来事を流すので、名前なし（onmessage）に加えて、project も受ける。
// create は、EventSource を作る関数。渡されなければ本物を作る。テストでは偽物を渡す。
export function openEventSource(
    url: string,
    handlers: EventHandlers,
    create: (url: string) => SourceLike = (target) => new EventSource(target),
): () => void {
    // new EventSource(url) は、ブラウザの SSE の接続を作る。作ると接続を始める。
    const source = create(url);
    // 届いた出来事を、項目にして渡す。event.lastEventId はサーバーが付けた id、event.data は本文。
    const receive = (event: Event) => {
        if (event instanceof MessageEvent) handlers.onItem({ id: event.lastEventId, data: event.data });
    };

    // source.onopen = 関数 は、「接続できたとき、この関数を呼んで」という登録。onmessage は届いたとき、onerror はエラーのとき。
    source.onopen = handlers.onOpen;
    source.onmessage = receive;
    // addEventListener('project', 関数) は、event: project と名前の付いた出来事が届いたとき、関数を呼ぶ登録。
    source.addEventListener('project', receive);
    // source.readyState は接続の状態の数。EventSource.CLOSED と同じなら、ブラウザは再接続を諦めている。
    source.onerror = () => handlers.onError(source.readyState === EventSource.CLOSED);

    // () => source.close() は、呼ばれたら接続を閉じる関数。これを返して、呼ぶ側が閉じられるようにする。
    return () => source.close();
}

// SSE の状態の入れ物。最初の購読で接続を開き、最後の購読が外れたら閉じる。
// open: OpenEventSource = openEventSource は「渡されなければ本物を使う」という既定値。limit = 100 も同じ（型は 100 から決まる）。
export function createEventSourceStore(
    url: string,
    open: OpenEventSource = openEventSource,
    limit = 100,
): EventSourceStore {
    // new Set<型>() は、同じ値を 2 回入れない集まり。ここには「変わったら呼ぶ関数」を入れる。
    const listeners = new Set<() => void>();
    // let は「あとで入れ直せる名前」。状態を入れ直して替えるので、const ではなく let。
    let snapshot: EventSnapshot = { status: 'connecting', items: [] };
    // let x: A | undefined = undefined は、最初は「まだ無い」で、あとで閉じる関数を入れる。値なしの let x; は禁止なので = undefined と書く。
    let close: (() => void) | undefined = undefined;
    // 連番の数。id を作り直すたびに 1 ずつ増やす（+= 1 は「1 を足して入れ直す」）。
    let sequence = 0;

    // 状態を新しいものに替えて、購読者全員に知らせる。forEach は、配列や Set の要素 1 つずつに関数を呼ぶ。
    function update(next: EventSnapshot) {
        snapshot = next;
        listeners.forEach((listener) => listener());
    }

    // 届いた項目を足す。id が空（サーバーが id: を送らない）か、一覧にもう有るときは、連番の id に替える（部品の key が重ならないように）。
    function receive(item: EventItem) {
        // || は「または」。.some((x) => 条件) は、条件に合う要素が 1 つでもあれば true（同じ id の項目が既にあるか）。
        // 条 ? A : B は、真なら A、偽なら B。{ ...item, id: ... } は、item を写して id だけ替えた新しいオブジェクト。
        const taken = item.id === '' || snapshot.items.some((entry) => entry.id === item.id);
        sequence += 1;
        const next = taken ? { ...item, id: `local-${sequence}` } : item;

        update({ ...snapshot, items: appendItem(snapshot.items, next, limit) });
    }

    // 接続を開く。onOpen などは、出来事が起きたら呼ばれる。
    function connect() {
        snapshot = { ...snapshot, status: 'connecting' };
        close = open(url, {
            // { ...snapshot, status: 'open' } は、snapshot を写して status だけ替えた新しいオブジェクト。
            onOpen: () => update({ ...snapshot, status: 'open' }),
            onItem: receive,
            onError: (closed) => update({ ...snapshot, status: closed ? 'closed' : 'connecting' }),
        });
    }

    // useSyncExternalStore が呼ぶ登録の関数。listener を集まりに足し、最初の 1 人のときだけ接続を開く。
    function subscribe(listener: () => void) {
        listeners.add(listener);
        if (listeners.size === 1) connect();

        // 登録を解除する関数を返す。まだ購読者が残っていれば、ここで終わり（早めの return）。
        return () => {
            listeners.delete(listener);
            if (listeners.size > 0) return;
            // close?.() は「close があれば呼び、無ければ何もしない」（オプショナルチェーン）。
            close?.();
            close = undefined;
        };
    }

    // { subscribe, getSnapshot: ... } の subscribe は subscribe: subscribe の省略形。
    return { subscribe, getSnapshot: () => snapshot };
}

// 入れ物の今の状態を読む。状態が変わると、この部品が描き直される。
export function useEventSource(store: EventSourceStore): EventSnapshot {
    // 渡す 2 つの関数は、毎回同じもの（store が作り直されない）でなければならない。getSnapshot も、変わらない間は同じ値を返す。
    return useSyncExternalStore(store.subscribe, store.getSnapshot);
}
