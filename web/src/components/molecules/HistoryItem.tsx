type Props = { title: string; detail: string; selected: boolean; onSelect: () => void };

/** 履歴の 1 行。選んでいる行は枠と色で目立たせる */
export function HistoryItem({ title, detail, selected, onSelect }: Props) {
    const tone = selected
        ? 'border-accent bg-accent/15 text-fg'
        : 'border-transparent text-fg/80 hover:bg-fg/5 hover:text-fg';

    return (
        <button
            type="button"
            aria-pressed={selected}
            onClick={onSelect}
            className={`flex w-full flex-col gap-0.5 rounded border px-3 py-2 text-left ${tone}`}
        >
            <span className="text-sm font-semibold">{title}</span>
            <span className="text-xs text-mute">{detail}</span>
        </button>
    );
}
