// Bbox と Size は型（hooks/diff.ts）。bboxStyle は、枠の位置と大きさを %で返す。atoms は、hooks を読める。
import { bboxStyle } from '../../hooks/diff.ts';
import type { Bbox, Size } from '../../hooks/diff.ts';

type Props = { bbox: Bbox; canvas: Size };

/** 変更範囲の枠。置き場所（relative の箱）に対する割合で、位置と大きさを決める。操作は受けない */
// role="img" と aria-label は、読み上げソフトとテストに「変更範囲」という絵として伝える。style={bboxStyle(...)} で、位置と大きさ（絵に対する割合）を渡す。
// Tailwind: pointer-events-none は、操作を受けない（下の境目のつまみが受ける）、absolute は、置き場所（relative の箱）の中で位置を決める、border-2 は 2px の枠、border-dashed は破線、border-amber-300 は黄色の枠の色。
export function BboxFrame({ bbox, canvas }: Props) {
    return (
        <div
            role="img"
            aria-label="変更範囲"
            style={bboxStyle(bbox, canvas)}
            className="pointer-events-none absolute border-2 border-dashed border-amber-300"
        />
    );
}
