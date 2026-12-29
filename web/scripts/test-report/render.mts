// テスト結果を、Markdown（ジョブのサマリ用）と、スクリプトを持たない1枚の HTML（Artifacts 用）にまとめる部品。
// import { 名前 } from '場所' は、ほかのファイルの部品を読み込む。./ で始まる場所は、このファイルからの相対で、.mts の拡張子まで書く。
import { escapeXml } from './junit.mts';
// import type は、型だけを読み込む書き方。実行するときは消える（型を値と取り違えない印）。
import type { TestCase } from './junit.mts';

// 表の題名と、その中のテストの並び。
// problem は、結果を読めなかったときの理由（あってもなくてもよい項目）。
export type Group = { title: string; cases: TestCase[]; problem?: string };

// 成功・失敗・飛ばしの数。export の無い type は、このファイルの中だけで使える。
type Counts = { passed: number; failed: number; skipped: number };

// 失敗の説明の長さの上限。サマリは 1MiB までなので、長い説明は切る。
const MESSAGE_LIMIT = 600;
// サマリに出す失敗の数の上限。
const FAILED_LIMIT = 50;

// 状態ごとの数を数える。filter(...).length は、条件に合うものの数。(item) => 式 は、引数を受け取って式の値を返す関数（アロー関数）。=== は、型も値も等しいか。
function count(cases: TestCase[]): Counts {
    return {
        passed: cases.filter((item) => item.status === 'passed').length,
        failed: cases.filter((item) => item.status === 'failed').length,
        skipped: cases.filter((item) => item.status === 'skipped').length,
    };
}

// 長い文は、上限で切って … を付ける。slice(0, n) は、先頭の n 文字。
function cut(text: string): string {
    return text.length > MESSAGE_LIMIT ? `${text.slice(0, MESSAGE_LIMIT)}…` : text;
}

// 表の中の | と改行は、そのままだと表が崩れるので替える。'\\|' は、\ と | の 2 文字（\\ が \ 1 文字を表す）。
function cell(text: string): string {
    return text.replaceAll('|', '\\|').replaceAll('\n', ' ');
}

// 文の中でいちばん長い ` の並びの長さ。match(/`+/g) は、` が続く所を全部取り出す。
function longestRun(text: string): number {
    return Math.max(0, ...(text.match(/`+/g) ?? []).map((run) => run.length));
}

// 文を囲む ` の並び。中の ` の並びより 1 つ長くして、囲みが途中で閉じないようにする（最低 min 個）。repeat(n) は、n 回くり返した文。
function ticks(text: string, min: number): string {
    return '`'.repeat(Math.max(min, longestRun(text) + 1));
}

// 1 行の中のコード（`...`）にする。中身が ` で始まる・終わるときは、空白を足す（Markdown の決まり）。
function inlineCode(text: string): string {
    const mark = ticks(text, 1);
    const pad = text.startsWith('`') || text.endsWith('`') ? ' ' : '';
    return `${mark}${pad}${text}${pad}${mark}`;
}

// Markdown にする。戻り値の1つの文が、そのままジョブのサマリに足せる。
export function renderMarkdown(groups: Group[]): string {
    // map は、並びの 1 つずつを別の値（ここでは表の 1 行）に変える。${ } は、テンプレート文字列に値を入れる。
    const rows = groups.map((group) => {
        const total = count(group.cases);
        return `| ${group.title} | ${total.passed} | ${total.failed} | ${total.skipped} |`;
    });
    // flatMap は、map したあとで、中の並びを 1 つの並びにならす。{ group: ..., item } の item は、item: item の略記。
    const failed = groups.flatMap((group) =>
        group.cases.filter((item) => item.status === 'failed').map((item) => ({ group: group.title, item })),
    );
    // [a, b, ...rows] は、並びの途中に、別の並び rows の中身を展開して入れる。
    const lines = ['## テスト結果', '', '| 種類 | 成功 | 失敗 | 飛ばし |', '| --- | ---: | ---: | ---: |', ...rows];
    // 読めなかった種類は、成功の数が 0 に見えて安心させないよう、理由つきで書く。
    groups.forEach((group) => {
        if (group.problem) lines.push('', `⚠ ${group.title}: 結果を読めませんでした。${inlineCode(group.problem)}`);
    });
    if (failed.length > 0) {
        lines.push('', `### 失敗したテスト（${failed.length} 件）`, '');
        // ({ group, item }) => は、引数のオブジェクトを、項目の名前でほどいて受け取る書き方（分割代入）。
        // 説明は、中に ``` があっても閉じないよう、それより長い ` の並びの枠で囲む。replaceAll で、説明の改行ごとに字下げを足し、リストの中に収める。
        failed.slice(0, FAILED_LIMIT).forEach(({ group, item }) => {
            const message = cut(item.message);
            const fence = ticks(message, 3);
            lines.push(
                `- ${group}: ${inlineCode(cell(item.name))}`,
                '',
                `  ${fence}`,
                `  ${message.replaceAll('\n', '\n  ')}`,
                `  ${fence}`,
            );
        });
    }
    return `${lines.join('\n')}\n`;
}

// HTML の見た目（1行の CSS）。外の読み込みも、スクリプトも使わない。
const STYLE =
    'body{font:14px sans-serif;margin:1.5em}table{border-collapse:collapse}td,th{border:1px solid #ccc;padding:2px 8px}.failed{background:#fdd}.skipped{background:#eee}pre{white-space:pre-wrap}';

// HTML にする。題名・名前・説明は、人や PR のコードが決める文字なので、必ず escapeXml（< > & を文字にする）を通す。
export function renderHtml(groups: Group[]): string {
    const summary = groups.map((group) => {
        const total = count(group.cases);
        return `<tr><td>${escapeXml(group.title)}</td><td>${total.passed}</td><td>${total.failed}</td><td>${total.skipped}</td></tr>`;
    });
    // 失敗がある種類は、<details open>（開いた状態）にする。some は、1つでも条件に合えば true。
    const details = groups.map((group) => {
        const rows = group.cases.map(
            (item) =>
                `<tr class="${item.status}"><td>${escapeXml(item.suite)}</td><td>${escapeXml(item.name)}</td><td>${item.status}</td><td><pre>${escapeXml(cut(item.message))}</pre></td></tr>`,
        );
        const open = group.cases.some((item) => item.status === 'failed') || group.problem ? ' open' : '';
        const problem = group.problem
            ? `<p class="failed">結果を読めませんでした: ${escapeXml(group.problem)}</p>`
            : '';
        return `<details${open}><summary>${escapeXml(group.title)}（${group.cases.length} 件）</summary>${problem}<table>${rows.join('')}</table></details>`;
    });
    return `<!doctype html><html lang="ja"><meta charset="utf-8"><title>テスト結果</title><style>${STYLE}</style><h1>テスト結果</h1><table><tr><th>種類</th><th>成功</th><th>失敗</th><th>飛ばし</th></tr>${summary.join('')}</table>${details.join('')}</html>\n`;
}
