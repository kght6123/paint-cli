// ZoomAction と ZoomState は、拡大の操作と状態の型（hooks/zoom.ts）。Stage は molecule（拡大・移動ができる舞台）。organisms は、下の段の molecules を読める。
import type { ZoomAction, ZoomState } from '../../hooks/zoom.ts';
import { Stage } from '../molecules/Stage.tsx';

// src は絵の道（URL）、width と height は絵の大きさ（画素）、label は絵の説明、zoom と onZoom は拡大の状態と、操作を渡す関数。
type Props = {
    src: string;
    width: number;
    height: number;
    label: string;
    zoom: ZoomState;
    onZoom: (action: ZoomAction) => void;
};

/** 絵の表示。暗い舞台の上に、縦横比を保って置く。拡大して、画素を見られる */
// API は呼ばず、絵の道と拡大の状態を props で受け取るだけ（API を呼んでよいのは pages だけ）。
// <figure> と <figcaption> は、図とその説明を表す HTML の要素。<img> の src は画像の場所、alt は代わりの文字（読み上げ・操作テスト用）。{ label } や {width}×{height} のように、{ } の中に値を書くと、その文字が出る。
// 絵は Stage の中に、舞台いっぱいに重ねる。Tailwind: flex は横並びを始めて、flex-col で縦並びに、items-center は交差する方向で中央、gap-3 は子の隙間、p-6 は四方の余白、h-full は高さいっぱい、min-h-0 は、flex の子が中身より小さくなってよいという指定、pointer-events-none は、操作を受けない（舞台が受ける）、absolute inset-0 は、舞台いっぱいに重ねる、select-none は、絵を選択できなくする、text-sm は小さめの文字、text-mute は控えめな色。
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
