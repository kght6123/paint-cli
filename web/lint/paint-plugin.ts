// 自作の Oxlint ルール。ここで初めて、TypeScript で書いたルールを vp lint が読めることを確かめている。
// definePlugin は、ルールの束を作る関数。defineRule は、ルール 1 つを作る関数。
import { definePlugin, defineRule } from 'vite-plus/lint/plugins';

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
        return {
            // ImportExpression は、import('react') のような、関数のように呼ぶ import。
            ImportExpression(node) {
                // Literal は、'react' のような書いた文字そのもの。変数（import(x)）は、中身が分からないので見ない。
                const source = node.source;
                if (source.type !== 'Literal' || typeof source.value !== 'string') return;
                if (!options.modules.includes(source.value)) return;
                const message = `${source.value} は動的な読み込みでも使えません。名前を指定した import { ... } from で読み込んでください。`;
                context.report({ node, messageId: 'banned', data: { message } });
            },
            // CallExpression は、名前(...) の形の呼び出し。callee が呼ぶ側の名前。
            CallExpression(node) {
                if (node.callee.type !== 'Identifier' || node.callee.name !== 'require') return;
                const message = 'require は使えません。import で読み込んでください。';
                context.report({ node, messageId: 'banned', data: { message } });
            },
        };
    },
});

// export default は、このファイルが渡す部品。meta.name は、規則の名前の頭（paint/...）になる。
export default definePlugin({
    meta: { name: 'paint' },
    rules: { 'no-context-element': noContextElement, 'no-dynamic-import': noDynamicImport },
});
