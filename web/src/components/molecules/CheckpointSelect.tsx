import type { CompareOption } from '../../hooks/wipe.ts';

// label は欄の名前、value は選んでいる id、options は選択肢、onChange は、選び直したとき id を渡して呼ぶ関数。
type Props = {
    label: string;
    value: string;
    options: readonly CompareOption[];
    onChange: (id: string) => void;
};

/** チェックポイントを 1 つ選ぶ欄（ラベルつき） */
// <label> は、文字と入力欄を結ぶ要素。flex は横並び、items-center は縦の中央、gap-2 は子の隙間、text-sm は小さめの文字、text-mute は控えめな色。
// <select> は選ぶ欄、<option> は選択肢。aria-label は読み上げとテストが使う名前。value={value} は、いま選んでいる値（React が管理する）。onChange は、選び直したときの関数で、event.target.value が選んだ option の value。
// rounded は角丸、border と border-edge は枠、bg-panel は背景、px-2 py-1 は余白、text-fg は文字色。options.map((option) => (...)) は、選択肢ごとの <option> を並べる（key は見分ける目印）。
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
