// JS のファイル（.js .jsx .mjs .cjs）を見つけたら、違反として知らせる。書くのは TypeScript だけ。
import { listFiles } from './files.mts';

const JS_FILE = /\.(js|jsx|mjs|cjs)$/;

// root は、リポジトリの一番上。node_modules・target・dist・.git の中は見ない。
export function checkNoJs(root: string): string[] {
    return listFiles(root)
        .filter((path) => JS_FILE.test(path))
        .map((path) => `${path}: JS のファイルは置けません。TypeScript（.ts .tsx .mts）で書いてください`);
}
