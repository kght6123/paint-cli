// CSSProperties は、style に渡せる CSS の項目の型。import type は、型だけを読む（実行時には消える）。
import type { CSSProperties } from 'react';
import type { ZoomState } from './zoom.ts';

// 絵の縦横比を保ったまま、置き場所（親）いっぱいに収まる大きさを、style の値にして返す。aspectRatio は縦横比（`幅 / 高さ`）。
// cqw と cqh は、親（container-type: size の箱）の幅・高さの 1% の長さ。min(a, b) は小さいほう。幅は「親の幅」か「親の高さ × 縦横比」の小さいほうにすると、高さも親に収まる。
// (width / height).toFixed(6) は、割り算の結果を小数 6 桁の文字にする。`...${式}...` は、式を埋め込んだ文字（テンプレート文字列）。
export function fitStyle(width: number, height: number): CSSProperties {
    return { aspectRatio: `${width} / ${height}`, width: `min(100cqw, ${(width / height).toFixed(6)} * 100cqh)` };
}

export function stageStyle(width: number, height: number, zoom: ZoomState): CSSProperties {
    if (zoom.fit) return fitStyle(width, height);

    return {
        width: width * zoom.scale,
        height: height * zoom.scale,
        transform: `translate(calc(-50% + ${zoom.x}px), calc(-50% + ${zoom.y}px))`,
    };
}
