// 見本ごとの状態（変更・追加・削除・変化なし）を決める、純粋な関数。
// pr-ui-review スキルの capture.mjs の状態の決め方を、取り出して .mts にしたもの。

import { sha256 } from './shoot.mts';

export type Status = 'changed' | 'added' | 'removed' | 'unchanged';

// ノイズとみなす画素数の既定の上限。縮小したサムネイル画像のまわりなどで、数画素だけ描画がぶれることがあるため。
const DEFAULT_NOISE_PIXELS = 50;

// ノイズとみなす画素数の上限。環境変数 UI_REVIEW_NOISE_PIXELS の値（文字）を読む。整数でない・負・空なら既定の 50。
export function noiseLimit(value: string | undefined): number {
    // Number.parseInt は文字列を整数に変える関数。第 2 引数 10 は 10 進数の意味。
    const parsed = Number.parseInt(value ?? '', 10);
    // 1.5 のような小数は、parseInt が 1 にしてしまうので、文字と読み戻した値が合うかも確かめる。
    return Number.isInteger(parsed) && parsed >= 0 && String(parsed) === value ? parsed : DEFAULT_NOISE_PIXELS;
}

// 画素で比べる前に決まる状態。head だけ → added、base だけ → removed、PNG が 1 バイトも違わない → unchanged。決まらなければ null（画素で比べる）。
export function initialStatus(basePng: Buffer | null, headPng: Buffer | null): Status | null {
    if (!basePng) return 'added';
    if (!headPng) return 'removed';
    return sha256(basePng) === sha256(headPng) ? 'unchanged' : null;
}

// 画素で比べたあとの状態。先に決まっていればそれ、無ければ違う画素の数で決める。
// 違いが 1 画素以上でも、ノイズの上限以下なら「変化なし」にして、noise の印を付ける。
export function pickStatus(
    initial: Status | null,
    diffPixels: number | null,
    limit: number,
): { status: Status; noise: boolean } {
    const status = initial ?? (diffPixels === 0 ? 'unchanged' : 'changed');
    const noise = status === 'changed' && diffPixels !== null && diffPixels > 0 && diffPixels <= limit;
    return { status: noise ? 'unchanged' : status, noise };
}
