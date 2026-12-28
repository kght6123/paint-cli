// JS のファイル（.js .jsx .mjs .cjs）を見つけたら、違反として知らせる。書くのは TypeScript だけ。
import { listFiles } from './files.mts';

// /.../ は正規表現。\. は「. という文字」、(a|b) は「a か b」、$ は「文字の終わり」。
const JS_FILE = /\.(js|jsx|mjs|cjs)$/;

// root は、リポジトリの一番上。node_modules・target・dist・.git の中は見ない。
export function checkNoJs(root: string): string[] {
    // filter は、条件が真の要素だけを残す。.test(文) は、正規表現に合うか（true か false）。map は、1つずつ別の値（ここでは説明の文）に変える。
    return listFiles(root)
        .filter((path) => JS_FILE.test(path))
        .map((path) => `${path}: JS のファイルは置けません。TypeScript（.ts .tsx .mts）で書いてください`);
}
