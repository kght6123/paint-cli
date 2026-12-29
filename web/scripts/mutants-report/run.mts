// 使い方: node scripts/mutants-report/run.mts <mutants.out のフォルダ> <終了コード|skip|unknown>。まとめ（Markdown）を標準出力に出す。
import { buildMutantsReport } from './report.mts';

// process.argv の 2 番目と 3 番目から、渡した引数を取る（0 番目は node、1 番目はこのファイル）。
const dir = process.argv[2];
const status = process.argv[3];

// !dir || !status は、どちらかが空（渡されていない）とき真。||（または）。
if (!dir || !status) {
    // 使い方は標準エラー（stderr）に出し、終了コードを 2 にする（引数の誤り。paint の終了コードと同じ決まり）。
    process.stderr.write(
        '使い方: node scripts/mutants-report/run.mts <mutants.out のフォルダ> <終了コード|skip|unknown>\n',
    );
    process.exitCode = 2;
} else {
    // まとめは標準出力に出す。ci.yml が >> で、ジョブのサマリのファイルに足す。
    process.stdout.write(buildMutantsReport(dir, status));
}
