import { Suspense, use, useReducer } from 'react';
import { viewReducer } from '../../hooks/eventLog.ts';
import type { EventItem, EventStatus } from '../../hooks/eventLog.ts';
import { useEventSource } from '../../hooks/useEventSource.ts';
import type { EventSourceStore } from '../../hooks/useEventSource.ts';
import { Button } from '../atoms/Button.tsx';

const STATUS_LABELS: Record<EventStatus, string> = { connecting: '接続中', open: '接続済み', closed: '切断' };

// store は SSE の入れ物（作るのは pages）。initial は、最初に読み込む履歴（pages が fetch した Promise）。
type Props = { store: EventSourceStore; initial: Promise<readonly EventItem[]> };

// 履歴を use で読み、新着を useSyncExternalStore（useEventSource）で受け、一時停止を useReducer で持つ。
function EventLogBody({ store, initial }: Props) {
    const history = use(initial);
    const live = useEventSource(store);
    const [view, dispatch] = useReducer(viewReducer, { frozen: undefined });
    const all = [...history, ...live.items];
    const shown = view.frozen ?? all;
    const paused = view.frozen !== undefined;

    function toggle() {
        dispatch(paused ? { type: 'resume' } : { type: 'pause', items: all });
    }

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
export function EventLog(props: Props) {
    return (
        <Suspense fallback={<p className="text-ink">読み込み中</p>}>
            <EventLogBody {...props} />
        </Suspense>
    );
}
