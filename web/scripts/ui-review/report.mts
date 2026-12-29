// 撮影の結果（out/report.json）の型。capture が書き、render-html と commands が読む。
// 型だけのファイル（実行するときは何も残らない）。
import type { CaptureError, Story } from './checklist.mts';

// 撮影の結果 1 件。Story に、画素の違いと、変わった見本の画像のファイル名（report.json からの相対）を足したもの。
export type ReportStory = Story & {
    diffPixels: number | null;
    diffRatio: number | null;
    unstable: boolean;
    noise?: boolean;
    base?: string;
    head?: string;
    diff?: string;
};

export type Report = {
    baseSha: string | null;
    headSha: string | null;
    stories: ReportStory[];
    errors: CaptureError[];
};
