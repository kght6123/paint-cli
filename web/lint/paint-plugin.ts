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

// export default は、このファイルが渡す部品。meta.name は、規則の名前の頭（paint/...）になる。
export default definePlugin({ meta: { name: 'paint' }, rules: { 'no-context-element': noContextElement } });
