// サーバーから届く項目 1 つ。id は SSE の lastEventId、data は本文。
// readonly は「あとから書き換えられない」という印（変えようとすると型の誤りになる）。
export type EventItem = { readonly id: string; readonly data: string };

// 接続の状態。connecting は接続中（ブラウザが自動で再接続している間も含む）。
// 'a' | 'b' | 'c' は「この 3 つの文字のどれか」だけを許す型（ユニオン型）。
export type EventStatus = 'connecting' | 'open' | 'closed';

// 入れ物（store）が持つ状態。値が変わったときだけ、新しいオブジェクトに替える。
// readonly EventItem[] は「書き換えられない EventItem の配列」。
export type EventSnapshot = { readonly status: EventStatus; readonly items: readonly EventItem[] };

// 一時停止の状態。frozen が無いときは、新着をそのまま見せる。
// A | undefined は「A か、値が無い（undefined）」。
export type ViewState = { readonly frozen: readonly EventItem[] | undefined };

// 2 つの形のどちらか、という型。type の値で形が決まる（type が 'pause' のときだけ items がある）。
export type ViewAction = { readonly type: 'pause'; readonly items: readonly EventItem[] } | { readonly type: 'resume' };

// 項目を後ろに足し、上限（limit）を超えた分は古いものから捨てる。元の配列は変えない。
// (引数: 型, ...): 戻り値の型 の形。関数の引数と戻り値に型を付ける。
export function appendItem(items: readonly EventItem[], item: EventItem, limit: number): readonly EventItem[] {
    // [...items, item] は、items の要素を並べたあとに item を足した新しい配列（... は展開）。
    const next = [...items, item];

    // slice(-limit) は、後ろから limit 個だけを取り出した新しい配列。-limit のように負の数は「後ろから数える」。
    return next.slice(-limit);
}

// 一時停止の reducer（useReducer に渡す）。pause はそのときの一覧を固定し、resume は固定をやめる。
// reducer は「今の状態と操作（action）を受け取り、次の状態を返す関数」。状態を直接書き換えず、新しいオブジェクトを返す。
export function viewReducer(state: ViewState, action: ViewAction): ViewState {
    // 条 ? A : B は、条件が真なら A、偽なら B。action.type が 'pause' だと確かめたあとなので、action.items を読める（型の絞り込み）。
    const frozen = action.type === 'pause' ? action.items : undefined;

    // { ...state, frozen } は、state の項目を全部写して、frozen だけ差し替えた新しいオブジェクト。frozen は frozen: frozen の省略形。
    return { ...state, frozen };
}
