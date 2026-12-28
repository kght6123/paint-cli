// useWipeDrag は、つまみの操作（hooks/useWipeDrag.ts）。organisms は、下の段の molecules（Stage）と hooks を読める。
// ReactNode は、JSX の中に置けるもの全部の型（ViewerLayout.tsx で説明済み）。
import type { ReactNode } from 'react';
// ZoomAction と ZoomState は、拡大の操作と状態の型（hooks/zoom.ts）。
import type { ZoomAction, ZoomState } from '../../hooks/zoom.ts';
import type { Size } from '../../hooks/stage.ts';
import { canvasOf, layerStyle } from '../../hooks/stage.ts';
import { useWipeDrag } from '../../hooks/useWipeDrag.ts';
import { wipeText } from '../../hooks/wipe.ts';
import { Stage } from '../molecules/Stage.tsx';

// beforeSrc と afterSrc は絵の道、beforeSize と afterSize はそれぞれの絵の大きさ（大きさが違っても、引き伸ばさず左上を合わせて重ねる）、beforeLabel と afterLabel は絵の説明（読み上げとテストが使う）、ratio は境目（0 から 1）、onRatio は、境目を動かしたいとき呼ぶ関数。
type Props = {
    beforeSrc: string;
    afterSrc: string;
    beforeLabel: string;
    afterLabel: string;
    beforeSize: Size;
    afterSize: Size;
    ratio: number;
    onRatio: (ratio: number) => void;
    // overlay は、絵の上に重ねるもの（変更範囲の枠など）。書かなくてもよい（?）。
    // zoom と onZoom は、拡大の状態と、操作を渡す関数（Stage に渡す）。拡大しても、境目は絵に対する割合（%）なので、同じ位置に残る。
    zoom: ZoomState;
    onZoom: (action: ZoomAction) => void;
    overlay?: ReactNode;
};

// 2 枚の絵に共通のクラス。pointer-events-none は、マウスや指の操作を受けない（下のつまみが受ける）、absolute は、舞台の中に重ねる（位置と大きさは style の layerStyle が決める）、max-w-none は、幅を親の幅までに抑える決まりを外す、select-none は、文字や絵を選択できなくする。
const IMAGE = 'pointer-events-none absolute max-w-none select-none';
// つまみのクラス。inset-y-0 は上下いっぱい、w-5 は幅 1.25rem（つかみやすい広さ）、-translate-x-1/2 は、自分の幅の半分だけ左へ（left の位置が中心になる）、cursor-ew-resize は左右に動かせるカーソル、touch-none は、指の操作で画面がスクロールしない、outline-none は標準の枠を消し、focus-visible:ring-2 と focus-visible:ring-accent は、キーで選んだときだけ accent 色の輪を出す。
const HANDLE =
    'absolute inset-y-0 w-5 -translate-x-1/2 cursor-ew-resize touch-none outline-none focus-visible:ring-2 focus-visible:ring-accent';

// 後ろの絵を下に敷き、前の絵をその上に重ねる。台紙は、2 枚の大きいほう（canvasOf）。絵は style の layerStyle で、左上に合わせて置く。
// 前の絵は、台紙いっぱいの覆い（div）に入れ、その覆いを style の clipPath で、境目より右を切り取る（絵が小さくても、境目は台紙の割合で決まる）（inset(上 右 下 左) は、各辺から内側へ切る量。右だけ (1 - ratio) × 100%）。境目はドラッグで変わる値なので、クラスでなく style で渡す。
// つまみは role="slider"（スライダーとして読み上げる）。aria-valuemin・aria-valuemax・aria-valuenow は、最小・最大・いまの値（0 から 100 の %）。aria-valuetext は、読み上げる文（数字だけでは何の % か分からないため）。Math.round は四捨五入。tabIndex={0} は、キーで選べるようにする。
// {...drag} は、drag の中身（onPointerDown など）を全部、属性として渡す（スプレッド）。left は境目の位置（%）。中の <div> は、つまみの真ん中の細い線（mx-auto は左右の余白を自動 = 中央、w-0.5 は幅 2px、bg-white は白、shadow は影）。
/** 前の絵（左）と後ろの絵（右）を境目で重ねる。境目は、つまみのドラッグか矢印キーで動かす */
// overlay = null は、渡されなかったときの既定値。{overlay} で、後ろの絵と前の絵の上、つまみの下に置く（つまみが操作を受けられるよう、枠は操作を受けない）。
export function WipeStage({
    beforeSrc,
    afterSrc,
    beforeLabel,
    afterLabel,
    beforeSize,
    afterSize,
    ratio,
    onRatio,
    zoom,
    onZoom,
    overlay = null,
}: Props) {
    const drag = useWipeDrag(ratio, onRatio);
    const canvas = canvasOf(beforeSize, afterSize);

    return (
        <Stage width={canvas.width} height={canvas.height} zoom={zoom} onZoom={onZoom}>
            <img src={afterSrc} alt={afterLabel} className={IMAGE} style={layerStyle(afterSize, canvas)} />
            <div
                className="pointer-events-none absolute inset-0"
                style={{ clipPath: `inset(0 ${(1 - ratio) * 100}% 0 0)` }}
            >
                <img src={beforeSrc} alt={beforeLabel} className={IMAGE} style={layerStyle(beforeSize, canvas)} />
            </div>
            {overlay}
            <div
                role="slider"
                aria-label="前後の境目"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(ratio * 100)}
                aria-valuetext={wipeText(ratio)}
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
