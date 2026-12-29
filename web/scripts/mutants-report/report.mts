// cargo-mutants の結果（mutants.out の missed.txt・caught.txt・timeout.txt・unviable.txt）を、ジョブのサマリ（Markdown）にまとめる。
// 載せるだけ。失敗にはしない（終了コードは呼ぶ側が決める）。
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

// 変異 1 つ。file は変えたファイル（読めなければ空）、line は行（読めなければ null）、text は変異の中身。
export type Mutant = { file: string; line: number | null; text: string };

// 区分ごとの変異。missed は生き残った（テストが落ちなかった）もの、caught はテストが捕まえたもの、unviable はコンパイルできなかったもの。
export type Outcomes = { missed: Mutant[]; caught: Mutant[]; timeout: Mutant[]; unviable: Mutant[] };

// 表に出す生き残りの上限。サマリには大きさの上限があるので、超えた分は数だけ書く。
const MAX_ROWS = 50;

// 「場所:行:列: 中身」の行の形。
const LINE_PATTERN = /^(.+?):(\d+):\d+: (.*)$/;

// 終了コードごとの説明。0 は件数で変わるので、ここには入れない。
const STATUS_TEXT: Record<string, string> = {
    skip: 'Rust のファイルの変更が無いので、流していません。',
    '2': '生き残った変異があります（変えた行を壊しても、テストが落ちませんでした）。',
    '3': 'テストが時間切れになった変異があります（無限ループになったか、時間が足りません）。',
    '4': '変異を入れる前のテストが失敗したので、変異は試していません。',
};

// 1 行を変異にする。形が違う行は、場所なしで丸ごと中身にする。
function parseLine(line: string): Mutant {
    const found = LINE_PATTERN.exec(line);
    if (!found) return { file: '', line: null, text: line.trim() };
    return { file: found[1] ?? '', line: Number(found[2]), text: found[3] ?? '' };
}

// txt の中身を変異の並びにする。空の行は捨てる。
export function parseMutants(text: string): Mutant[] {
    return text
        .split('\n')
        .filter((line) => line.trim() !== '')
        .map(parseLine);
}

// フォルダに txt が無い区分は、0 件にする。
function readKind(dir: string, name: string): Mutant[] {
    const path = join(dir, `${name}.txt`);
    return existsSync(path) ? parseMutants(readFileSync(path, 'utf8')) : [];
}

// フォルダが無ければ null（結果なし）。
export function readOutcomes(dir: string): Outcomes | null {
    if (!existsSync(dir)) return null;
    return {
        missed: readKind(dir, 'missed'),
        caught: readKind(dir, 'caught'),
        timeout: readKind(dir, 'timeout'),
        unviable: readKind(dir, 'unviable'),
    };
}

// 変異の中身は PR のコードの名前から作られるので、表と HTML として読まれる記号を替える。
function escapeCell(text: string): string {
    return text
        .replaceAll('&', '&amp;')
        .replaceAll('<', '&lt;')
        .replaceAll('>', '&gt;')
        .replaceAll('|', '\\|')
        .replaceAll('`', "'");
}

// 終了コードの説明。0 は、試せた変異の数で変える。
function statusText(outcomes: Outcomes | null, status: string): string {
    if (status === '0' && outcomes) {
        const tried = outcomes.missed.length + outcomes.caught.length + outcomes.timeout.length;
        return tried === 0
            ? '変異の対象になる行が 0 件でした（変えた行に変異を入れられる所が無いか、どれもコンパイルできませんでした）。'
            : '全ての変異をテストが捕まえました。';
    }
    const known = STATUS_TEXT[status];
    if (known) return known;
    return /^\d+$/.test(status)
        ? `実行できませんでした（終了コード ${status}）。`
        : '途中で止まりました（時間切れなど）。ここまでの結果を載せます。';
}

// 件数の表。
function countTable(outcomes: Outcomes): string[] {
    return [
        '| 区分 | 件数 |',
        '| --- | --- |',
        `| 生き残った | ${outcomes.missed.length} |`,
        `| 捕まえた | ${outcomes.caught.length} |`,
        `| 時間切れ | ${outcomes.timeout.length} |`,
        `| コンパイルできない | ${outcomes.unviable.length} |`,
        '',
    ];
}

// 生き残った変異の表。上限を超えた分は、数だけ書く。
function missedTable(missed: Mutant[]): string[] {
    if (missed.length === 0) return [];
    const rows = missed.slice(0, MAX_ROWS).map((item) => {
        const place = item.line === null ? '-' : `${item.file}:${item.line}`;
        return `| \`${escapeCell(place)}\` | ${escapeCell(item.text)} |`;
    });
    const rest = missed.length - MAX_ROWS;
    return [
        '### 生き残った変異',
        '',
        '| 場所 | 変異 |',
        '| --- | --- |',
        ...rows,
        '',
        ...(rest > 0 ? [`ほか ${rest} 件（全部は成果物 \`mutants-out\` の \`missed.txt\`）。`, ''] : []),
    ];
}

// サマリ（Markdown）を作る。outcomes が null のときは、件数の表を出さない。
export function renderMutantsMarkdown(outcomes: Outcomes | null, status: string): string {
    return [
        '## 変異テスト（変えた行だけ）',
        '',
        'cargo-mutants で、この PR で変えた行をわざと壊し、テストが落ちるかを見ました。結果を載せるだけで、失敗にはしません。',
        '',
        statusText(outcomes, status),
        '',
        ...(outcomes ? [...countTable(outcomes), ...missedTable(outcomes.missed)] : []),
    ].join('\n');
}

// フォルダと終了コードから、サマリを作る。
export function buildMutantsReport(dir: string, status: string): string {
    return renderMutantsMarkdown(readOutcomes(dir), status);
}
