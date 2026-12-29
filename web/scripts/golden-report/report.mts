// ゴールデン画像が落ちたときの絵（名前ごとのフォルダ: expected.png・actual.png・diff.png・problem.txt）を、1枚の HTML とサマリにまとめる。
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { escapeXml } from '../test-report/junit.mts';

export type Picture = { label: string; source: string };

export type Failure = { name: string; problem: string; images: Picture[] };

// 絵のファイル名と、画面に出す名前。この順に並べる。
const PICTURES: [string, string][] = [
    ['expected.png', '見本'],
    ['actual.png', '出力'],
    ['diff.png', '差分'],
];

const PROBLEM_FILE = 'problem.txt';

// 絵は小さい（32×32 ほど）ので、拡大しても粒が見えるように、補間しない（pixelated）。
const STYLE =
    'body{font:14px sans-serif;margin:1.5em}figure{display:inline-block;margin:0 1em 1em 0}figcaption{text-align:center}img{width:256px;height:auto;image-rendering:pixelated;border:1px solid #ccc;background:#fff}pre{white-space:pre-wrap}';

// フォルダが無い・空なら、落ちた見本は無い。名前順に読む。
export function readFailures(root: string): Failure[] {
    if (!existsSync(root)) return [];
    return readdirSync(root, { withFileTypes: true })
        .filter((entry) => entry.isDirectory())
        .map((entry) => entry.name)
        .sort()
        .map((name) => {
            const dir = join(root, name);
            const problem = existsSync(join(dir, PROBLEM_FILE)) ? readFileSync(join(dir, PROBLEM_FILE), 'utf8') : name;
            const images = PICTURES.filter(([file]) => existsSync(join(dir, file))).map(([file, label]) => ({
                label,
                source: `data:image/png;base64,${readFileSync(join(dir, file)).toString('base64')}`,
            }));
            return { name, problem, images };
        });
}

export function renderGoldenMarkdown(failures: Failure[]): string {
    const lines = failures.map((item) => `- \`${item.name}\`: ${item.problem.split('\n')[0] ?? ''}`);
    return [
        '## ゴールデン画像の差分',
        '',
        `見本と今の出力が合わなかった絵が ${failures.length} 件あります。見本・出力・差分の絵は、成果物 \`golden-report\` の \`index.html\` で見られます。`,
        '',
        ...lines,
        '',
    ].join('\n');
}

export function renderGoldenHtml(failures: Failure[]): string {
    const sections = failures.map((item) => {
        const figures = item.images.map(
            (image) =>
                `<figure><img src="${image.source}" alt="${escapeXml(`${item.name} ${image.label}`)}"><figcaption>${image.label}</figcaption></figure>`,
        );
        return `<section><h2>${escapeXml(item.name)}</h2><pre>${escapeXml(item.problem)}</pre>${figures.join('')}</section>`;
    });
    return `<!doctype html><html lang="ja"><meta charset="utf-8"><title>ゴールデン画像の差分</title><style>${STYLE}</style><h1>ゴールデン画像の差分</h1>${sections.join('')}</html>\n`;
}

// 落ちた見本が無ければ、何も書かず空の文を返す。あれば index.html と summary.md を書き、サマリを返す。
export function buildGoldenReport(root: string): string {
    const failures = readFailures(root);
    if (failures.length === 0) return '';
    const summary = renderGoldenMarkdown(failures);

    writeFileSync(join(root, 'index.html'), renderGoldenHtml(failures));
    writeFileSync(join(root, 'summary.md'), summary);
    return summary;
}
