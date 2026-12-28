// CompareOption は選択肢の型（hooks/wipe.ts）。organisms は、molecules（CheckpointSelect）と、同じ段の WipeStage を読める。
// ReactNode は、JSX の中に置けるもの全部の型。
import type { ReactNode } from 'react';
import { canvasOf, type Size } from '../../hooks/stage.ts';
// ZoomAction と ZoomState は、拡大の操作と状態の型（hooks/zoom.ts）。
import type { ZoomAction, ZoomState } from '../../hooks/zoom.ts';
import type { CompareOption } from '../../hooks/wipe.ts';
import { CheckpointSelect } from '../molecules/CheckpointSelect.tsx';
import { WipeStage } from './WipeStage.tsx';

// before と after は、選んでいる id。beforeSrc などは、WipeStage に渡す値。onBefore・onAfter は、選び直したとき id を渡して呼ぶ関数。
type Props = {
    options: readonly CompareOption[];
    before: string;
    after: string;
    beforeSrc: string;
    afterSrc: string;
    beforeLabel: string;
    afterLabel: string;
    beforeSize: Size;
    afterSize: Size;
    ratio: number;
    onBefore: (id: string) => void;
    onAfter: (id: string) => void;
    onRatio: (ratio: number) => void;
    // overlay は絵の上に重ねる枠（WipeStage に渡す）、note は絵の下に出す説明。どちらも書かなくてもよい。
    // zoom と onZoom は、拡大の状態と操作。そのまま WipeStage（と、その中の Stage）に渡す。
    zoom: ZoomState;
    onZoom: (action: ZoomAction) => void;
    overlay?: ReactNode;
    note?: ReactNode;
};

/** 2 つのチェックポイントを選んで、ワイプで比べる画面 */
// { options, before, after, onBefore, onAfter, note = null, ...stage } は、受け取った props から名前を取り出し、残り全部（...stage）を stage にまとめる（分割代入の rest）。残りは、そのまま WipeStage に {...stage} で渡す。
// <section> は、まとまりを表す要素。h-full は高さいっぱい、gap-3 は子の隙間、p-6 は余白、flex gap-4 は選ぶ欄を横に並べる。text-center は文字を中央に。{stage.beforeLabel} ・ ... は、{ } の中の値が文字として出る。
export function ComparePanel({ options, before, after, onBefore, onAfter, note = null, ...stage }: Props) {
    // 下に出す大きさは、2 枚を重ねる台紙の大きさ（canvasOf。幅も高さも大きいほう）。
    const canvas = canvasOf(stage.beforeSize, stage.afterSize);

    return (
        <section className="flex h-full min-h-0 flex-col gap-3 p-6">
            <div className="flex gap-4">
                <CheckpointSelect label="前" value={before} options={options} onChange={onBefore} />
                <CheckpointSelect label="後ろ" value={after} options={options} onChange={onAfter} />
            </div>
            <WipeStage {...stage} />
            <p className="text-center text-sm text-mute">
                {stage.beforeLabel} ・ {stage.afterLabel} ・ {canvas.width}×{canvas.height}
            </p>
            {note}
        </section>
    );
}
