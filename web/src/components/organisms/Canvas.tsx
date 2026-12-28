import type { ZoomAction, ZoomState } from '../../hooks/zoom.ts';
import { Stage } from '../molecules/Stage.tsx';

type Props = {
    src: string;
    width: number;
    height: number;
    label: string;
    zoom: ZoomState;
    onZoom: (action: ZoomAction) => void;
};

/** 絵の表示。暗い舞台の上に、縦横比を保って置く。拡大して、画素を見られる */
export function Canvas({ src, width, height, label, zoom, onZoom }: Props) {
    return (
        <figure className="flex h-full min-h-0 flex-col items-center gap-3 p-6">
            <Stage width={width} height={height} zoom={zoom} onZoom={onZoom}>
                <img src={src} alt={label} className="pointer-events-none absolute inset-0 h-full w-full select-none" />
            </Stage>
            <figcaption className="text-sm text-mute">
                {label} ・ {width}×{height}
            </figcaption>
        </figure>
    );
}
