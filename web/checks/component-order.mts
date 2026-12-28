// 部品の関数の中身の順番（フック → 計算した値 → イベントの関数 → JSX）と、`let x;` を見る、最小の自作チェック（ハーネス設計 §4）。
// 見るのは、順番の崩れと「return より後ろの文」だけ。「宣言」と「実行」の区別や、値の出どころは見ない（要判断）。
import ts from 'typescript';
import { isUnderTests, listFiles, readText } from './files.mts';

const SOURCE = /^web\/(src|lint|checks)\/.+\.(ts|tsx|mts)$/;
// 段の名前。数が小さいほど先に書く。
const RANKS = ['フック', '計算した値', 'イベントの関数'] as const;
const HOOK_NAME = /^use([A-Z]|$)/;

type Body = readonly ts.Statement[];

// 呼び出しの名前が use・useXxx か（React.use も含む）。
function isHookCall(node: ts.Node | undefined): boolean {
    if (node === undefined || !ts.isCallExpression(node)) return false;
    const callee = ts.isPropertyAccessExpression(node.expression) ? node.expression.name : node.expression;
    return ts.isIdentifier(callee) && HOOK_NAME.test(callee.text);
}

// 文を、RANKS の番号に分ける。どれでもない文（if など）は undefined で、順番の対象にしない。
function rankOf(statement: ts.Statement): number | undefined {
    if (ts.isFunctionDeclaration(statement)) return 2;
    if (ts.isExpressionStatement(statement)) return isHookCall(statement.expression) ? 0 : undefined;
    if (!ts.isVariableStatement(statement)) return undefined;
    const init = statement.declarationList.declarations[0]?.initializer;
    if (isHookCall(init)) return 0;
    return init !== undefined && (ts.isArrowFunction(init) || ts.isFunctionExpression(init)) ? 2 : 1;
}

// 関数の中身の文の並びから、違反の説明を返す。start は、行番号を作るための場所の計算。
function orderProblems(body: Body, lineOf: (node: ts.Node) => number): string[] {
    const returnAt = body.findIndex((statement) => ts.isReturnStatement(statement));
    const after = returnAt < 0 ? [] : body.slice(returnAt + 1);
    const problems = after.map((s) => `${lineOf(s)}: return の JSX より後ろに文があります`);
    let highest = 0;
    body.slice(0, returnAt < 0 ? body.length : returnAt).forEach((statement) => {
        const rank = rankOf(statement);
        if (rank === undefined) return;
        if (rank < highest)
            problems.push(
                `${lineOf(statement)}: ${RANKS[rank]}が${RANKS[highest]}より後ろにあります（順番は フック → 計算した値 → イベントの関数 → JSX）`,
            );
        highest = Math.max(highest, rank);
    });
    return problems;
}

type Named = { name: string; fn: ts.Node | undefined };

// 文が「function 名前() {}」か「const 名前 = 関数」なら、名前と関数を返す。
function namedFunction(statement: ts.Statement): Named | undefined {
    if (ts.isFunctionDeclaration(statement)) return { name: statement.name?.text ?? '', fn: statement };
    if (!ts.isVariableStatement(statement)) return undefined;
    const declaration = statement.declarationList.declarations[0];
    const name = declaration !== undefined && ts.isIdentifier(declaration.name) ? declaration.name.text : '';
    return { name, fn: declaration?.initializer };
}

// 大文字で始まる名前の関数で、中に JSX がある部品の、本体の文の並び。
function componentBody(statement: ts.Statement): Body | undefined {
    const named = namedFunction(statement);
    const fn = named?.fn;
    const isFunction =
        fn !== undefined && (ts.isFunctionDeclaration(fn) || ts.isArrowFunction(fn) || ts.isFunctionExpression(fn));
    if (!isFunction || !/^[A-Z]/.test(named?.name ?? '')) return undefined;
    if (fn.body === undefined || !ts.isBlock(fn.body)) return undefined;
    return hasJsx(fn.body) ? fn.body.statements : undefined;
}

function hasJsx(node: ts.Node): boolean {
    return (
        ts.isJsxElement(node) ||
        ts.isJsxSelfClosingElement(node) ||
        ts.isJsxFragment(node) ||
        ts.forEachChild(node, hasJsx) === true
    );
}

// `let x;`（値を入れない let）を探す。for (let x of ...) は、書き方として値が無いので除く。
function bareLets(node: ts.Node, found: ts.VariableDeclaration[] = []): ts.VariableDeclaration[] {
    const list = ts.isVariableDeclarationList(node) ? node : undefined;
    const inFor = list !== undefined && (ts.isForInStatement(list.parent) || ts.isForOfStatement(list.parent));
    if (list !== undefined && (list.flags & ts.NodeFlags.Let) !== 0 && !inFor) {
        found.push(...list.declarations.filter((declaration) => declaration.initializer === undefined));
    }
    ts.forEachChild(node, (child) => void bareLets(child, found));
    return found;
}

// 1つのファイルの違反。.tsx だけ、部品の順番も見る。
function fileProblems(path: string, text: string): string[] {
    const kind = path.endsWith('.tsx') ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
    const source = ts.createSourceFile(path, text, ts.ScriptTarget.Latest, true, kind);
    const lineOf = (node: ts.Node) => source.getLineAndCharacterOfPosition(node.getStart(source)).line + 1;
    const lets = bareLets(source).map(
        (d) => `${lineOf(d)}: 値を入れずに名前だけ先に並べる書き方（let x;）は書けません`,
    );
    const bodies = source.statements.flatMap((statement) => {
        const body = componentBody(statement);
        return body === undefined ? [] : [body];
    });
    const order = path.endsWith('.tsx') ? bodies.flatMap((body) => orderProblems(body, lineOf)) : [];
    return [...lets, ...order].map((problem) => `${path}:${problem}`);
}

export function checkComponentOrder(root: string): string[] {
    return listFiles(root)
        .filter((path) => SOURCE.test(path) && !isUnderTests(path) && !/\.(stories|test)\.tsx$/.test(path))
        .flatMap((path) => fileProblems(path, readText(root, path)));
}
