// 承認チェックリストのコマンド 2 つ。publish（撮影のあとに PR のワークフローから呼ぶ）と approve（コメントのチェックが変わったときに呼ぶ）。
// pr-ui-review スキルの checklist.mjs の後半を、型を付けて .mts にしたもの。
// ここでも playwright を取り込まない。approve は npm ci をしない環境で動くため（Node.js 付属の部品と fetch だけ）。

// node:fs/promises は、ファイルの読み書きの Promise 版（await で待てる）。appendFile は、ファイルの終わりに書き足す。
import { appendFile, readFile, writeFile } from 'node:fs/promises';
// dirname は、ファイルの場所から、入っているフォルダの場所を取り出す。
import { dirname } from 'node:path';
import { buildChecklist, parseChecklist, summarize } from './checklist.mts';
import {
    ApiError,
    findChecklistComment,
    getPermission,
    getPull,
    MARKER,
    publishArtifact,
    repo,
    setStatus,
    upsertComment,
} from './github.mts';
import { renderHtml } from './render-html.mts';
import { parseTarget, validateCapture } from './validate.mts';
// import type は、型だけを読み込む（実行するときは消える）。
import type { Report } from './report.mts';

// publish に渡す引数。report は report.json の場所、pr は PR の番号（文字）、head は head の SHA、html は HTML の控えを書く場所（省いてよい）。
// html?: string の ? は、あってもなくてもよい項目。
export type PublishArgs = { report: string; pr: string; head: string; html?: string };

// ログに 1 行出す。console.log は使わない決まりなので、標準出力に改行つきで書く。
// : void は、値を返さない関数の型。
function log(text: string): void {
    process.stdout.write(`${text}\n`);
}

// Artifact を載せる。プレビュー機能なので、失敗してもジョブは落とさず警告だけ出す。
// Promise<void> は、「あとで終わる（値は無い）約束」。async の関数は、必ず Promise を返す。
async function publishOrWarn(pr: number, head: string, html: string): Promise<void> {
    // try { ... } catch (e) { ... } は「中でエラーが起きたら catch に飛ぶ」書き方。
    try {
        await publishArtifact({ pr, name: 'UI Diff', type: 'embedded_html', sha: head, body: html });
        // Buffer.byteLength は文字のバイト数。/ 1024 で KB にし、toFixed(0) で小数点を消す。
        log(`Artifact「UI Diff」を公開しました（${(Buffer.byteLength(html) / 1024).toFixed(0)} KB）`);
    } catch (e) {
        // catch の e は型が unknown。ApiError なら状態コードと本文、そうでなければ message を使う。
        // 値 instanceof 型 は、その class から作られた値かどうか。真のとき、中の項目（status と text）が型の上でも使える（型の絞り込み）。
        const detail = e instanceof ApiError ? `status=${e.status} body=${e.text}` : String(e);
        const msg = `Artifact の公開に失敗しました: ${detail}`;
        // ::warning:: で始めると、GitHub の画面に警告として出る。
        log(`::warning::${msg}`);
        // GITHUB_STEP_SUMMARY は、ジョブの「Summary」画面に出す文章を書き足すファイルの場所。あるときだけ書く。
        const summary = process.env.GITHUB_STEP_SUMMARY;
        if (summary) {
            await appendFile(
                summary,
                `\n### ⚠ UI Diff の Artifact を公開できませんでした\n\n${msg}\n\nチェックリストと状態表示は更新済みです。差分は upload-artifact の控え（report.html）で確認できます。\n`,
            );
        }
    }
}

// publish: 撮影のあとに PR のワークフローから呼ぶ。コメント → HTML → Artifact → 状態表示 の順に行う。
// report は、検査（validateCapture）を通した値だけを渡す（ファイルを読み直さない）。args.report は、report.json の場所で、HTML が画像を読むフォルダを決めるのにだけ使う。
export async function publish(report: Report, args: PublishArgs): Promise<void> {
    const pr = Number(args.pr);
    const artifactsUrl = `https://github.com/${repo()}/pull/${pr}/artifacts`;

    // 前のコメントを探して、チェックを引き継いだ新しい本文を作る。
    const previous = await findChecklistComment(pr);
    const body = buildChecklist({
        stories: report.stories,
        headSha: args.head,
        previousBody: previous?.body,
        artifactsUrl,
        errors: report.errors,
    });
    const comment = await upsertComment(pr, body, previous);
    log(`チェックリストを更新しました: ${comment.html_url}`);

    // コメントの URL が決まってから HTML を作る（HTML の中にリンクを入れるため）。args.html があれば保存する（upload-artifact の控え用）。
    const html = await renderHtml({ report, reportPath: args.report, pr, commentUrl: comment.html_url });
    if (args.html) await writeFile(args.html, html);
    await publishOrWarn(pr, args.head, html);

    // 状態表示は、新しいコメントのチェック状況から決める。
    const { state, description } = summarize(parseChecklist(body).items);
    await setStatus(args.head, state, description, artifactsUrl);
    log(`UI Review: ${state}（${description}）`);
}

// publishCaptured: 書き込みの権限を持つ公開のジョブの入口。成果物（撮影結果）は信用できないデータなので、公開の前に、次の順で確かめる。
// 1. PR の番号と head の SHA の形。2. head が PR の今の head か（古い実行は、何も書かない）。3. 撮影結果の検査（通らなければ、状態「UI Review」を失敗にして止める）。
export async function publishCaptured(args: PublishArgs): Promise<void> {
    const target = parseTarget(args.pr, args.head);
    const pull = await getPull(target.pr);
    if (pull.head.sha !== target.head) {
        return log(`撮影した head（${target.head}）が PR の今の head（${pull.head.sha}）と違うため、何もしません`);
    }
    // dirname(args.report) は、report.json が入っているフォルダ（images/ もここにある）。検査を通した値だけを、publish に渡す。
    await publish(await validateOrFail(dirname(args.report), target.head), args);
}

// 撮影結果を検査して、通った値（写し直した Report）を返す。通らなければ、状態「UI Review」を失敗にして、例外のまま止める。
async function validateOrFail(dir: string, head: string): Promise<Report> {
    try {
        return await validateCapture(dir);
    } catch (error) {
        await setStatus(head, 'failure', '撮影結果を検査できませんでした（Actions のログを見てください）');
        throw error instanceof Error ? error : new Error(String(error));
    }
}

// GITHUB_EVENT_PATH のファイルにある、issue_comment のイベントのうち、使う項目だけの型。
// issue?: { ... } は、あってもなくてもよい項目。pull_request?: unknown は、あるかどうかだけを見るので、中身の型は決めない（unknown）。
type CommentEvent = {
    issue?: { number: number; pull_request?: unknown };
    comment?: { body?: string | null; user?: { login: string } | null };
    sender?: { login: string };
};

// approve: コメントのチェックボックスが編集されたときに、issue_comment のワークフローから呼ぶ。
export async function approve(): Promise<void> {
    // GITHUB_EVENT_PATH は、起きたイベントの中身（JSON）が置かれたファイルの場所。
    const eventPath = process.env.GITHUB_EVENT_PATH;
    if (!eventPath) throw new Error('GITHUB_EVENT_PATH が設定されていません');
    // { issue, comment, sender } = ... は、オブジェクトから、同じ名前の項目を取り出して変数にする書き方（分割代入）。as CommentEvent は「この型として扱う」という約束で、実行時には確かめない。
    const { issue, comment, sender } = JSON.parse(await readFile(eventPath, 'utf8')) as CommentEvent;
    // 条件をひとつずつ確かめ、合わなければログを出して何もせず終わる（return）。
    // return log(...) は、log が返す値（なし）をそのまま返して、関数を抜ける書き方。?. は、無ければエラーにせず undefined。
    if (!issue?.pull_request) return log('PR のコメントではないので何もしません');
    if (comment?.user?.login !== 'github-actions[bot]') return log('ボットのコメントではないので何もしません');
    if (!(comment.body ?? '').includes(MARKER)) return log('チェックリストのコメントではないので何もしません');
    if (!sender) return log('チェックを入れた人が分からないので何もしません');

    // チェックを入れた人が、書き込み以上の権限を持つか確かめる。
    const perm = await getPermission(sender.login);
    if (!['admin', 'maintain', 'write'].includes(perm)) {
        return log(`${sender.login} の権限が ${perm} のため、承認として扱いません`);
    }

    const parsed = parseChecklist(comment.body);
    const pull = await getPull(issue.number);
    // コメントが古い head 用なら（新しい push の撮影待ちなど）、状態は変えない。
    if (pull.head.sha !== parsed.headSha) {
        return log(`コメントの head（${parsed.headSha}）が PR の今の head（${pull.head.sha}）と違うため、何もしません`);
    }
    const { state, description } = summarize(parsed.items);
    await setStatus(pull.head.sha, state, description, `${pull.html_url}/artifacts`);
    log(`UI Review: ${state}（${description}）`);
}
