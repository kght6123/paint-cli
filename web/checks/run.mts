// 自作の検査の入口。`node checks/run.mts [リポジトリの場所]` で、Node がそのまま動かす。
// 違反があれば、1件ずつ標準エラーに出して、終了コード 1 にする。
// join は、パスをつなぐ。
import { join } from 'node:path';
import { checkComponentOrder } from './component-order.mts';
import { checkNoJs } from './no-js.mts';
import { checkNoSuppress } from './no-suppress.mts';
import { checkStories } from './stories.mts';

// 引数が無ければ、このリポジトリ（web/checks の2つ上）を検査する。
// process.argv は、コマンドの引数の並び（0 番目が node、1 番目がこのファイル、2 番目から渡した引数）。`a ?? b` は、a が無ければ b。import.meta.dirname は、このファイルのあるフォルダ。
const root = process.argv[2] ?? join(import.meta.dirname, '../..');
// 型 `[文, 関数][]` は、「文と関数の組」の並び。組はタプルと呼び、長さと各場所の型が決まっている。(root: string) => string[] は、文を受け取り、文の並びを返す関数の型。
const CHECKS: [string, (root: string) => string[]][] = [
    ['JS のファイル', checkNoJs],
    ['検査を黙らせるコメント', checkNoSuppress],
    ['部品のストーリー', checkStories],
    ['部品の中の順番と let x;', checkComponentOrder],
];

// `([name, check]) =>` は、引数の組を、名前をつけて分けて受け取る書き方（分割代入）。違反1件ごとに、見出しつきの1行に変える。
const found = CHECKS.flatMap(([name, check]) => check(root).map((problem) => `違反（${name}）: ${problem}\n`));

// write は、改行を足さずに出す（改行は文に含める）。stderr は標準エラー、stdout は標準出力。
process.stderr.write(found.join(''));
process.stdout.write(`自作の検査: ${CHECKS.length} 種、違反 ${found.length} 件\n`);
// exitCode は、終わるときの終了コード。0 が成功、0 以外が失敗。ここで直接 exit せず、出力を書き切ってから終わらせる。
process.exitCode = found.length === 0 ? 0 : 1;
