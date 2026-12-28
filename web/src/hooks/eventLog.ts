// サーバーから届く項目 1 つ。id は SSE の lastEventId、data は本文。
export type EventItem = { readonly id: string; readonly data: string };

// 接続の状態。connecting は接続中（ブラウザが自動で再接続している間も含む）。
export type EventStatus = 'connecting' | 'open' | 'closed';

// 入れ物（store）が持つ状態。値が変わったときだけ、新しいオブジェクトに替える。
export type EventSnapshot = { readonly status: EventStatus; readonly items: readonly EventItem[] };

// 一時停止の状態。frozen が無いときは、新着をそのまま見せる。
export type ViewState = { readonly frozen: readonly EventItem[] | undefined };

export type ViewAction = { readonly type: 'pause'; readonly items: readonly EventItem[] } | { readonly type: 'resume' };

// 項目を後ろに足し、上限（limit）を超えた分は古いものから捨てる。元の配列は変えない。
export function appendItem(items: readonly EventItem[], item: EventItem, limit: number): readonly EventItem[] {
    const next = [...items, item];

    return next.slice(-limit);
}

// 一時停止の reducer（useReducer に渡す）。pause はそのときの一覧を固定し、resume は固定をやめる。
export function viewReducer(state: ViewState, action: ViewAction): ViewState {
    const frozen = action.type === 'pause' ? action.items : undefined;

    return { ...state, frozen };
}
