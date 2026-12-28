import type { ReactNode } from 'react';
import { stageStyle } from '../../hooks/stage.ts';
import { useZoomGestures } from '../../hooks/useZoomGestures.ts';
import { isPixelated, zoomLabel } from '../../hooks/zoom.ts';
import type { ZoomAction, ZoomState } from '../../hooks/zoom.ts';
import { ZoomControls } from './ZoomControls.tsx';

type Props = {
    width: number;
    height: number;
    zoom: ZoomState;
    onZoom: (action: ZoomAction) => void;
    children: ReactNode;
};

/** 絵の縦横比を保って収まる舞台。拡大・移動ができる。中身は、舞台いっぱいに重ねて置く */
export function Stage({ width, height, zoom, onZoom, children }: Props) {
    const gestures = useZoomGestures(width, height, onZoom);
    const place = zoom.fit ? 'relative' : 'absolute left-1/2 top-1/2';
    const rendering = isPixelated(zoom) ? '[image-rendering:pixelated]' : '';

    return (
        <div
            ref={gestures.view}
            role="group"
            aria-label="絵の表示"
            {...gestures.handlers}
            className="relative flex min-h-0 w-full flex-1 touch-none items-center justify-center overflow-hidden [container-type:size]"
        >
            <div className={`${place} ${rendering}`} style={stageStyle(width, height, zoom)}>
                {children}
            </div>
            <div className="absolute bottom-2 right-2" onPointerDown={(event) => event.stopPropagation()}>
                <ZoomControls
                    label={zoomLabel(zoom)}
                    onZoomIn={gestures.zoomIn}
                    onZoomOut={gestures.zoomOut}
                    onActual={() => onZoom({ type: 'actual' })}
                    onFit={() => onZoom({ type: 'fit' })}
                />
            </div>
        </div>
    );
}
