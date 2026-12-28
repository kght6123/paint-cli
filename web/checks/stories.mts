// 部品（components/ の atoms・molecules・organisms・templates と、pages）の .tsx に、同じ名前の .stories.tsx が無ければ、違反として知らせる。
import { isUnderTests, listFiles, readText } from './files.mts';

// 見る場所。web/src の下の、段のフォルダと pages。hooks と、段の外（main.tsx など）は、画面の部品ではないので見ない。
// `^` は文字の先頭、`.+` は 1 文字以上の何か、`(a|b)` は「a か b」。`/` は正規表現の区切りなので `\/` と書く。
const PART = /^web\/src\/(components\/(atoms|molecules|organisms|templates)|pages)\/.+\.tsx$/i;
// ストーリー自身と、テスト（.test.tsx）は、ストーリーの要らないファイル。web/tests/ の中も要らない（わざと違反した見本を含む）。
// `\.(stories|test)\.tsx$` は、「.stories.tsx か .test.tsx で終わる」。
const EXEMPT = /\.(stories|test)\.tsx$/i;

// ストーリーに要るもの: export default（メタ情報）と、1 つ以上の名前つきの値の export（`export const Primary = ...` など）。
// `export type`・`export interface`・`export {}`・`export * from` は、画面の見本ではないので数えない。
// `^` と m（複数行）で、行の先頭の export を探す。`(const|let|...)` は「どれか 1 つ」。\s は空白、\b は単語の切れ目。
const DEFAULT_EXPORT = /^export\s+default\b/m;
const NAMED_EXPORT = /^export\s+(const|let|function|async\s+function|class)\b/m;

// new Set(並び) は、重複しない集まりにする。[...集まり] は、並びに戻す（... は展開）。
// replace(正規表現, 文) は、合った所を置き換える（部品の名前から、ストーリーの名前を作る）。
// `!値` は、真と偽をひっくり返す（ストーリーのファイルが無いものだけ残す）。
export function checkStories(root: string): string[] {
    const files = new Set(listFiles(root));
    // stories は、部品ごとに期待するストーリーの場所。missing は、そのファイルが無いもの。
    const stories = [...files]
        .filter((path) => PART.test(path) && !EXEMPT.test(path) && !isUnderTests(path))
        .map((path) => path.replace(/\.tsx$/i, '.stories.tsx'));
    const missing = stories
        .filter((story) => !files.has(story))
        .map((story) => `${story}: 部品にストーリーがありません。同じ名前の .stories.tsx を作ってください`);
    // 有るストーリーは、中身を読む。export default か、名前つきの export が無ければ、中身が空とみなす。
    const empty = stories
        .filter((story) => files.has(story))
        .filter((story) => {
            const text = readText(root, story);
            return !DEFAULT_EXPORT.test(text) || !NAMED_EXPORT.test(text);
        })
        .map(
            (story) =>
                `${story}: ストーリーの中身が足りません。export default（メタ情報）と、名前つきの export が 1 つ以上要ります`,
        );
    return [...missing, ...empty];
}
