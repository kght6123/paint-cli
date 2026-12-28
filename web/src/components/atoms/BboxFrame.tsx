import { bboxStyle } from '../../hooks/diff.ts';
import type { Bbox, Size } from '../../hooks/diff.ts';

type Props = { bbox: Bbox; canvas: Size };

/** 変更範囲の枠。置き場所（relative の箱）に対する割合で、位置と大きさを決める。操作は受けない */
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
