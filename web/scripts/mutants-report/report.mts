// cargo-mutants の結果（mutants.out の missed.txt・caught.txt・timeout.txt・unviable.txt）を、ジョブのサマリ（Markdown）にまとめる。
// 載せるだけ。失敗にはしない（終了コードは呼ぶ側が決める）。
// node:fs と node:path は、Node に付いてくる部品（ファイルの読み書きと、場所のつなぎ）。{ } で名前を指定して読み込む（golden-report と同じ書き方）。
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

// type は、値の形に付ける名前（型）。export を付けると、ほかのファイル（テスト）が読み込める。
// 変異 1 つ。file は変えたファイル（読めなければ空）、line は行（読めなければ null）、text は変異の中身。
// number | null は「数か null のどちらか」を表す型（ユニオン型。| は「または」）。
export type Mutant = { file: string; line: number | null; text: string };

// 区分ごとの変異。missed は生き残った（テストが落ちなかった）もの、caught はテストが捕まえたもの、unviable はコンパイルできなかったもの。
// Mutant[] は「Mutant の並び」の型。
export type Outcomes = { missed: Mutant[]; caught: Mutant[]; timeout: Mutant[]; unviable: Mutant[] };

// const は、あとで入れ直せない名前（定数）。表に出す生き残りの上限。サマリには大きさの上限があるので、超えた分は数だけ書く。
const MAX_ROWS = 50;

// /.../ は正規表現（文字の形の書き方）。^ は行の頭、$ は行の終わり。(.+?) は「1 文字以上、なるべく短く」を取り出す。(\d+) は数字の並びを取り出す。
// 「場所:行:列: 中身」の行の形。1 つ目が場所、2 つ目が行、3 つ目（列）は使わないので ( ) で囲まない。
const LINE_PATTERN = /^(.+?):(\d+):\d+: (.*)$/;

// Record<string, string> は「文字をキーにして、文字を値に持つ表」の型。
// 終了コードごとの説明。0 は件数で変わるので、ここには入れない。キーの '2' は、数字に見えるが文字（表のキーは文字）。
const STATUS_TEXT: Record<string, string> = {
    skip: 'Rust のファイルの変更が無いので、流していません。',
    '2': '生き残った変異があります（変えた行を壊しても、テストが落ちませんでした）。',
    '3': 'テストが時間切れになった変異があります（無限ループになったか、時間が足りません）。',
    '4': '変異を入れる前のテストが失敗したので、変異は試していません。',
};

// 1 行を変異にする。形が違う行は、場所なしで丸ごと中身にする。
// function 名(引数: 型): 戻り値の型 { } は、関数の宣言。
function parseLine(line: string): Mutant {
    // 正規表現.exec(文) は、合えば「全体・1 つ目・2 つ目…」の並び、合わなければ null を返す。
    const found = LINE_PATTERN.exec(line);
    // !値 は、値が null のとき真。条件に合えば、すぐ return で返して、あとを読ませない（早めの return）。trim() は、前後の空白を取る。
    if (!found) return { file: '', line: null, text: line.trim() };
    // found[1] は、1 つ目の ( ) に合った文字。無いかもしれない型なので、?? '' で「無ければ空の文字」にする。Number(文) は、文を数にする。
    return { file: found[1] ?? '', line: Number(found[2]), text: found[3] ?? '' };
}

// export function は、ほかのファイルが読み込める関数。txt の中身を変異の並びにする。空の行は捨てる。
export function parseMutants(text: string): Mutant[] {
    // split('\n') は、改行で区切って並びにする。filter(条件) は、条件に合うものだけ残す。(line) => 式 は、アロー関数（引数 line を受けて、右の値を返す）。
    // map(parseLine) は、並びの 1 つずつに parseLine を当てて、新しい並びを作る。
    return text
        .split('\n')
        .filter((line) => line.trim() !== '')
        .map(parseLine);
}

// フォルダに txt が無い区分は、0 件にする。
function readKind(dir: string, name: string): Mutant[] {
    // join は、場所をつなぐ。`...${name}...` は、テンプレート文字列（${ } の中の値を文に入れる）。
    const path = join(dir, `${name}.txt`);
    // 条 ? A : B は、条件が真なら A、偽なら B。existsSync は、あるかどうか。readFileSync(場所, 'utf8') は、ファイルを文字として読む。
    return existsSync(path) ? parseMutants(readFileSync(path, 'utf8')) : [];
}

// フォルダが無ければ null（結果なし）。戻り値の型 Outcomes | null は「Outcomes か null」。
export function readOutcomes(dir: string): Outcomes | null {
    if (!existsSync(dir)) return null;
    // { missed: ..., caught: ... } は、名前: 値 を並べたオブジェクト。
    return {
        missed: readKind(dir, 'missed'),
        caught: readKind(dir, 'caught'),
        timeout: readKind(dir, 'timeout'),
        unviable: readKind(dir, 'unviable'),
    };
}

// 変異の中身は PR のコードの名前から作られるので、表と HTML として読まれる記号を替える。
function escapeCell(text: string): string {
    // replaceAll(A, B) は、文の中の A を全部 B にする。.replaceAll を続けて書くと、上から順に替わる（& を最初に替えるのは、あとで作る &lt; などの & を二重に替えないため）。
    // '\\|' は、\ と | の 2 文字（\ を書くには \\ と 2 つ重ねる）。Markdown の表では、\| が、区切りでない | になる。
    // "'" は、' 1 文字を、" で囲んで書いた形。バッククォート（コードの印）を ' に替えて、コードの囲みを壊されないようにする。
    return text
        .replaceAll('&', '&amp;')
        .replaceAll('<', '&lt;')
        .replaceAll('>', '&gt;')
        .replaceAll('|', '\\|')
        .replaceAll('`', "'");
}

// 終了コードの説明。0 は、試せた変異の数で変える。
function statusText(outcomes: Outcomes | null, status: string): string {
    // &&（かつ）は、左が偽ならそこで止まる。outcomes が null でないときだけ、中を読める。
    if (status === '0' && outcomes) {
        // .length は、並びの長さ（件数）。
        const tried = outcomes.missed.length + outcomes.caught.length + outcomes.timeout.length;
        return tried === 0
            ? '変異の対象になる行が 0 件でした（変えた行に変異を入れられる所が無いか、どれもコンパイルできませんでした）。'
            : '全ての変異をテストが捕まえました。';
    }
    // 表[キー] は、キーの値を取り出す（無ければ undefined）。undefined は、真偽では偽として扱われる。
    const known = STATUS_TEXT[status];
    if (known) return known;
    // /^\d+$/.test(文) は、文が全部数字なら true。数字なら、知らない終了コード（1・5・6・70 など）。
    return /^\d+$/.test(status)
        ? `実行できませんでした（終了コード ${status}）。`
        : '途中で止まりました（時間切れなど）。ここまでの結果を載せます。';
}

// 件数の表（Markdown の行の並び）。| は列の区切り、--- の行は見出しの下の線。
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
    // slice(0, 50) は、先頭から 50 個までを取り出す（元の並びは変えない）。
    const rows = missed.slice(0, MAX_ROWS).map((item) => {
        // バッククォートで囲んだ文は、Markdown ではコードの印。場所が分からない行は - にする。
        const place = item.line === null ? '-' : `${item.file}:${item.line}`;
        return `| \`${escapeCell(place)}\` | ${escapeCell(item.text)} |`;
    });
    const rest = missed.length - MAX_ROWS;
    // [..., ...別の並び] は、並びの途中に別の並びを展開して入れる（スプレッド構文）。条件が偽なら、空の並び [] を展開して、何も足さない。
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
    // join('\n') で、行の並びを改行でつないで 1 つの文にする。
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

// フォルダと終了コードから、サマリを作る。readOutcomes が null（フォルダなし）でも、そのまま渡せる。
export function buildMutantsReport(dir: string, status: string): string {
    return renderMutantsMarkdown(readOutcomes(dir), status);
}
