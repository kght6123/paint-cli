import type { CSSProperties } from 'react';
import { isRecord } from './viewer.ts';

export type Bbox = { readonly x: number; readonly y: number; readonly w: number; readonly h: number };
export type Size = { readonly width: number; readonly height: number };

// 領域の増減。API は、領域の id の並びで返す。
type Ids = readonly string[];
type RegionChanges = { readonly added: Ids; readonly changed: Ids; readonly removed: Ids };

export type DiffInfo = {
    readonly changed_pixels: number;
    readonly bbox: Bbox | null;
    readonly size_changed: boolean;
    readonly canvas: Size;
    readonly regions: RegionChanges;
};

function isBbox(value: unknown): value is Bbox {
    return isRecord(value) && [value.x, value.y, value.w, value.h].every((item) => typeof item === 'number');
}

function isSize(value: unknown): value is Size {
    return isRecord(value) && typeof value.width === 'number' && typeof value.height === 'number';
}

function isRegionChanges(value: unknown): value is RegionChanges {
    return (
        isRecord(value) &&
        [value.added, value.changed, value.removed].every(
            (item) => Array.isArray(item) && item.every((id) => typeof id === 'string'),
        )
    );
}

export function parseDiff(value: unknown): DiffInfo | undefined {
    const { changed_pixels, bbox, size_changed, canvas, regions } = isRecord(value)
        ? value
        : ({} as Record<string, unknown>);

    return typeof changed_pixels === 'number' &&
        (bbox === null || isBbox(bbox)) &&
        typeof size_changed === 'boolean' &&
        isSize(canvas) &&
        isRegionChanges(regions)
        ? { changed_pixels, bbox, size_changed, canvas, regions }
        : undefined;
}

export function describeDiff(diff: DiffInfo): string {
    const { bbox, regions } = diff;
    if (bbox === null) return '変更なし';
    const size = diff.size_changed ? '大きさが違います ・ ' : '';
    const area = `範囲 (${bbox.x}, ${bbox.y}) ${bbox.w}×${bbox.h}`;
    const counts = `追加 ${regions.added.length} ・ 変更 ${regions.changed.length} ・ 削除 ${regions.removed.length}`;

    return `${size}変更 ${diff.changed_pixels} 画素 ・ ${area} ・ 領域 ${counts}`;
}

export function bboxStyle(bbox: Bbox, canvas: Size): CSSProperties {
    return {
        left: `${(bbox.x / canvas.width) * 100}%`,
        top: `${(bbox.y / canvas.height) * 100}%`,
        width: `${(bbox.w / canvas.width) * 100}%`,
        height: `${(bbox.h / canvas.height) * 100}%`,
    };
}
