// 使い方: node scripts/golden-report/run.mts <落ちた絵のフォルダ>。まとめ（Markdown）を標準出力に出す。落ちた見本が無ければ何も出さない。
import { buildGoldenReport } from './report.mts';

const dir = process.argv[2];

if (!dir) {
    process.stderr.write('使い方: node scripts/golden-report/run.mts <落ちた絵のフォルダ>\n');
    process.exitCode = 2;
} else {
    process.stdout.write(buildGoldenReport(dir));
}
