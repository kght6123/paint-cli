// コマンドの入口。使い方:
//   node web/scripts/ui-review/cli.mts publish --report out/report.json --pr N --head SHA --html out/report.html
//   node web/scripts/ui-review/cli.mts approve
//   node web/scripts/ui-review/cli.mts render --report out/report.json --out out/report.html [--pr N] [--comment-url URL]（手元の確認用）
// pr-ui-review スキルの checklist.mjs の末尾（直接動かされたときの処理）と、render-html.mjs の末尾を、まとめたもの。

// import { 名前 } from './ファイル.mts' は、同じフォルダのファイルから読み込む（拡張子まで書く）。
import { readFile, writeFile } from 'node:fs/promises';
import { parseArgs } from './args.mts';
import { approve, publishCaptured } from './commands.mts';
import { renderHtml } from './render-html.mts';
import type { Report } from './report.mts';

// 使い方の説明（引数が足りないときに出す）。
const USAGE =
    '使い方: cli.mts publish --report out/report.json --pr N --head SHA --html out/report.html | cli.mts approve | cli.mts render --report out/report.json --out out/report.html';

// render: 手元で、report.json から HTML を作って書く（Artifact には載せない）。
async function render(args: Record<string, string | undefined>): Promise<void> {
    // { report: reportPath, ... } = args は、項目 report を reportPath という名前の変数に取り出す書き方。'comment-url' のように - を含む名前は、引用符で囲む。
    const { report: reportPath, out, pr, 'comment-url': commentUrl } = args;
    if (!reportPath || !out) throw new Error(USAGE);
    const report = JSON.parse(await readFile(reportPath, 'utf8')) as Report;
    await writeFile(out, await renderHtml({ report, reportPath, pr: pr ?? '', commentUrl: commentUrl ?? null }));
}

// 引数から、動かすコマンドを選ぶ。足りない引数は、使い方を出して失敗にする。
async function run(argv: string[]): Promise<void> {
    // [mode, ...rest] = argv は、並びの最初を mode に、残りを rest に分ける書き方（分割代入）。
    const [mode, ...rest] = argv;
    const args = parseArgs(rest);
    // return 関数() は、その関数が返す Promise をそのまま返す。
    if (mode === 'approve') return approve();
    if (mode === 'render') return render(args);
    if (mode === 'publish' && args.report && args.pr && args.head) {
        return publishCaptured({ report: args.report, pr: args.pr, head: args.head, html: args.html });
    }
    throw new Error(USAGE);
}

// .catch は、失敗したとき、エラーを標準エラーに出して、失敗（終了コード 1）で終わる。
// process.argv.slice(2) は、node とこのファイル名を除いた引数。
run(process.argv.slice(2)).catch((error: unknown) => {
    // error は型が unknown。Error なら message、そうでなければ文字にして出す。exitCode = 1 は、終わるときの終了コードを失敗にする（直接 exit せず、出力を書き切ってから終わる）。
    process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
    process.exitCode = 1;
});
