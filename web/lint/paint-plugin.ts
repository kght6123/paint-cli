import { definePlugin, defineRule } from 'vite-plus/lint/plugins';

// <Context.Provider> と <Context.Consumer> を止める。名前がコンテキストごとに違うので、react/forbid-elements の名前の一覧では足りない。
const noContextElement = defineRule({
    meta: {
        messages: {
            banned: '<{{ name }}> は使えません。<Context value={...}> で値を渡し、読むときは use(Context) を使ってください。',
        },
    },
    create(context) {
        return {
            JSXOpeningElement(node) {
                const name = node.name;
                if (name.type !== 'JSXMemberExpression') return;
                const member = name.property.name;
                if (member !== 'Provider' && member !== 'Consumer') return;
                context.report({ node, messageId: 'banned', data: { name: `${context.sourceCode.getText(name)}` } });
            },
        };
    },
});

export default definePlugin({ meta: { name: 'paint' }, rules: { 'no-context-element': noContextElement } });
