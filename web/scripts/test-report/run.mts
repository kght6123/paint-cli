// 使い方: node scripts/test-report/run.mts <結果のフォルダ>。まとめ（Markdown）を標準出力に出す。
import { buildReport } from './report.mts';

// process.argv は、コマンドの引数の並び（0 番目が node、1 番目がこのファイル、2 番目から渡した引数）。
const dir = process.argv[2];

// !値 は、値が空（undefined など）のとき真。引数が無ければ、使い方を標準エラーに出して、終了コード 2 にする。
if (!dir) {
    // stderr は標準エラー、stdout は標準出力。write は、改行を足さずに出す（改行は文に含める）。
    process.stderr.write('使い方: node scripts/test-report/run.mts <結果のフォルダ>\n');
    // exitCode は、終わるときの終了コード。ここで直接 exit せず、出力を書き切ってから終わらせる。
    process.exitCode = 2;
} else {
    process.stdout.write(buildReport(dir));
}
