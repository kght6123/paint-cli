// 自作の Oxlint ルール。ここで初めて、TypeScript で書いたルールを vp lint が読めることを確かめている。
// definePlugin は、ルールの束を作る関数。defineRule は、ルール 1 つを作る関数。
import { definePlugin, defineRule } from 'vite-plus/lint/plugins';
// ESTree は、JavaScript のコードを木にしたときの、ノードの型の集まり。node.type で種類を見分けると、その種類の項目が型で分かる。
import type { ESTree } from 'vite-plus/lint/plugins';

// <Context.Provider> と <Context.Consumer> を止める。名前がコンテキストごとに違うので、react/forbid-elements の名前の一覧では足りない。
const noContextElement = defineRule({
    // meta.messages は、エラー文の表。{{ name }} の所に、あとで名前が入る。
    meta: {
        messages: {
            banned: '<{{ name }}> は使えません。<Context value={...}> で値を渡し、読むときは use(Context) を使ってください。',
        },
    },
    // create は、ファイルを読み始めるときに呼ばれる。返す { } の「ノードの名前: 関数」で、見たい書き方を選ぶ。
    create(context) {
        return {
            // JSXOpeningElement は、<名前 ...> の開く側。JSX の部品（<Foo>）1つごとに呼ばれる。
            JSXOpeningElement(node) {
                const name = node.name;
                // JSXMemberExpression は、<A.B> のように . でつないだ名前。そうでなければ、何もせず戻る。
                if (name.type !== 'JSXMemberExpression') return;
                const member = name.property.name;
                // 「Provider でも Consumer でもない」なら戻る。!== は「等しくない」、&& は「かつ」。
                if (member !== 'Provider' && member !== 'Consumer') return;
                // report は、違反を知らせる。messageId は上の表の名前、data は {{ name }} に入れる文字。
                // getText(name) は、そのノードの元の文字（ThemeContext.Provider）を取り出す。
                context.report({ node, messageId: 'banned', data: { name: `${context.sourceCode.getText(name)}` } });
            },
        };
    },
});

// import('react') と require('...') を止める。no-restricted-imports は、importNames つきの path の動的な読み込みと、require を見ない。
// options は { modules: 止める読み込み先 }。ほかの動的な読み込み（段・API）は、no-restricted-imports が止める。
const noDynamicImport = defineRule({
    // schema は、規則が受け取る設定（options）の形。書かないと、設定を渡したときにエラーになる。
    meta: { messages: { banned: '{{ message }}' }, schema: [{ type: 'object' }] },
    create(context) {
        // context.options[0] は、vite.config の ['error', { ... }] の { ... }。?? は、無ければ右の値を使う。as は、型をこう見なす書き方。
        const options = (context.options[0] ?? { modules: [] }) as { modules: string[] };
        const requireMessage = 'require は使えません。import で読み込んでください。';
        return {
            // ImportExpression は、import('react') のような、関数のように呼ぶ import。
            ImportExpression(node) {
                const source = node.source;
                // 'react' と `react`（式の無いテンプレート文字）は読める。変数（import(x)）は、中身が分からないので見ない。
                // 条件 ? A : B をつないだ書き方。1つ目が文字そのもの、2つ目が式の無いテンプレート文字（quasis[0].value.cooked が中身）、どちらでもなければ undefined。
                const name =
                    source.type === 'Literal' && typeof source.value === 'string'
                        ? source.value
                        : source.type === 'TemplateLiteral' && source.expressions.length === 0
                          ? source.quasis[0].value.cooked
                          : undefined;
                if (name === undefined || name === null || !options.modules.includes(name)) return;
                const message = `${name} は動的な読み込みでも使えません。名前を指定した import { ... } from で読み込んでください。`;
                context.report({ node, messageId: 'banned', data: { message } });
            },
            // CallExpression は、名前(...) の形の呼び出し。callee が呼ぶ側。
            // require(...)、module.require(...)、createRequire(...)(...) の形を止める。
            CallExpression(node) {
                const callee = node.callee;
                const isRequire = callee.type === 'Identifier' && callee.name === 'require';
                const isModuleRequire =
                    callee.type === 'MemberExpression' &&
                    callee.property.type === 'Identifier' &&
                    callee.property.name === 'require';
                const isCreateRequire = callee.type === 'Identifier' && callee.name === 'createRequire';
                if (!isRequire && !isModuleRequire && !isCreateRequire) return;
                context.report({ node, messageId: 'banned', data: { message: requireMessage } });
            },
        };
    },
});

// window.fetch のような、global を通した API の呼び出しを止める。no-restricted-properties は、object が名前 1 つのときしか見ない。
// 先頭が window・globalThis・self・navigator・document のどれかで、途中が window・navigator・defaultView などだけの鎖を、global の鎖とみなす。
// options は { names: 止める名前 }。window['fetch'] と、const { fetch } = window の書き方も止める。
// new Set([...]) は、重複しない値の入れ物。.has(値) で、入っているかを調べる。
const GLOBAL_CHAIN = new Set(['window', 'globalThis', 'self', 'navigator', 'document', 'defaultView', 'top', 'parent']);

// 鎖の途中の名前。window.navigator なら navigator、window['fetch'] なら fetch。
// ?? '' は、undefined なら空の文字にする。再帰は、自分自身を呼んで鎖の先頭まで 1 つずつたどる。
function keyName(node: ESTree.Node): string | undefined {
    if (node.type === 'Identifier') return node.name;
    return node.type === 'Literal' && typeof node.value === 'string' ? node.value : undefined;
}

// ChainExpression は、window?.fetch の ?. を含む式の包み。中の式（expression）を見る。
function isGlobalChain(node: ESTree.Node): boolean {
    if (node.type === 'ChainExpression') return isGlobalChain(node.expression);
    if (node.type === 'Identifier') return GLOBAL_CHAIN.has(node.name);
    if (node.type !== 'MemberExpression') return false;
    return GLOBAL_CHAIN.has(keyName(node.property) ?? '') && isGlobalChain(node.object);
}

const noGlobalApi = defineRule({
    meta: { messages: { banned: '{{ message }}' }, schema: [{ type: 'object' }] },
    create(context) {
        const options = (context.options[0] ?? { names: [], message: '' }) as { names: string[]; message: string };
        // (引数) => 式 の関数を変数に入れる。違反の文を作って context.report で知らせる。
        const report = (node: ESTree.Node, text: string) =>
            context.report({
                node,
                messageId: 'banned',
                data: { message: `${text} は使えません。${options.message}` },
            });
        return {
            MemberExpression(node) {
                const name = keyName(node.property);
                if (name === undefined || !options.names.includes(name) || !isGlobalChain(node.object)) return;
                report(node, context.sourceCode.getText(node).replace(/\?\./g, '.'));
            },
            // const { fetch } = window; のように、分けて取り出す書き方。
            VariableDeclarator(node) {
                if (node.id.type !== 'ObjectPattern' || !node.init || !isGlobalChain(node.init)) return;
                for (const property of node.id.properties) {
                    const name = property.type === 'Property' ? keyName(property.key) : undefined;
                    if (name !== undefined && options.names.includes(name)) {
                        report(property, `${context.sourceCode.getText(node.init)} から ${name} を取り出す書き方`);
                    }
                }
            },
        };
    },
});

// export default は、このファイルが渡す部品。meta.name は、規則の名前の頭（paint/...）になる。
export default definePlugin({
    meta: { name: 'paint' },
    rules: {
        'no-context-element': noContextElement,
        'no-dynamic-import': noDynamicImport,
        'no-global-api': noGlobalApi,
    },
});
