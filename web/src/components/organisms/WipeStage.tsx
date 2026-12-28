import { useWipeDrag } from '../../hooks/useWipeDrag.ts';
import { Stage } from '../molecules/Stage.tsx';

type Props = {
    beforeSrc: string;
    afterSrc: string;
    beforeLabel: string;
    afterLabel: string;
    width: number;
    height: number;
    ratio: number;
    onRatio: (ratio: number) => void;
};

const IMAGE = 'pointer-events-none absolute inset-0 h-full w-full select-none';
const HANDLE =
    'absolute inset-y-0 w-5 -translate-x-1/2 cursor-ew-resize touch-none outline-none focus-visible:ring-2 focus-visible:ring-accent';

/** 前の絵（左）と後ろの絵（右）を境目で重ねる。境目は、つまみのドラッグか矢印キーで動かす */
export function WipeStage({ beforeSrc, afterSrc, beforeLabel, afterLabel, width, height, ratio, onRatio }: Props) {
    const drag = useWipeDrag(ratio, onRatio);

    return (
        <Stage width={width} height={height}>
            <img src={afterSrc} alt={afterLabel} className={IMAGE} />
            <img
                src={beforeSrc}
                alt={beforeLabel}
                className={IMAGE}
                style={{ clipPath: `inset(0 ${(1 - ratio) * 100}% 0 0)` }}
            />
            <div
                role="slider"
                aria-label="前後の境目"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(ratio * 100)}
                tabIndex={0}
                {...drag}
                style={{ left: `${ratio * 100}%` }}
                className={HANDLE}
            >
                <div className="mx-auto h-full w-0.5 bg-white shadow" />
            </div>
        </Stage>
    );
}
