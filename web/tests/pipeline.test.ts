// 自作の検査の入口（checks/run.mts）と、check.sh・CI への組み込みのテスト。
import { spawnSync } from 'node:child_process';
import { copyFileSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, test } from 'vitest';
import { DISABLE_WORDS, WEB, makeTree, runChecks } from './tree.ts';

const REPO = join(WEB, '..');
const STORY_MISSING = { 'web/src/components/atoms/Button.tsx': 'x\n' };

describe('checks/run.mts は、違反があれば終了コード 1', () => {
    test.each([
        ['JS のファイル', { 'a.js': 'x\n' }],
        ['検査を黙らせるコメント', { 'web/src/a.ts': `// ${DISABLE_WORDS[2]}\n` }],
        ['ストーリーの無い部品', STORY_MISSING],
        [
            '順番の崩れた部品',
            {
                'web/src/a.tsx':
                    'export function A() {\n    const b = 1;\n    const c = useX();\n    return <p>{b}{c}</p>;\n}\n',
            },
        ],
    ])('%s があると赤で、見つけた場所を標準エラーに出す', (_name, files) => {
        const run = runChecks(makeTree(files));
        expect(run.status).toBe(1);
        expect(run.stderr).toContain('違反');
    });

    test('違反が無ければ緑', () => {
        expect(runChecks(makeTree({ 'web/src/a.ts': 'export const a = 1;\n' })).status).toBe(0);
    });

    test('このリポジトリ自身は、今の状態で緑', () => {
        const run = runChecks();
        expect(run.stderr).toBe('');
        expect(run.status).toBe(0);
    });
});

describe('web/check.sh は、Node の準備が無ければ飛ばさず失敗', () => {
    // check.sh を、node_modules の無い一時フォルダにコピーして動かす。env で CI の有無などを変える。
    function runScript(args: string[], env: Record<string, string>) {
        const root = makeTree({ 'web/placeholder.txt': 'x\n' });
        copyFileSync(join(WEB, 'check.sh'), join(root, 'web/check.sh'));
        const run = spawnSync('bash', ['web/check.sh', ...args], {
            cwd: root,
            encoding: 'utf8',
            env: { PATH: process.env.PATH ?? '', ...env },
        });
        return { status: run.status, stderr: run.stderr };
    }

    test.each([[{}], [{ CI: 'true' }]])('node_modules が無いと、npm ci の案内を出して失敗（%o）', (env) => {
        const run = runScript(['lint'], env);
        expect(run.status).toBe(1);
        expect(run.stderr).toContain('npm ci');
    });

    test('PAINT_LINT_VIOLATIONS が付いていると失敗', () => {
        const run = runScript(['lint'], { PAINT_LINT_VIOLATIONS: '1' });
        expect(run.status).toBe(1);
        expect(run.stderr).toContain('PAINT_LINT_VIOLATIONS');
    });

    test('知らない段の名前は失敗', () => {
        const run = runScript(['unknown'], {});
        expect(run.status).toBe(1);
        expect(run.stderr).toContain('使い方');
    });
});

describe('check.sh と CI の組み込み', () => {
    const script = readFileSync(join(REPO, 'check.sh'), 'utf8');
    const stages = [...script.matchAll(/^step "(.*)"$/gm)].map((match) => match[1] ?? '');

    test('順番は 書式 → 静的解析 → 自作チェック → ユニット で、web の段が入っている', () => {
        const heads = stages.map((stage) => stage.slice(0, stage.indexOf('（')));
        expect(heads).toEqual([
            '書式',
            '書式',
            '静的解析',
            '静的解析',
            '自作チェック',
            '自作チェック',
            'ユニットテスト',
            'ユニットテスト',
        ]);
        expect(stages.filter((stage) => stage.includes('web'))).toHaveLength(4);
    });

    test('PAINT_LINT_VIOLATIONS は、check.sh にも CI にも書かない', () => {
        const ci = readFileSync(join(REPO, '.github/workflows/ci.yml'), 'utf8');
        expect(`${script}${ci}`).not.toMatch(/PAINT_LINT_VIOLATIONS=|PAINT_LINT_VIOLATIONS:/);
    });

    test('CI は、check.sh の前に Node を入れて npm ci を流す', () => {
        const ci = readFileSync(join(REPO, '.github/workflows/ci.yml'), 'utf8');
        const lines = ci.split('\n');
        const order = [/uses: actions\/setup-node@/, /run: npm ci/, /run: \.\/check\.sh$/].map((pattern) =>
            lines.findIndex((line) => pattern.test(line.trim().replace(/^- /, ''))),
        );
        expect(order.every((at) => at >= 0)).toBe(true);
        expect(order).toEqual([...order].sort((a, b) => a - b));
    });
});
