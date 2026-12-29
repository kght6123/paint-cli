// 画面の差分の workflow（.github/workflows/ui-review*.yml）の中身のテスト。YAML を読み込む部品は足さず、行で読む。
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, test } from 'vitest';
import { WEB } from './tree.ts';

const WORKFLOWS = join(WEB, '..', '.github/workflows');
const FILES = ['ui-review.yml', 'ui-review-publish.yml', 'ui-review-approve.yml'];

function read(file: string): string {
    return readFileSync(join(WORKFLOWS, file), 'utf8');
}

// 「run:」の中身の行（1 行の run: と、| で始まる複数行）を集める。コメントの行は除く。
function runLines(text: string): string[] {
    const lines = text.split('\n');
    const found: string[] = [];
    let indent = -1;
    for (const line of lines) {
        const key = /^(\s*)(?:- )?run:\s*(.*)$/.exec(line);
        const own = line.length - line.trimStart().length;
        if (key) {
            indent = (key[1]?.length ?? 0) + (line.trimStart().startsWith('- ') ? 2 : 0);
            if (key[2] && key[2] !== '|') found.push(key[2]);
        } else if (indent >= 0 && line.trim() !== '' && own > indent) {
            if (!line.trim().startsWith('#')) found.push(line);
        } else if (line.trim() !== '') {
            indent = -1;
        }
    }
    return found;
}

// 手順（- で始まる塊）のうち、文字を含む 1 つを返す。
function stepWith(text: string, needle: string): string {
    const steps = text.split(/^ {6}- /m);
    return steps.find((step) => step.includes(needle)) ?? '';
}

describe('workflow の run: に、誰でも書ける値を直接入れない', () => {
    test.each(FILES)('%s の run: に ${{ }} が無い（値は env: 経由で読む）', (file) => {
        const runs = runLines(read(file));
        expect(runs.length).toBeGreaterThan(0);
        expect(runs.filter((line) => line.includes('${{'))).toEqual([]);
    });
});

describe('ui-review.yml は、base の先頭ではなく merge-base と比べる', () => {
    const text = read('ui-review.yml');

    test('merge-base を求める手順があり、求められなければ止まる（失敗を許さない）', () => {
        const step = stepWith(text, 'id: merge-base');
        expect(step).toContain('git merge-base "$BASE_TIP" HEAD');
        expect(step).toContain('exit 1');
        expect(step).toContain('$GITHUB_OUTPUT');
        expect(step).not.toContain('continue-on-error');
    });

    test('base の Storybook の取り出しと、report.json の base は、同じ merge-base を使う', () => {
        const worktree = stepWith(text, 'git worktree add "');
        const capture = stepWith(text, 'node web/scripts/ui-review/capture.mts');
        expect(worktree).toContain('BASE_SHA: ${{ steps.merge-base.outputs.sha }}');
        expect(capture).toContain('BASE_SHA: ${{ steps.merge-base.outputs.sha }}');
    });

    test('base の先頭の SHA は、merge-base を求める手順の env だけで使う', () => {
        const uses = text.split('\n').filter((line) => line.includes('github.event.pull_request.base.sha'));
        expect(
            uses.filter((line) => !line.includes('BASE_TIP: ')).filter((line) => !line.trim().startsWith('#')),
        ).toEqual([]);
    });

    test('merge-base を求めるために、履歴を全部取る（fetch-depth: 0）', () => {
        expect(text).toContain('fetch-depth: 0');
    });
});
