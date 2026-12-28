// ReactNode は、JSX の中に置けるもの全部の型。stageStyle は、拡大に合わせた舞台の style。useZoomGestures は、ホイールとドラッグの操作（hooks/useZoomGestures.ts）。isPixelated と zoomLabel は、画素が見える表示かと、倍率の文字。
import type { ReactNode } from 'react';
import { stageStyle } from '../../hooks/stage.ts';
import { useZoomGestures } from '../../hooks/useZoomGestures.ts';
import { isPixelated, zoomLabel } from '../../hooks/zoom.ts';
import type { ZoomAction, ZoomState } from '../../hooks/zoom.ts';
import { ZoomControls } from './ZoomControls.tsx';

// zoom は拡大の状態、onZoom は、拡大の操作を渡す関数。children は、部品の開始タグと終了タグの間に書いた中身。
type Props = {
    width: number;
    height: number;
    zoom: ZoomState;
    onZoom: (action: ZoomAction) => void;
    children: ReactNode;
};

/** 絵の縦横比を保って収まる舞台。拡大・移動ができる。中身は、舞台いっぱいに重ねて置く */
// 外の箱は、操作を受ける表示領域（role="group" と aria-label で名前を付ける）。{...gestures.handlers} は、操作の関数をまとめて属性として渡す（スプレッド）。ref={gestures.view} は、この要素を useZoomGestures が測れるようにする。
// 内の箱: 画面に合わせているときは relative（流れの中）、拡大しているときは absolute left-1/2 top-1/2（真ん中に置く。位置のずらしは style の transform）。rendering は、画素が見える表示のとき [image-rendering:pixelated]（Tailwind で CSS の項目を直接書く。image-rendering は子の絵に受け継がれ、拡大した絵を、にじませず、画素の四角のまま出す）。
// 外の箱のクラス: relative は、中の absolute の基準、overflow-hidden は、はみ出した部分を隠す、touch-none は、指のドラッグで画面が動かない。bottom-2 right-2 は、右下の隅に置く。
// 操作の箱の onPointerDown={(event) => event.stopPropagation()} は、ボタンを押しても、外の箱の「ドラッグで移動」が始まらないようにする。
export function Stage({ width, height, zoom, onZoom, children }: Props) {
    const gestures = useZoomGestures(width, height, onZoom);
    const place = zoom.fit ? 'relative' : 'absolute left-1/2 top-1/2';
    const rendering = isPixelated(zoom, gestures.fit) ? '[image-rendering:pixelated]' : '';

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
