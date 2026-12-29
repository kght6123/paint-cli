// 撮影の入口。使い方: node web/scripts/ui-review/capture.mts --base <base の storybook-static> --head <head の storybook-static> --out <出力先>
// 環境変数: BASE_SHA・HEAD_SHA（report.json に書く）、UI_REVIEW_NOISE_RATIO（ノイズとみなす違いの割合の上限。既定 0.00001）。
// pr-ui-review スキルの capture.mjs の末尾（引数を読んで main を呼ぶ所）を、.mts にしたもの。

import { parseArgs } from './args.mts';
import { runCapture } from './run-capture.mts';
import { noiseLimit } from './status.mts';

const args = parseArgs(process.argv.slice(2));

// 必須の引数が無ければ、使い方を出して失敗にする。あれば撮影する。
if (!args.head || !args.out) {
    process.stderr.write('使い方: capture.mts --base <dir> --head <dir> --out <dir>\n');
    process.exitCode = 2;
} else {
    runCapture({
        base: args.base,
        head: args.head,
        out: args.out,
        noiseRatio: noiseLimit(process.env.UI_REVIEW_NOISE_RATIO),
        baseSha: process.env.BASE_SHA,
        headSha: process.env.HEAD_SHA,
    }).catch((error: unknown) => {
        process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
        process.exitCode = 1;
    });
}
