// 自作の検査の入口。`node checks/run.mts [リポジトリの場所]` で、Node がそのまま動かす。
// 違反があれば、1件ずつ標準エラーに出して、終了コード 1 にする。
import { join } from 'node:path';
import { checkComponentOrder } from './component-order.mts';
import { checkNoJs } from './no-js.mts';
import { checkNoSuppress } from './no-suppress.mts';
import { checkStories } from './stories.mts';

// 引数が無ければ、このリポジトリ（web/checks の2つ上）を検査する。
const root = process.argv[2] ?? join(import.meta.dirname, '../..');
const CHECKS: [string, (root: string) => string[]][] = [
    ['JS のファイル', checkNoJs],
    ['検査を黙らせるコメント', checkNoSuppress],
    ['部品のストーリー', checkStories],
    ['部品の中の順番と let x;', checkComponentOrder],
];

const found = CHECKS.flatMap(([name, check]) => check(root).map((problem) => `違反（${name}）: ${problem}\n`));

process.stderr.write(found.join(''));
process.stdout.write(`自作の検査: ${CHECKS.length} 種、違反 ${found.length} 件\n`);
process.exitCode = found.length === 0 ? 0 : 1;
