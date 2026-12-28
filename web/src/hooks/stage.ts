// CSSProperties は、style に渡せる CSS の項目の型。import type は、型だけを読む（実行時には消える）。
import type { CSSProperties } from 'react';

/** 絵の大きさ（画素） */
export type Size = { readonly width: number; readonly height: number };

// 絵の縦横比を保ったまま、置き場所（親）いっぱいに収まる大きさを、style の値にして返す。aspectRatio は縦横比（`幅 / 高さ`）。
// cqw と cqh は、親（container-type: size の箱）の幅・高さの 1% の長さ。min(a, b) は小さいほう。幅は「親の幅」か「親の高さ × 縦横比」の小さいほうにすると、高さも親に収まる。
// (width / height).toFixed(6) は、割り算の結果を小数 6 桁の文字にする。`...${式}...` は、式を埋め込んだ文字（テンプレート文字列）。
// 高さが 0 だと、割り算が Infinity になり、無効な CSS になる。Number.isFinite は、有限の数か（Infinity と NaN は false）。縦横比が決められないときは、親いっぱいの大きさにする。
export function fitStyle(width: number, height: number): CSSProperties {
    const ratio = width / height;

    if (!Number.isFinite(ratio) || ratio <= 0) return { width: '100cqw', height: '100cqh' };

    return { aspectRatio: `${width} / ${height}`, width: `min(100cqw, ${ratio.toFixed(6)} * 100cqh)` };
}

// 2 枚の絵を重ねる台紙の大きさ。幅も高さも大きいほう（DESIGN §5 の diff と同じ決まり）。Math.max は大きいほう。
export function canvasOf(a: Size, b: Size): Size {
    return { width: Math.max(a.width, b.width), height: Math.max(a.height, b.height) };
}

// 台紙（canvas）の中で、絵（size）を置く style。左上に合わせ、大きさは台紙に対する割合（引き伸ばさない）。足りない所は、何も置かないので透けて見える。
export function layerStyle(size: Size, canvas: Size): CSSProperties {
    return {
        left: 0,
        top: 0,
        width: `${(size.width / canvas.width) * 100}%`,
        height: `${(size.height / canvas.height) * 100}%`,
    };
}
