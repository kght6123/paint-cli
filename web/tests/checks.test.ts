// 自作の検査（checks/）のテスト。どの検査も、わざと違反した木（一時フォルダ）で赤になり、直した木では緑になることを確かめる。
import { describe, expect, test } from 'vitest';
import { checkNoJs } from '../checks/no-js.mts';
import { checkNoSuppress } from '../checks/no-suppress.mts';
import { checkStories } from '../checks/stories.mts';
import { DISABLE_WORDS, makeTree } from './tree.ts';

// test.each([...])(名前, 関数) は、並びの要素ごとに、同じテストを1つずつ作る。名前の %s には、要素が入る。[`${dir}/x/a.js`] のように [式] を項目名にすると、値から名前を作れる。
describe('JS のファイルを見つけたら赤', () => {
    test.each(['a.js', 'web/src/b.jsx', 'tools/c.mjs', '.github/d.cjs'])('%s があると、見つけて知らせる', (path) => {
        const found = checkNoJs(makeTree({ [path]: 'x\n' }));
        expect(found).toHaveLength(1);
        expect(found[0]).toContain(path);
    });

    test.each(['node_modules', 'target', 'dist', '.git'])('%s の中の JS は、数えない', (dir) => {
        expect(checkNoJs(makeTree({ [`${dir}/x/a.js`]: 'x\n', 'web/a.ts': 'x\n' }))).toEqual([]);
    });
});

// toHaveLength(n) は、並びの長さが n か。toContain は、文や並びに、その値が入っているか。toEqual は、中身が等しいか。
describe('検査を黙らせるコメントは赤', () => {
    test.each(DISABLE_WORDS)('%s を含む行を、行番号つきで知らせる', (word) => {
        const found = checkNoSuppress(makeTree({ 'web/src/a.ts': `const a = 1;\n// ${word} no-console\n` }));
        expect(found).toHaveLength(1);
        expect(found[0]).toContain('web/src/a.ts:2');
    });

    test('tsx の中でも、/* */ のコメントでも見つける', () => {
        const root = makeTree({ 'web/src/a.tsx': `/* ${DISABLE_WORDS[0]} */\n` });
        expect(checkNoSuppress(root)).toHaveLength(1);
    });

    test('わざと違反したファイルの置き場（tests/violations）は見ない', () => {
        const root = makeTree({ 'web/tests/violations/react/a.ts': `// ${DISABLE_WORDS[2]}\n` });
        expect(checkNoSuppress(root)).toEqual([]);
    });

    test('書いていない木は通る', () => {
        expect(checkNoSuppress(makeTree({ 'web/src/a.ts': 'const a = 1;\n' }))).toEqual([]);
    });
});

describe('部品にストーリーが無ければ赤', () => {
    // `[...並び, 'x']` は、並びに足して新しい並びを作る。
    const LAYERS = ['atoms', 'molecules', 'organisms', 'templates'].map((name) => `web/src/components/${name}`);

    test.each([...LAYERS, 'web/src/pages'])('%s の部品は、同じ名前の .stories.tsx が要る', (dir) => {
        const found = checkStories(makeTree({ [`${dir}/Button.tsx`]: 'x\n' }));
        expect(found).toHaveLength(1);
        expect(found[0]).toContain(`${dir}/Button.stories.tsx`);
    });

    test.each([...LAYERS, 'web/src/pages'])('%s は、ストーリーがあれば通る', (dir) => {
        const root = makeTree({ [`${dir}/Button.tsx`]: 'x\n', [`${dir}/Button.stories.tsx`]: 'x\n' });
        expect(checkStories(root)).toEqual([]);
    });

    test('別の名前のストーリーでは足りない', () => {
        const root = makeTree({ [`${LAYERS[0]}/Button.tsx`]: 'x\n', [`${LAYERS[0]}/Other.stories.tsx`]: 'x\n' });
        expect(checkStories(root)).toHaveLength(1);
    });

    test('ストーリー自身・テスト・tests/・hooks・段の外の tsx は、要らない', () => {
        const root = makeTree({
            [`${LAYERS[0]}/A.stories.tsx`]: 'x\n',
            [`${LAYERS[0]}/A.test.tsx`]: 'x\n',
            [`${LAYERS[0]}/tests/B.tsx`]: 'x\n',
            'web/src/hooks/useX.tsx': 'x\n',
            'web/src/main.tsx': 'x\n',
            'web/tests/violations/ok/components/atoms/C.tsx': 'x\n',
        });
        expect(checkStories(root)).toEqual([]);
    });
});
