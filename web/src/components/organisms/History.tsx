import { CURRENT } from '../../hooks/viewer.ts';
import type { CheckpointInfo } from '../../hooks/viewer.ts';
import { HistoryItem } from '../molecules/HistoryItem.tsx';

type Props = {
    checkpoints: readonly CheckpointInfo[];
    selected: string;
    onSelect: (id: string) => void;
};

function detailOf(checkpoint: CheckpointInfo): string {
    const restored = checkpoint.restored_from === null ? '' : ` ・ ${checkpoint.restored_from} に戻した`;

    return `${checkpoint.id} ・ 版 ${checkpoint.project_revision}${restored}`;
}

/** チェックポイントの一覧（新しい順）。いちばん上は、作業中の「現在」。選ぶと、その時点の絵に替わる */
export function History({ checkpoints, selected, onSelect }: Props) {
    const newest = [...checkpoints].reverse();

    return (
        <nav aria-label="履歴" className="space-y-2">
            <h2 className="px-1 text-xs font-semibold tracking-wider text-mute">履歴</h2>
            <ul className="space-y-1">
                <li>
                    <HistoryItem
                        title="現在"
                        detail="作業中の絵"
                        selected={selected === CURRENT}
                        onSelect={() => onSelect(CURRENT)}
                    />
                </li>
                {newest.map((checkpoint) => (
                    <li key={checkpoint.id}>
                        <HistoryItem
                            title={checkpoint.name === '' ? checkpoint.id : checkpoint.name}
                            detail={detailOf(checkpoint)}
                            selected={selected === checkpoint.id}
                            onSelect={() => onSelect(checkpoint.id)}
                        />
                    </li>
                ))}
            </ul>
        </nav>
    );
}
