// ゴールデン画像が落ちたときの絵（名前ごとのフォルダ: expected.png・actual.png・diff.png・problem.txt）を、1枚の HTML とサマリにまとめる。
// 読み込みの書き方（import、node:fs、import type）は、scripts/test-report/ と同じ。escapeXml は、< > & などを文字として読める形に替える部品（HTML にも使える）。
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { escapeXml } from '../test-report/junit.mts';

// 絵 1 枚。label は画面に出す名前、source は <img src> に入れる文字（絵そのものを文字にした data URI）。
export type Picture = { label: string; source: string };

// 落ちた見本 1 件。images は、有る絵だけ。
export type Failure = { name: string; problem: string; images: Picture[] };

// 絵のファイル名と、画面に出す名前。この順に並べる。
// [string, string][] は、文字 2 つの組（タプル）の並びの型。
const PICTURES: [string, string][] = [
    ['expected.png', '見本'],
    ['actual.png', '出力'],
    ['diff.png', '差分'],
];

// 失敗の説明が入っているファイルの名前。
const PROBLEM_FILE = 'problem.txt';

// 絵は小さい（32×32 ほど）ので、拡大しても粒が見えるように、補間しない（image-rendering: pixelated）。
const STYLE =
    'body{font:14px sans-serif;margin:1.5em}figure{display:inline-block;margin:0 1em 1em 0}figcaption{text-align:center}img{width:256px;height:auto;image-rendering:pixelated;border:1px solid #ccc;background:#fff}pre{white-space:pre-wrap}';

// フォルダが無い・空なら、落ちた見本は無い。名前順に読む。
export function readFailures(root: string): Failure[] {
    // 早めの return は、条件に合えばすぐ返して、あとを読ませない書き方。[] は空の並び。
    if (!existsSync(root)) return [];
    // withFileTypes: true は、名前だけでなく、フォルダかどうかも分かる形で返す。isDirectory() は、フォルダか。
    return readdirSync(root, { withFileTypes: true })
        .filter((entry) => entry.isDirectory())
        .map((entry) => entry.name)
        .sort()
        .map((name) => {
            const dir = join(root, name);
            // 条 ? A : B は、条件が真なら A、偽なら B。説明のファイルが無ければ、名前だけを説明にする。
            const problem = existsSync(join(dir, PROBLEM_FILE)) ? readFileSync(join(dir, PROBLEM_FILE), 'utf8') : name;
            // ([file, label]) は、組を 2 つの名前にほどいて受け取る書き方（分割代入）。([file]) は、1 番目だけ使う。
            // readFileSync(場所) は、文字にせず中身（バイト）のまま読む。.toString('base64') は、それを base64（英数字だけの文字）にする。data: で始まる文字は、絵を HTML の中に直接埋め込める。
            const images = PICTURES.filter(([file]) => existsSync(join(dir, file))).map(([file, label]) => ({
                label,
                source: `data:image/png;base64,${readFileSync(join(dir, file)).toString('base64')}`,
            }));
            // { name, problem, images } は、name: name のように、同じ名前の変数を使う略記。
            return { name, problem, images };
        });
}

// サマリ（Markdown）。説明は、1 行目だけを出す。split('\n')[0] ?? '' は、最初の行（無ければ空）。
export function renderGoldenMarkdown(failures: Failure[]): string {
    // バッククォートの中の \` は、` という文字そのもの（Markdown のコード）。
    const lines = failures.map((item) => `- \`${item.name}\`: ${item.problem.split('\n')[0] ?? ''}`);
    // [..., ...lines, ''] は、並びの途中に別の並びを展開して入れる。join('\n') で、行を改行でつなぐ。
    return [
        '## ゴールデン画像の差分',
        '',
        `見本と今の出力が合わなかった絵が ${failures.length} 件あります。見本・出力・差分の絵は、成果物 \`golden-report\` の \`index.html\` で見られます。`,
        '',
        ...lines,
        '',
    ].join('\n');
}

// 1枚の HTML。名前・説明・代わりの文字は、フォルダの名前や PR のコードが決めるので、escapeXml を通す。label と data URI は、このファイルが作る文字だけ。
export function renderGoldenHtml(failures: Failure[]): string {
    const sections = failures.map((item) => {
        // <figure> は、絵と説明の組。alt は、絵が出ないときの代わりの文字。
        const figures = item.images.map(
            (image) =>
                `<figure><img src="${image.source}" alt="${escapeXml(`${item.name} ${image.label}`)}"><figcaption>${image.label}</figcaption></figure>`,
        );
        return `<section><h2>${escapeXml(item.name)}</h2><pre>${escapeXml(item.problem)}</pre>${figures.join('')}</section>`;
    });
    return `<!doctype html><html lang="ja"><meta charset="utf-8"><title>ゴールデン画像の差分</title><style>${STYLE}</style><h1>ゴールデン画像の差分</h1>${sections.join('')}</html>\n`;
}

// 落ちた見本が無ければ、何も書かず空の文を返す（ジョブのサマリに何も足さない）。あれば index.html と summary.md を書き、サマリを返す。writeFileSync(場所, 文) は、文をファイルに書く。
export function buildGoldenReport(root: string): string {
    const failures = readFailures(root);
    if (failures.length === 0) return '';
    const summary = renderGoldenMarkdown(failures);

    writeFileSync(join(root, 'index.html'), renderGoldenHtml(failures));
    writeFileSync(join(root, 'summary.md'), summary);
    return summary;
}
