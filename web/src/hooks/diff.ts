// CSSProperties は style に渡せる型（stage.ts で説明済み）。isRecord は、値が「名前から値を引けるオブジェクト」かを調べる型の述語（viewer.ts。この PR で、ほかのファイルからも読めるよう export を足した）。
import type { CSSProperties } from 'react';
import type { Size } from './stage.ts';
import { isRecord } from './viewer.ts';

// 変更範囲（bbox）の左上（x, y）と大きさ（w, h）。単位は画素。Size は幅と高さ。
export type Bbox = { readonly x: number; readonly y: number; readonly w: number; readonly h: number };

// readonly string[] は、文字（領域の id）の並びで、書き換えない型。type 名前 = ... は、型に名前を付ける。
// 領域の増減。API は、領域の id の並びで返す。
type Ids = readonly string[];
type RegionChanges = { readonly added: Ids; readonly changed: Ids; readonly removed: Ids };

// GET /api/diff の答えのうち、画面が使う項目。bbox が null なのは、差が無いとき（Bbox | null は「Bbox か null」）。canvas は、比べる絵の大きさ。
export type DiffInfo = {
    readonly changed_pixels: number;
    readonly bbox: Bbox | null;
    readonly size_changed: boolean;
    readonly canvas: Size;
    readonly regions: RegionChanges;
};

// value is Bbox は型の述語（isRecord で説明済み）。[a, b, c, d].every((item) => 条件) は、全部の要素が条件を満たすか。typeof item === 'number' は、数か。
function isBbox(value: unknown): value is Bbox {
    return isRecord(value) && [value.x, value.y, value.w, value.h].every((item) => typeof item === 'number');
}

function isSize(value: unknown): value is Size {
    return isRecord(value) && typeof value.width === 'number' && typeof value.height === 'number';
}

// Array.isArray(x) は、配列か。item.every(...) で、中身が全部文字か。added・changed・removed の 3 つとも調べる。
// isIds は、文字（id）だけの配列か。added・changed・removed の 3 つ全部（every）が、そうなら合格。(item: unknown) => ... は、その場で書いた関数。
function isRegionChanges(value: unknown): value is RegionChanges {
    const isIds = (item: unknown) => Array.isArray(item) && item.every((id) => typeof id === 'string');

    return isRecord(value) && [value.added, value.changed, value.removed].every(isIds);
}

// API の答え（unknown）の形を確かめて、必要な項目だけを取り出す。合わなければ undefined。分割代入と、オブジェクトでなければ空のオブジェクトで代用する書き方は、viewer.ts の parseProject で説明済み。
// 条件を && でつなぎ、全部通れば項目をまとめたオブジェクトを、通らなければ undefined を返す（条件 ? A : B）。bbox === null || isBbox(bbox) は、null か、正しい bbox。TypeScript は、確かめたあとの値の型を絞り込んでくれる。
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

// 比べた結果を、画面に出す 1 行の文字にする。bbox が null なら「変更なし」。大きさが違うときは、先頭に足す。regions.added.length は、増えた領域の数（配列の長さ）。
// `...${式}...` はテンプレート文字列（式を埋め込んだ文字）。
export function describeDiff(diff: DiffInfo): string {
    const { bbox, regions } = diff;
    if (bbox === null) return '変更なし';
    const size = diff.size_changed ? '大きさが違います ・ ' : '';
    const area = `範囲 (${bbox.x}, ${bbox.y}) ${bbox.w}×${bbox.h}`;
    const counts = `追加 ${regions.added.length} ・ 変更 ${regions.changed.length} ・ 削除 ${regions.removed.length}`;

    return `${size}変更 ${diff.changed_pixels} 画素 ・ ${area} ・ 領域 ${counts}`;
}

// 枠の位置と大きさを、絵に対する割合（%）にして style の値にする。x ÷ 絵の幅 × 100 が、左端の位置（%）。絵がどんな大きさで表示されても、枠は同じ場所に重なる。
export function bboxStyle(bbox: Bbox, canvas: Size): CSSProperties {
    return {
        left: `${(bbox.x / canvas.width) * 100}%`,
        top: `${(bbox.y / canvas.height) * 100}%`,
        width: `${(bbox.w / canvas.width) * 100}%`,
        height: `${(bbox.h / canvas.height) * 100}%`,
    };
}
