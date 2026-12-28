import type { CSSProperties } from 'react';

export function fitStyle(width: number, height: number): CSSProperties {
    return { aspectRatio: `${width} / ${height}`, width: `min(100cqw, ${(width / height).toFixed(6)} * 100cqh)` };
}
