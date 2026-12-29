// 使い方: node scripts/mutants-report/run.mts <mutants.out のフォルダ> <終了コード|skip|unknown>。まとめ（Markdown）を標準出力に出す。
import { buildMutantsReport } from './report.mts';

const dir = process.argv[2];
const status = process.argv[3];

if (!dir || !status) {
    process.stderr.write(
        '使い方: node scripts/mutants-report/run.mts <mutants.out のフォルダ> <終了コード|skip|unknown>\n',
    );
    process.exitCode = 2;
} else {
    process.stdout.write(buildMutantsReport(dir, status));
}
