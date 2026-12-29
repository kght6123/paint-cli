// 使い方: node scripts/test-report/run.mts <結果のフォルダ>。まとめ（Markdown）を標準出力に出す。
import { buildReport } from './report.mts';

const dir = process.argv[2];

if (!dir) {
    process.stderr.write('使い方: node scripts/test-report/run.mts <結果のフォルダ>\n');
    process.exitCode = 2;
} else {
    process.stdout.write(buildReport(dir));
}
