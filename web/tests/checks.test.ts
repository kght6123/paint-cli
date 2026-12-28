// 自作の検査（checks/）のテスト。どの検査も、わざと違反した木（一時フォルダ）で赤になり、直した木では緑になることを確かめる。
// symlinkSync(行き先, リンクの場所) は、シンボリックリンク（別のファイルを指す印）を作る。
import { symlinkSync } from 'node:fs';
import { join } from 'node:path';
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

    // 大文字が混じる拡張子も、正規表現の i（大文字小文字を区別しない）で見つかる。
    test.each(['a.JS', 'web/src/b.Jsx', 'tools/c.MJS', 'd.Cjs'])(
        '%s のように大文字が混じっていても、見つける',
        (path) => {
            expect(checkNoJs(makeTree({ [path]: 'x\n' }))).toHaveLength(1);
        },
    );

    test.each(['node_modules', 'target', 'dist', '.git'])('%s の中の JS は、数えない', (dir) => {
        expect(checkNoJs(makeTree({ [`${dir}/x/a.js`]: 'x\n', 'web/a.ts': 'x\n' }))).toEqual([]);
    });

    test.each(['web/dist/x/a.js', 'web/node_modules/x/a.js'])('web/ の直下の %s も、数えない', (path) => {
        expect(checkNoJs(makeTree({ [path]: 'x\n' }))).toEqual([]);
    });

    test.each(['web/src/dist/a.js', 'crates/target/a.js', 'web/src/components/atoms/dist/a.js'])(
        'ルートと web/ の直下ではない %s は、見る',
        (path) => {
            expect(checkNoJs(makeTree({ [path]: 'x\n' }))).toHaveLength(1);
        },
    );

    test('node_modules と .git は、どこにあっても見ない', () => {
        expect(checkNoJs(makeTree({ 'web/src/node_modules/a.js': 'x\n', 'crates/.git/b.js': 'x\n' }))).toEqual([]);
    });

    // リンクは、中身ではなく名前で見る。行き先が無くても、見つけられる。
    test('名前が JS のシンボリックリンクも、見つける', () => {
        const root = makeTree({ 'web/src/real.ts': 'x\n' });
        symlinkSync(join(root, 'web/src/real.ts'), join(root, 'web/src/link.js'));
        const found = checkNoJs(root);
        expect(found).toHaveLength(1);
        expect(found[0]).toContain('web/src/link.js');
    });
});

// toHaveLength(n) は、並びの長さが n か。toContain は、文や並びに、その値が入っているか。toEqual は、中身が等しいか。
describe('検査を黙らせるコメントは赤', () => {
    test.each(DISABLE_WORDS)('%s を含む行を、行番号つきで知らせる', (word) => {
        const found = checkNoSuppress(makeTree({ 'web/src/a.ts': `const a = 1;\n// ${word} no-console\n` }));
        expect(found).toHaveLength(1);
        expect(found[0]).toContain('web/src/a.ts:2');
    });

    test('壊れたシンボリックリンクの .ts があっても、止まらずに残りを見る', () => {
        const root = makeTree({ 'web/src/b.ts': `// ${DISABLE_WORDS[0]}\n` });
        symlinkSync(join(root, 'nothing.ts'), join(root, 'web/src/broken.ts'));
        expect(checkNoSuppress(root)).toHaveLength(1);
    });

    // 拡張子が大文字でも（.TS・.Tsx・.MTS）、正規表現の i で見つかる。
    test.each(['web/src/a.TS', 'web/src/b.Tsx', 'web/src/c.MTS'])(
        '%s のように大文字が混じっていても、見つける',
        (path) => {
            expect(checkNoSuppress(makeTree({ [path]: `// ${DISABLE_WORDS[0]}\n` }))).toHaveLength(1);
        },
    );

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

// 中身のあるストーリー（export default と、名前つきの export が 1 つ以上）の見本。
const STORY = "export default { title: 'Button' };\nexport const Primary = {};\n";

// `[...並び, 'x']` は、並びに足して新しい並びを作る。
const LAYERS = ['atoms', 'molecules', 'organisms', 'templates'].map((name) => `web/src/components/${name}`);

describe('部品にストーリーが無ければ赤', () => {
    test.each([...LAYERS, 'web/src/pages'])('%s の部品は、同じ名前の .stories.tsx が要る', (dir) => {
        const found = checkStories(makeTree({ [`${dir}/Button.tsx`]: 'x\n' }));
        expect(found).toHaveLength(1);
        expect(found[0]).toContain(`${dir}/Button.stories.tsx`);
    });

    test.each([...LAYERS, 'web/src/pages'])('%s は、ストーリーがあれば通る', (dir) => {
        const root = makeTree({ [`${dir}/Button.tsx`]: 'x\n', [`${dir}/Button.stories.tsx`]: STORY });
        expect(checkStories(root)).toEqual([]);
    });

    test('別の名前のストーリーでは足りない', () => {
        const root = makeTree({ [`${LAYERS[0]}/Button.tsx`]: 'x\n', [`${LAYERS[0]}/Other.stories.tsx`]: STORY });
        expect(checkStories(root)).toHaveLength(1);
    });

    test('ストーリー自身・テスト・hooks・段の外の tsx は、要らない', () => {
        const root = makeTree({
            [`${LAYERS[0]}/A.stories.tsx`]: STORY,
            [`${LAYERS[0]}/A.test.tsx`]: 'x\n',
            'web/src/hooks/useX.tsx': 'x\n',
            'web/src/main.tsx': 'x\n',
            'web/tests/violations/ok/components/atoms/C.tsx': 'x\n',
        });
        expect(checkStories(root)).toEqual([]);
    });

    test('部品のフォルダの中の tests/ という名前のフォルダも、ストーリーが要る', () => {
        const found = checkStories(makeTree({ [`${LAYERS[0]}/tests/Foo.tsx`]: 'x\n' }));
        expect(found).toHaveLength(1);
        expect(found[0]).toContain('tests/Foo.stories.tsx');
    });

    // 中身が足りないストーリーの見本。[名前, 中身] の組を、test.each で 1 件ずつ試す。
});

describe('ストーリーの中身が足りなければ赤', () => {
    // 数えるのは、名前つきの値の export（const・let・function・class）だけ。型の export・空の export・再 export は、数えない。
    test.each([
        ['型の export', 'export type Props = { a: string };\n'],
        ['interface の export', 'export interface Props {}\n'],
        ['空の export {}', 'export {};\n'],
        ['再 export（export * from）', "export * from './Other';\n"],
        ['名前を並べた再 export', "export { Primary } from './Other';\n"],
    ])('export default があっても、値の export が無く（%s）、赤', (_name, extra) => {
        const content = `export default { title: 'A' };\n${extra}`;
        const root = makeTree({ [`${LAYERS[0]}/Button.tsx`]: 'x\n', [`${LAYERS[0]}/Button.stories.tsx`]: content });
        expect(checkStories(root)).toHaveLength(1);
    });

    test.each([
        'export const A = {};',
        'export let A = 1;',
        'export function A() {}',
        'export async function A() {}',
        'export class A {}',
    ])('名前つきの export（%s）があれば通る', (line) => {
        const content = `export default { title: 'A' };\n${line}\n`;
        const root = makeTree({ [`${LAYERS[0]}/Button.tsx`]: 'x\n', [`${LAYERS[0]}/Button.stories.tsx`]: content });
        expect(checkStories(root)).toEqual([]);
    });

    // 部品が Button.Tsx でも、ストーリーの名前は Button.stories.tsx（小文字）で求める。
    test('部品の拡張子が大文字でも、ストーリーを求める', () => {
        const found = checkStories(makeTree({ [`${LAYERS[0]}/Button.Tsx`]: 'x\n' }));
        expect(found).toHaveLength(1);
        expect(found[0]).toContain('Button.stories.tsx');
    });

    test.each([
        ['空', ''],
        ['export default だけ', "export default { title: 'A' };\n"],
        ['名前つきの export だけ', 'export const Primary = {};\n'],
        ['コメントだけ', '// あとで書く\n'],
    ])('ストーリーの中身が%sなら、赤', (_name, content) => {
        const root = makeTree({ [`${LAYERS[0]}/Button.tsx`]: 'x\n', [`${LAYERS[0]}/Button.stories.tsx`]: content });
        const found = checkStories(root);
        expect(found).toHaveLength(1);
        expect(found[0]).toContain('中身');
    });
});
