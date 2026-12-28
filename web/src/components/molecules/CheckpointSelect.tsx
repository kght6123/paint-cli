import type { CompareOption } from '../../hooks/wipe.ts';

type Props = {
    label: string;
    value: string;
    options: readonly CompareOption[];
    onChange: (id: string) => void;
};

/** チェックポイントを 1 つ選ぶ欄（ラベルつき） */
export function CheckpointSelect({ label, value, options, onChange }: Props) {
    return (
        <label className="flex items-center gap-2 text-sm text-mute">
            <span>{label}</span>
            <select
                aria-label={label}
                value={value}
                onChange={(event) => onChange(event.target.value)}
                className="rounded border border-edge bg-panel px-2 py-1 text-fg"
            >
                {options.map((option) => (
                    <option key={option.id} value={option.id}>
                        {option.title}
                    </option>
                ))}
            </select>
        </label>
    );
}
