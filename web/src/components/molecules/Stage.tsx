// ReactNode は、JSX の中に置けるもの全部の型（ViewerLayout.tsx で説明済み）。fitStyle は、縦横比を保って収まる大きさの style（hooks/stage.ts）。
import type { ReactNode } from 'react';
import { fitStyle } from '../../hooks/stage.ts';

// children は、部品の開始タグと終了タグの間に書いた中身。props の 1 つとして受け取る。
type Props = { width: number; height: number; children: ReactNode };

/** 絵の縦横比を保って、置き場所いっぱいに収まる舞台。中身は、舞台いっぱいに重ねて置く */
export function Stage({ width, height, children }: Props) {
    // 外の箱: flex は並べる箱、min-h-0 は中身より小さくなってよい、w-full は幅いっぱい、flex-1 は余った高さを使う、items-center と justify-center は縦横の中央に置く。
    // [container-type:size] は、Tailwind で CSS の項目を直接書く書き方（[項目:値]）。この箱を「大きさの基準」にして、中の cqw と cqh（この箱の幅・高さの 1%）が使えるようになる。
    // 内の箱: relative は、中の absolute の子の基準にする。style={fitStyle(...)} の外側の { } は「JavaScript の式」、style は CSS の項目のオブジェクトを受ける。{children} は、受け取った中身をここに置く。
    return (
        <div className="flex min-h-0 w-full flex-1 items-center justify-center [container-type:size]">
            <div className="relative" style={fitStyle(width, height)}>
                {children}
            </div>
        </div>
    );
}
