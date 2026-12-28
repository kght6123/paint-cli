// 部品（components/ の atoms・molecules・organisms・templates と、pages）の .tsx に、同じ名前の .stories.tsx が無ければ、違反として知らせる。
import { isUnderTests, listFiles } from './files.mts';

// 見る場所。web/src の下の、段のフォルダと pages。hooks と、段の外（main.tsx など）は、画面の部品ではないので見ない。
const PART = /^web\/src\/(components\/(atoms|molecules|organisms|templates)|pages)\/.+\.tsx$/;
// ストーリー自身と、テスト（.test.tsx）は、ストーリーの要らないファイル。tests/ の中も要らない（わざと違反した見本を含む）。
const EXEMPT = /\.(stories|test)\.tsx$/;

export function checkStories(root: string): string[] {
    const files = new Set(listFiles(root));
    return [...files]
        .filter((path) => PART.test(path) && !EXEMPT.test(path) && !isUnderTests(path))
        .map((path) => path.replace(/\.tsx$/, '.stories.tsx'))
        .filter((story) => !files.has(story))
        .map((story) => `${story}: 部品にストーリーがありません。同じ名前の .stories.tsx を作ってください`);
}
