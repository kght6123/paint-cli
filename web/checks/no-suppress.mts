// 検査を黙らせるコメントを、文字で探す。Oxlint には、黙らせるコメントを無効にする設定が無いので、ここで止める。
import { listFiles, readText } from './files.mts';

const TS_FILE = /\.(ts|tsx|mts|cts)$/;
// 自分のソースに止める文字をそのまま書くと、この検査が自分を見つけてしまう。そのため、2つに割って書いてつなぐ。
const WORDS = [
    ['oxlint', '-disable'],
    ['eslint', '-disable'],
    ['@ts', '-ignore'],
    ['@ts', '-nocheck'],
].map((pieces) => pieces.join(''));

// わざと違反したファイルの置き場は、見ない（そこにはこの文字が、狙って書いてある）。
function isChecked(path: string): boolean {
    return TS_FILE.test(path) && !path.startsWith('web/tests/violations/');
}

// 1行ずつ見て、止める文字を含む行を「パス:行番号」で返す。コメントかどうかは見ない（文字の中でも止める）。
export function checkNoSuppress(root: string): string[] {
    return listFiles(root)
        .filter(isChecked)
        .flatMap((path) =>
            readText(root, path)
                .split('\n')
                .flatMap((line, index) => {
                    const word = WORDS.find((candidate) => line.includes(candidate));
                    return word === undefined
                        ? []
                        : [`${path}:${index + 1}: ${word} は書けません（検査は黙らせず、直してください）`];
                }),
        );
}
