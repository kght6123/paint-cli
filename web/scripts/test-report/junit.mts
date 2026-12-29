// テスト結果1件の形と、cargo test の文字出力・JUnit の XML を読み書きする部品。
// .mts は、ES モジュール（import / export を使う）の TypeScript ファイル。Node 24 が型の部分を消して、そのまま動かす。
// export は、ほかのファイルが読み込めるようにする。type 名前 = 型 は、型に名前を付ける。
// 'a' | 'b' | 'c' は、並べた3つの文字のどれか、という型（ユニオン型。| は「または」）。
export type Status = 'passed' | 'failed' | 'skipped';

// { 名前: 型; ... } は、決まった項目を持つ値の形。suite は組（実行の単位）の名前、name はテストの名前、seconds は秒、message は失敗の説明。
export type TestCase = { suite: string; name: string; status: Status; seconds: number; message: string };

// const は、あとで入れ直さない名前。String.fromCharCode(27) は、文字コード 27 の文字（ESC。色の記号の頭）を作る。
// 正規表現に ESC を直接書くと lint（no-control-regex）が止めるので、文字にして組み立てる。
const ESC = String.fromCharCode(27);
// new RegExp(文字, 'g') は、文字から正規表現を作る。'g' は、全部の合った所を対象にする印。`...${ESC}...` は、値を埋め込んだ文字（テンプレート文字列）。\\[ は、文字の中の \[（[ という文字）。
// [0-9;]* は、数字か ; が 0 個以上。色の記号は ESC[32m のような形。
const ANSI = new RegExp(`${ESC}\\[[0-9;]*m`, 'g');
// /.../ は正規表現。^ は行の頭、$ は行の終わり、\s は空白、* は 0 回以上、.* は何でも続く、\( \) は ( ) という文字そのもの。
// (?:...) は、まとめるだけで取り出さない括り、? は「あってもなくてもよい」。(...) は、合った所を取り出す括り（取り出した順に 1、2 番）。
// [^/]+? は、/ 以外の文字が 1 個以上（短く合わせる）。[0-9a-f]{16} は、16 進の 1 文字が 16 個（ビルドの識別子）。cargo の「Running ... (target/debug/deps/名前-識別子)」から、名前を取る。
const RUNNING = /^\s*Running .*\((?:.*\/)?([^/]+?)-[0-9a-f]{16}\)\s*$/;
// \S+ は、空白でない文字が続く所。「Doc-tests クレート名」から名前を取る。
const DOC_TESTS = /^\s*Doc-tests (\S+)/;
// (ok|FAILED|ignored.*) は、3つのどれか。「test 名前 ... ok」のような、テスト1つの結果の行。
const RESULT = /^test (.+) \.\.\. (ok|FAILED|ignored.*)$/;
// 失敗したテストの説明の見出し（---- 名前 stdout ----）。
const FAILURE_HEAD = /^---- (.+) stdout ----$/;
// 名前="値" の組を全部拾う（XML の属性）。\w は英数字と _。
const ATTRIBUTE = /(\w+)="([^"]*)"/g;
// <testcase ...>...</testcase> か <testcase .../> を拾う。[\s\S]*? は、改行も含めて何でも、短く合わせる。\b は単語の切れ目、\/ は / という文字。
const TESTCASE = /<testcase\b([^>]*?)(?:\/>|>([\s\S]*?)<\/testcase>)/g;
// Record<文, 文> は、「名前: 値」の表の型。XML の記号の読み替えの表。
const ENTITIES: Record<string, string> = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&quot;': '"', '&apos;': "'" };

// (text: string): string は、引数の型と、戻り値の型。replace(正規表現, 文) は、合った所を置き換える（文が空なら消す）。
export function stripAnsi(text: string): string {
    return text.replace(ANSI, '');
}

// XML の中で意味を持つ記号を、文字として読める形（&amp; など）に替える。replaceAll は、合った所を全部置き換える。& を最初に替えないと、あとで足した & まで替わる。
export function escapeXml(text: string): string {
    return text
        .replaceAll('&', '&amp;')
        .replaceAll('<', '&lt;')
        .replaceAll('>', '&gt;')
        .replaceAll('"', '&quot;')
        .replaceAll("'", '&apos;');
}

// 上の逆。replace の 2 つ目に関数を渡すと、合った所ごとに呼ばれて、返した文に置き換わる。(?:amp|lt|gt|quot|apos) は、5つのどれか。
// ENTITIES[entity] は表から値を引く（無ければ undefined）。a ?? b は、a が無い（null か undefined）とき b を使う。
function unescapeXml(text: string): string {
    return text.replace(/&(?:amp|lt|gt|quot|apos);/g, (entity) => ENTITIES[entity] ?? entity);
}

// cargo の結果の言葉（ok・FAILED・ignored...）を、Status に直す。早めの return は、条件に合えばすぐ返して、あとを読ませない書き方。
function statusOf(word: string): Status {
    if (word === 'ok') return 'passed';
    return word === 'FAILED' ? 'failed' : 'skipped';
}

// cargo test の出力を、テスト1件ずつの並びにする。失敗の説明は、「---- 名前 stdout ----」の次の行から、次の見出しか failures: の前まで。
export function parseCargo(raw: string): TestCase[] {
    // TestCase[] は、TestCase の並び（配列）の型。[] は空の並び。
    const cases: TestCase[] = [];
    // Map<キー, 値> は、「キー → 値」の表。new Map() は空の表を作る。
    const details = new Map<string, string[]>();
    // let は、あとで値を入れ替える名前。組の名前は、「Running」の行が出るたびに替わる。
    let suite = 'cargo';
    // string[] | null は、文字の並びか、null（何も無い）。いま失敗の説明を集めている並びを指す。
    let current: string[] | null = null;

    // for (const 名前 of 並び) は、並びの値を 1 つずつ取り出して繰り返す。split('\n') は、改行で区切って行の並びにする。
    for (const line of stripAnsi(raw).split('\n')) {
        // 正規表現.exec(文) は、合えば取り出した所の並び（合わなければ null）。running[1] が、1 番目の ( ) の中身。
        const running = RUNNING.exec(line);
        const doc = DOC_TESTS.exec(line);
        const result = RESULT.exec(line);
        const head = FAILURE_HEAD.exec(line);
        // if (値) は、null でなければ（合ったとき）中を動かす。running[1] は、型の上では無いかもしれない（string | undefined）ので、?? で代わりの値を決める。
        if (running) suite = running[1] ?? suite;
        if (doc) suite = `${doc[1] ?? 'cargo'} (doc)`;
        // push は、並びの末尾に足す。{ suite, ... } のように、項目の名前と同じ名前の変数だけを書くと、suite: suite と同じ意味になる（略記）。
        if (result)
            cases.push({ suite, name: result[1] ?? '', status: statusOf(result[2] ?? ''), seconds: 0, message: '' });
        if (head) {
            current = [];
            // set(キー, 値) は、表に足す。\u0000 は、文字コード 0 の文字（組の名前とテスト名の区切り。ふつうの名前に出てこない）。
            details.set(`${suite}\u0000${head[1] ?? ''}`, current);
        } else if (current && /^(failures:|test result:)/.test(line)) {
            // 説明の終わり。正規表現.test(文) は、合うかどうか（true か false）。
            current = null;
        } else if (current) {
            current.push(line);
        }
    }
    // map は、並びの 1 つずつを別の値に変える。{ ...item, message: ... } は、item の項目を全部コピーして、message だけ替えた新しい値（... は展開）。
    // get(キー) は表から引く（無ければ undefined）。join('\n') は、並びを改行でつなぐ。trim() は、前後の空白を消す。
    return cases.map((item) => ({
        ...item,
        message: (details.get(`${item.suite}\u0000${item.name}`) ?? []).join('\n').trim(),
    }));
}

// 「test result: ok. 3 passed; 0 failed; 1 ignored; ...」の行から、成功・失敗・飛ばしの数を取り出す。
const SUMMARY = /^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored;/;

// cargo の出力が最後まで読めたかを確かめる。問題が無ければ null、あれば理由の文を返す。
// 「test result:」の行（実行ごとに 1 つ）が無い出力は、途中で切れたか、ビルドで落ちたもの。行の数（成功 + 失敗 + 飛ばし）と、数えた件数が合わないのは、読み落としがあるもの。
export function cargoProblem(raw: string, cases: TestCase[]): string | null {
    // map の中の ?? '0' は、取り出せなかったとき 0 として数える。flatMap は、合わない行（null）を飛ばして、数の並びにならす。
    const totals = stripAnsi(raw)
        .split('\n')
        .flatMap((line) => {
            const found = SUMMARY.exec(line);
            return found ? [Number(found[1] ?? 0) + Number(found[2] ?? 0) + Number(found[3] ?? 0)] : [];
        });
    if (totals.length === 0)
        return '「test result:」の行がありません（途中で切れたか、ビルドで落ちた可能性があります）';
    // reduce は、並びの値を順に足し込んで 1 つにする。0 は足し込みの最初の値。
    const expected = totals.reduce((sum, count) => sum + count, 0);
    if (expected === cases.length) return null;
    return `「test result:」の合計は ${expected} 件ですが、読み取れたテストは ${cases.length} 件です`;
}

// 組ごとに <testsuite> を作り、1件ずつ <testcase> を書く。失敗は <failure>、飛ばしは <skipped/>。
export function toJunit(cases: TestCase[]): string {
    // new Set(並び) は、重複を取り除いた集まり。[...集まり] は、並びに戻す（出てきた順）。
    const suites = [...new Set(cases.map((item) => item.suite))];
    const body = suites.map((suite) => {
        // filter は、条件が真のものだけを残す。
        const items = cases.filter((item) => item.suite === suite);
        const lines = items.map((item) => {
            const open = `<testcase classname="${escapeXml(item.suite)}" name="${escapeXml(item.name)}" time="${item.seconds}">`;
            if (item.status === 'failed') return `${open}<failure message="${escapeXml(item.message)}"/></testcase>`;
            return `${open}${item.status === 'skipped' ? '<skipped/>' : ''}</testcase>`;
        });
        return `<testsuite name="${escapeXml(suite)}" tests="${items.length}">\n${lines.join('\n')}\n</testsuite>`;
    });
    return `<?xml version="1.0" encoding="UTF-8"?>\n<testsuites>\n${body.join('\n')}\n</testsuites>\n`;
}

// XML の属性（名前="値"）を、表にして返す。
function attributesOf(text: string): Record<string, string> {
    const found: Record<string, string> = {};
    // matchAll(正規表現) は、合った所を 1 つずつ返す。[, key, value] は、並びの 0 番目を使わず（, だけ置く）、1・2 番目を key と value にほどく書き方（分割代入）。
    for (const [, key, value] of text.matchAll(ATTRIBUTE)) {
        // found[名前] = 値 は、表に値を入れる。
        found[key ?? ''] = unescapeXml(value ?? '');
    }
    return found;
}

// JUnit の XML を読む。<failure> か <error> があれば失敗、<skipped があれば飛ばし。説明は message 属性、無ければ中の文字。
export function parseJunit(xml: string): TestCase[] {
    // [...xml.matchAll(...)] は、合った所を全部並びにする。
    return [...xml.matchAll(TESTCASE)].map((match) => {
        const attributes = attributesOf(match[1] ?? '');
        const inner = match[2] ?? '';
        const failure = /<(?:failure|error)\b([^>]*?)(?:\/>|>([\s\S]*?)<\/(?:failure|error)>)/.exec(inner);
        // a?.b は、a が無ければエラーにせず undefined を返す書き方（オプショナルチェーン）。
        const reason = failure ? (attributesOf(failure[1] ?? '').message ?? '') : '';
        const detail = unescapeXml((failure?.[2] ?? '').trim());
        // 条 ? A : B は、条件が真なら A、偽なら B。続けて書くと、順に確かめる。
        const status: Status = failure ? 'failed' : /<skipped\b/.test(inner) ? 'skipped' : 'passed';
        return {
            suite: attributes.classname ?? '',
            name: attributes.name ?? '',
            status,
            // Number(文) は、文を数にする。
            seconds: Number(attributes.time ?? 0),
            // filter((part) => part !== '') は、空でないものだけ残す。
            message: [reason, detail].filter((part) => part !== '').join('\n'),
        };
    });
}
