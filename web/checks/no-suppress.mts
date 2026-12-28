// 検査を黙らせるコメントを、文字で探す。Oxlint には、黙らせるコメントを無効にする設定が無いので、ここで止める。
import { listFiles, readText } from './files.mts';

const TS_FILE = /\.(ts|tsx|mts|cts)$/i;
// 自分のソースに止める文字をそのまま書くと、この検査が自分を見つけてしまう。そのため、2つに割って書いてつなぐ。
// [['a','b'], ...] は、並びの並び。.map((pieces) => pieces.join('')) は、中の並びを1つの文につなぐ。join('') は、区切りなしでつなぐ。
const WORDS = [
    ['oxlint', '-disable'],
    ['eslint', '-disable'],
    ['@ts', '-ignore'],
    ['@ts', '-nocheck'],
    // 説明つきの expect-error も止める（理由を書けば通す、は取らない）。
    ['@ts', '-expect-error'],
].map((pieces) => pieces.join(''));

// わざと違反したファイルの置き場は、見ない（そこにはこの文字が、狙って書いてある）。
// `A && !B` は「A かつ B ではない」。startsWith は、先頭が一致するか。
function isChecked(path: string): boolean {
    return TS_FILE.test(path) && !path.startsWith('web/tests/violations/');
}

// 1行ずつ見て、止める文字を含む行を「パス:行番号」で返す。コメントかどうかは見ない（文字の中でも止める）。
// `.filter(isChecked)` のように、関数の名前をそのまま渡すこともできる（(path) => isChecked(path) と同じ）。
export function checkNoSuppress(root: string): string[] {
    return listFiles(root)
        .filter(isChecked)
        .flatMap((path) =>
            // split('\n') は、改行で区切って、1行ずつの並びにする。
            readText(root, path)
                .split('\n')
                .flatMap((line, index) => {
                    // find は、条件に合う最初の要素を返す（無ければ undefined）。undefined は「値が無い」を表す値。
                    const word = WORDS.find((candidate) => line.includes(candidate));
                    // `A ? [] : [x]` で、無ければ空の並び、あれば説明1件の並び。index は 0 から数えるので、+1 して行番号にする。
                    return word === undefined
                        ? []
                        : [`${path}:${index + 1}: ${word} は書けません（検査は黙らせず、直してください）`];
                }),
        );
}
