import type { CompareOption } from '../../hooks/wipe.ts';
import { CheckpointSelect } from '../molecules/CheckpointSelect.tsx';
import { WipeStage } from './WipeStage.tsx';

type Props = {
    options: readonly CompareOption[];
    before: string;
    after: string;
    beforeSrc: string;
    afterSrc: string;
    beforeLabel: string;
    afterLabel: string;
    width: number;
    height: number;
    ratio: number;
    onBefore: (id: string) => void;
    onAfter: (id: string) => void;
    onRatio: (ratio: number) => void;
};

/** 2 つのチェックポイントを選んで、ワイプで比べる画面 */
export function ComparePanel({ options, before, after, onBefore, onAfter, ...stage }: Props) {
    return (
        <section className="flex h-full min-h-0 flex-col gap-3 p-6">
            <div className="flex gap-4">
                <CheckpointSelect label="前" value={before} options={options} onChange={onBefore} />
                <CheckpointSelect label="後ろ" value={after} options={options} onChange={onAfter} />
            </div>
            <WipeStage {...stage} />
            <p className="text-center text-sm text-mute">
                {stage.beforeLabel} ・ {stage.afterLabel} ・ {stage.width}×{stage.height}
            </p>
        </section>
    );
}
