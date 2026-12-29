// 部品の関数の中身の順番（フック → 計算した値 → イベントの関数 → JSX）と、`let x;` を見る、最小の自作チェック（ハーネス設計 §4）。
// 見るのは、順番の崩れと「return より後ろの文」だけ。「宣言」と「実行」の区別や、値の出どころは見ない（要判断）。
// `import ts from` は、typescript の「既定の部品」（コンパイラの API）を ts という名前で読み込む。これで TypeScript のコードを木（構文木）として読める。
import ts from 'typescript';
import { isUnderTests, listFiles, readText } from './files.mts';

const SOURCE = /^web\/(src|lint|checks|scripts)\/.+\.(ts|tsx|mts)$/;
// 段の名前。数が小さいほど先に書く。
// as const は、中身を変えない並び（読み取り専用）として扱い、各要素を「その文字そのもの」の型にする。
const RANKS = ['フック', '計算した値', 'イベントの関数'] as const;
// `^use([A-Z]|$)` は、use で始まり、次が大文字か、そこで終わる名前（use、useState、useReducer など）。
const HOOK_NAME = /^use([A-Z]|$)/;
// 部品を包む関数の名前（使えない書き方だが、書かれても順番は検査にかける）。
const WRAPPERS = new Set(['memo', 'forwardRef']);

// type は、型に名前を付ける。readonly は、中身を変えられない。ts.Statement[] は、文（Statement）の並び。
type Body = readonly ts.Statement[];

// 呼び出しの名前が use・useXxx か（React.use も含む）。
// `ts.Node | undefined` は「Node か undefined」（ユニオン型）。ts.isXxx(x) は型の見分け関数で、真のとき、その先では x を Xxx として使える（型ガード）。
function isHookCall(node: ts.Node | undefined): boolean {
    if (node === undefined || !ts.isCallExpression(node)) return false;
    // `React.use(...)` のように . でつないだ呼び出しは、右側の名前（name）を見る。
    const callee = ts.isPropertyAccessExpression(node.expression) ? node.expression.name : node.expression;
    return ts.isIdentifier(callee) && HOOK_NAME.test(callee.text);
}

// 文を、RANKS の番号に分ける。どれでもない文（if など）は undefined で、順番の対象にしない。
// 戻り値の `number | undefined` は、番号か、番号なし。早めの return で、見分けた順に抜ける。
function rankOf(statement: ts.Statement): number | undefined {
    if (ts.isFunctionDeclaration(statement)) return 2;
    if (ts.isExpressionStatement(statement)) return isHookCall(statement.expression) ? 0 : undefined;
    if (!ts.isVariableStatement(statement)) return undefined;
    // `const a = 1, b = useX();` のように、1 つの文に宣言が並ぶことがある。どれか 1 つでもフックなら、この文はフック。
    // some は、1 つでも条件に合うか。`a?.b` は、a が無い（undefined の）ときは、エラーにせず undefined を返す。
    const declarations = statement.declarationList.declarations;
    if (declarations.some((declaration) => isHookCall(declaration.initializer))) return 0;
    const init = declarations[0]?.initializer;
    return init !== undefined && (ts.isArrowFunction(init) || ts.isFunctionExpression(init)) ? 2 : 1;
}

// 関数の中身の文の並びから、違反の説明を返す。lineOf は、文の場所から行番号を作る関数。
// (node: ts.Node) => number は、引数に関数を受け取る型。ここでは、文の場所から行番号を作る関数を受け取る。
function orderProblems(body: Body, lineOf: (node: ts.Node) => number): string[] {
    // findIndex は、条件に合う最初の位置（0 から数える）を返す。無ければ -1。
    const returnAt = body.findIndex((statement) => ts.isReturnStatement(statement));
    // slice(n) は、n 番目から後ろを切り出す。
    const after = returnAt < 0 ? [] : body.slice(returnAt + 1);
    const problems = after.map((s) => `${lineOf(s)}: return の JSX より後ろに文があります`);
    // let は、あとで入れ直せる名前（const の逆）。いままでで一番大きい番号を覚えておく。
    let highest = 0;
    // slice(0, n) は、最初から n 個を切り出す（return より前の文だけ）。forEach は、1つずつ処理する（値は返さない）。
    body.slice(0, returnAt < 0 ? body.length : returnAt).forEach((statement) => {
        const rank = rankOf(statement);
        if (rank === undefined) return;
        if (rank < highest)
            // push は、並びの最後に足す。
            problems.push(
                `${lineOf(statement)}: ${RANKS[rank]}が${RANKS[highest]}より後ろにあります（順番は フック → 計算した値 → イベントの関数 → JSX）`,
            );
        // Math.max は、大きいほうを返す。
        highest = Math.max(highest, rank);
    });
    return problems;
}

// { name: 文; fn: Node または undefined } は、項目の名前と型を決めた型。
type Named = { name: string; fn: ts.Node | undefined };

// memo(...)・forwardRef(...)・React.memo(...) の、包んでいる中の関数を取り出す（包みの無い式は、そのまま返す）。
// 呼び出しの最初の引数（arguments[0]）が、また包みなら、もう一度同じことを繰り返す（memo(forwardRef(...)) のような二重の包み）。
function unwrap(node: ts.Node | undefined): ts.Node | undefined {
    if (node === undefined || !ts.isCallExpression(node)) return node;
    const callee = ts.isPropertyAccessExpression(node.expression) ? node.expression.name : node.expression;
    const wrapped = ts.isIdentifier(callee) && WRAPPERS.has(callee.text) ? node.arguments[0] : undefined;
    // wrapped が無ければ（包みではない呼び出しなら）、呼び出しそのもの。あれば、その中を再帰で読む。
    return wrapped === undefined ? node : unwrap(wrapped);
}

// 文が「function 名前() {}」「const 名前 = 関数」「export default 関数」なら、名前と関数を返す。
// `export default () => {}` や `export default function () {}` は名前が無いので、部品の名前に当たる名前として 'Default' を使う。
// `statement.name?.text ?? 'Default'` は、名前があればその文字、無ければ 'Default'。
function namedFunction(statement: ts.Statement): Named | undefined {
    if (ts.isFunctionDeclaration(statement)) return { name: statement.name?.text ?? 'Default', fn: statement };
    // ExportAssignment は、export default 式 の形。
    if (ts.isExportAssignment(statement)) return { name: 'Default', fn: unwrap(statement.expression) };
    if (!ts.isVariableStatement(statement)) return undefined;
    const declaration = statement.declarationList.declarations[0];
    const name = declaration !== undefined && ts.isIdentifier(declaration.name) ? declaration.name.text : '';
    return { name, fn: unwrap(declaration?.initializer) };
}

// 大文字で始まる名前の関数で、中に JSX がある部品の、本体の文の並び。
// `a !== undefined && (...)` は、undefined でないことを先に確かめてから、あとの条件を見る（左が偽なら右は見ない）。
function componentBody(statement: ts.Statement): Body | undefined {
    const named = namedFunction(statement);
    const fn = named?.fn;
    const isFunction =
        fn !== undefined && (ts.isFunctionDeclaration(fn) || ts.isArrowFunction(fn) || ts.isFunctionExpression(fn));
    if (!isFunction || !/^[A-Z]/.test(named?.name ?? '')) return undefined;
    if (fn.body === undefined || !ts.isBlock(fn.body)) return undefined;
    return hasJsx(fn.body) ? fn.body.statements : undefined;
}

// forEachChild は、子の要素を順に呼ぶ。関数が真を返したら、そこで止めてその値を返す。自分自身を渡すので、深い所の JSX も見つかる。
function hasJsx(node: ts.Node): boolean {
    return (
        ts.isJsxElement(node) ||
        ts.isJsxSelfClosingElement(node) ||
        ts.isJsxFragment(node) ||
        ts.forEachChild(node, hasJsx) === true
    );
}

// `let x;`（値を入れない let）を探す。for (let x of ...) は、書き方として値が無いので除く。
// found = [] は、引数の既定値（空の並び）。list.flags & ts.NodeFlags.Let は、ビット演算の「かつ」で、let で宣言した印（フラグ）が立っているかを見る。
function bareLets(node: ts.Node, found: ts.VariableDeclaration[] = []): ts.VariableDeclaration[] {
    const list = ts.isVariableDeclarationList(node) ? node : undefined;
    const inFor = list !== undefined && (ts.isForInStatement(list.parent) || ts.isForOfStatement(list.parent));
    if (list !== undefined && (list.flags & ts.NodeFlags.Let) !== 0 && !inFor) {
        // `push(...並び)` は、並びの中身を1つずつ足す。... は展開。
        found.push(...list.declarations.filter((declaration) => declaration.initializer === undefined));
    }
    // void 式 は、式の値を捨てる（戻り値を使わない印）。
    ts.forEachChild(node, (child) => void bareLets(child, found));
    return found;
}

// 1つのファイルの違反。.tsx だけ、部品の順番も見る。
// ts.createSourceFile は、文字のコードを構文木に読む。getLineAndCharacterOfPosition は、文字の位置から行と桁を出す（行は 0 から数える）。
function fileProblems(path: string, text: string): string[] {
    const kind = path.endsWith('.tsx') ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
    const source = ts.createSourceFile(path, text, ts.ScriptTarget.Latest, true, kind);
    // `(node: ts.Node) => 式` は、引数の型を書いたアロー関数。変数に入れて、あとで呼べる。
    const lineOf = (node: ts.Node) => source.getLineAndCharacterOfPosition(node.getStart(source)).line + 1;
    const lets = bareLets(source).map(
        (d) => `${lineOf(d)}: 値を入れずに名前だけ先に並べる書き方（let x;）は書けません`,
    );
    // 部品でない文は、空の並び（[]）にして、flatMap で消す。部品の本体は、1つの並びとして [body] に包み、つながって（平らにならず）1件になる。
    const bodies = source.statements.flatMap((statement) => {
        const body = componentBody(statement);
        return body === undefined ? [] : [body];
    });
    const order = path.endsWith('.tsx') ? bodies.flatMap((body) => orderProblems(body, lineOf)) : [];
    return [...lets, ...order].map((problem) => `${path}:${problem}`);
}

// `!/正規表現/.test(path)` は、正規表現を直接書いて呼ぶ形。ここでは、ストーリーとテストは見ない。
export function checkComponentOrder(root: string): string[] {
    return listFiles(root)
        .filter((path) => SOURCE.test(path) && !isUnderTests(path) && !/\.(stories|test)\.tsx$/.test(path))
        .flatMap((path) => fileProblems(path, readText(root, path)));
}
