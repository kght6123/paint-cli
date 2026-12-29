// 使い方: node scripts/golden-report/run.mts <落ちた絵のフォルダ>。まとめ（Markdown）を標準出力に出す。落ちた見本が無ければ何も出さない。
import { buildGoldenReport } from './report.mts';

// process.argv の 2 番目から、渡したフォルダの名前を取る（0 番目は node、1 番目はこのファイル）。
const dir = process.argv[2];

// !値 は、値が空のとき真。引数が無ければ、使い方を標準エラーに出して、終了コード 2 にする。
if (!dir) {
    process.stderr.write('使い方: node scripts/golden-report/run.mts <落ちた絵のフォルダ>\n');
    process.exitCode = 2;
} else {
    process.stdout.write(buildGoldenReport(dir));
}
