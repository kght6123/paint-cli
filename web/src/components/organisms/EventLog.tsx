// Suspense は「中の部品が待っている間、代わりの表示（fallback）を出す」部品。
// use は、Promise（あとで届く値）を読むフック。届くまで、一番近い Suspense の fallback が出る。
// useReducer は、画面に出る値を reducer（今の状態と操作から次の状態を作る関数）で持つフック。
import { Suspense, use, useReducer } from 'react';
import { viewReducer } from '../../hooks/eventLog.ts';
import type { EventItem, EventStatus } from '../../hooks/eventLog.ts';
import { useEventSource } from '../../hooks/useEventSource.ts';
import type { EventSourceStore } from '../../hooks/useEventSource.ts';
// ../atoms/Button.tsx は、1 つ上のフォルダ（components）の中の atoms の Button。organisms は下の段の atoms を読める。
import { Button } from '../atoms/Button.tsx';

// 状態の名前を、画面に出す文字に直す表。
const STATUS_LABELS: Record<EventStatus, string> = { connecting: '接続中', open: '接続済み', closed: '切断' };

// store は SSE の入れ物（作るのは pages）。initial は、最初に読み込む履歴（pages が fetch した Promise）。
// Promise<T> は「あとで T が届く約束」の型。
type Props = { store: EventSourceStore; initial: Promise<readonly EventItem[]> };

// 履歴を use で読み、新着を useSyncExternalStore（useEventSource）で受け、一時停止を useReducer で持つ。
// 部品の中は「フック → 計算した値 → イベントの関数 → JSX」の順に書く。
function EventLogBody({ store, initial }: Props) {
    // use(Promise) は、届いた値を返す。まだ届いていなければ、ここで描くのを止め、Suspense の fallback が出る。
    const history = use(initial);
    const live = useEventSource(store);
    // useReducer(reducer, 最初の状態) は [今の状態, dispatch] の組を返す。dispatch(操作) で reducer を動かし、状態を替える。
    // const [a, b] = ... は、組を名前で受け取る（分割代入）。
    const [view, dispatch] = useReducer(viewReducer, { frozen: undefined });
    const all = [...history, ...live.items];
    // a ?? b は「a が無ければ b」。固定した一覧があればそれを、無ければ全部を見せる。
    const shown = view.frozen ?? all;
    const paused = view.frozen !== undefined;

    // 押したときの関数。dispatch に渡す操作は、type で種類を分ける。
    function toggle() {
        dispatch(paused ? { type: 'resume' } : { type: 'pause', items: all });
    }

    // JSX の中の { } は「JavaScript の式を書く」印。
    // className の space-y-2 は、子の要素どうしの縦の間隔。text-ink は文字色、text-sm は小さめの文字。
    // <Button onClick={toggle}> は、atom の Button に関数を渡す。中の { paused ? '再開' : '一時停止' } が、ボタンの文字になる。
    // shown.map((item) => (<li>...)) は、配列の 1 つずつを <li> に変える。key は、React が項目を見分けるための目印（重ならない値）。
    return (
        <section className="space-y-2 text-ink">
            <p className="text-sm">{STATUS_LABELS[live.status]}</p>
            <Button onClick={toggle}>{paused ? '再開' : '一時停止'}</Button>
            <ul className="space-y-1">
                {shown.map((item) => (
                    <li key={item.id}>{item.data}</li>
                ))}
            </ul>
        </section>
    );
}

/** 履歴が届くまでは Suspense の fallback を出す、SSE つきの一覧 */
// (props: Props) は、受け取った props をまとめて 1 つの名前で受ける。{...props} は、その中身を全部、子の部品の props として渡す。
// <Suspense fallback={...}> の fallback は、待っている間に出す JSX。
export function EventLog(props: Props) {
    return (
        <Suspense fallback={<p className="text-ink">読み込み中</p>}>
            <EventLogBody {...props} />
        </Suspense>
    );
}
