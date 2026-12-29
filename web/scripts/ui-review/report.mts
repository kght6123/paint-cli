// 撮影の結果（out/report.json）の型。capture が書き、render-html と commands が読む。
// 型だけのファイル（実行するときは何も残らない）。
import type { CaptureError, Story } from './checklist.mts';

// 撮影の結果 1 件。Story に、画素の違いと、変わった見本の画像のファイル名（report.json からの相対）を足したもの。
// A & B は、A と B の両方の項目を持つ型（交差型）。ここでは、Story の項目に、下の項目を足す。
// number | null は「数か null」。base?: string は、あってもなくてもよい項目（画像が無いときは無い）。
export type ReportStory = Story & {
    diffPixels: number | null;
    diffRatio: number | null;
    unstable: boolean;
    noise?: boolean;
    base?: string;
    head?: string;
    diff?: string;
};

// 撮影の結果の全体。stories は撮影した全部、errors は撮影に失敗したもの。
export type Report = {
    baseSha: string | null;
    headSha: string | null;
    stories: ReportStory[];
    errors: CaptureError[];
    // ノイズ（違いが小さすぎて「変化なし」にした見本）の数。チェックリストには出さないが、見落としを調べられるよう、ここに残す。古い report.json には無い。
    noiseCount?: number;
};
