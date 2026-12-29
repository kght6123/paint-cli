// 見本ごとの状態（変更・追加・削除・変化なし）を決める、純粋な関数。
// pr-ui-review スキルの capture.mjs の状態の決め方を、取り出して .mts にしたもの。

import { sha256 } from './shoot.mts';

export type Status = 'changed' | 'added' | 'removed' | 'unchanged';

// ノイズとみなす違いの割合の既定の上限（違う画素 ÷ 全部の画素）。0.00001 は 0.001%。800 × 600 画素（48 万画素）の画像で約 5 画素で、1 文字の差し替え（約 20〜50 画素）や、細い枠の色の変化は、これを超えるので見逃さない。
// 撮影は、同じ画像が 2 回続くまで撮り直す（落ち着かせる）ので、本物のぶれは、ほとんど出ない。ここは、それでも残る数画素のぶれだけを許す。
const DEFAULT_NOISE_RATIO = 0.00001;

// ノイズとみなす違いの割合の上限。環境変数 UI_REVIEW_NOISE_RATIO の値（文字）を読む。0 以上 1 以下の数だけを受け付け、空・数でない・範囲の外なら既定。0 は「ノイズにしない」。
export function noiseLimit(value: string | undefined): number {
    // 空の文字は、Number('') が 0 になってしまうので、先に既定に決める。trim() は前後の空白を消す。
    if (value === undefined || value.trim() === '') return DEFAULT_NOISE_RATIO;
    // Number(文) は、文を数にする（読めなければ NaN）。Number.isFinite は、NaN や無限大でない数か。
    const parsed = Number(value);
    return Number.isFinite(parsed) && parsed >= 0 && parsed <= 1 ? parsed : DEFAULT_NOISE_RATIO;
}

// 画素で比べる前に決まる状態。head だけ → added、base だけ → removed、PNG が 1 バイトも違わない → unchanged。決まらなければ null（画素で比べる）。
export function initialStatus(basePng: Buffer | null, headPng: Buffer | null): Status | null {
    if (!basePng) return 'added';
    if (!headPng) return 'removed';
    return sha256(basePng) === sha256(headPng) ? 'unchanged' : null;
}

// 画素で比べたあとの状態。先に決まっていればそれ、無ければ違う画素の割合（diffRatio）で決める。
// 違いが 0 より大きくても、ノイズの上限以下なら「変化なし」にして、noise の印を付ける（件数は report に残る）。
export function pickStatus(
    initial: Status | null,
    diffRatio: number | null,
    limit: number,
): { status: Status; noise: boolean } {
    const status = initial ?? (diffRatio === 0 ? 'unchanged' : 'changed');
    const noise = status === 'changed' && diffRatio !== null && diffRatio > 0 && diffRatio <= limit;
    return { status: noise ? 'unchanged' : status, noise };
}
