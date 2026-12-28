import { Button } from '../atoms/Button.tsx';

type Props = { label: string; onZoomIn: () => void; onZoomOut: () => void; onActual: () => void; onFit: () => void };

/** 拡大率の操作。縮小・拡大・等倍・画面に合わせるのボタンと、いまの倍率 */
export function ZoomControls({ label, onZoomIn, onZoomOut, onActual, onFit }: Props) {
    return (
        <div className="flex items-center gap-1 rounded border border-edge bg-panel/90 p-1">
            <Button aria-label="縮小" onClick={onZoomOut}>
                －
            </Button>
            <Button aria-label="拡大" onClick={onZoomIn}>
                ＋
            </Button>
            <Button onClick={onActual}>等倍</Button>
            <Button onClick={onFit}>画面に合わせる</Button>
            <p className="px-2 text-xs text-mute">{label}</p>
        </div>
    );
}
