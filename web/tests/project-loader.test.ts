import { describe, expect, test } from 'vitest';
import { createProjectLoader } from '../src/hooks/projectLoader.ts';
import type { ProjectInfo } from '../src/hooks/viewer.ts';

function project(revision: number): ProjectInfo {
    return { width: 4, height: 3, project_revision: revision, checkpoints: [] };
}

// 呼ばれた回数を数える、偽の取得。取得のたびに、決めた版の答えを順に返す。
function fakeFetch(revisions: number[]) {
    const log = { calls: 0 };
    const fetchProject = async () => {
        const revision = revisions[log.calls] ?? 0;
        log.calls += 1;

        return project(revision);
    };

    return { fetchProject, log };
}

describe('createProjectLoader（版ごとにプロジェクトを読み込む）', () => {
    test('同じ版は 1 回しか読み込まず、同じ Promise を返す', async () => {
        const { fetchProject, log } = fakeFetch([3]);
        const loader = createProjectLoader(fetchProject);

        const first = loader.load(3);

        expect(loader.load(3)).toBe(first);
        expect(await first).toEqual({ kind: 'ok', project: project(3) });
        expect(log.calls).toBe(1);
    });

    test('版が変わると、読み直す', async () => {
        const { fetchProject, log } = fakeFetch([3, 4]);
        const loader = createProjectLoader(fetchProject);

        await loader.load(3);
        const next = await loader.load(4);

        expect(next).toEqual({ kind: 'ok', project: project(4) });
        expect(log.calls).toBe(2);
    });

    test('版が分からない最初の読み込みの結果は、その版の答えとして覚える', async () => {
        const { fetchProject, log } = fakeFetch([5]);
        const loader = createProjectLoader(fetchProject);

        await loader.load(undefined);
        const again = await loader.load(5);

        expect(again).toEqual({ kind: 'ok', project: project(5) });
        expect(log.calls).toBe(1);
    });

    test('読み込みに失敗しても投げず、error の結果にする（同じ版では読み直さない）', async () => {
        const log = { calls: 0 };
        const loader = createProjectLoader(async () => {
            log.calls += 1;
            throw new Error('書き込み中です');
        });

        const result = await loader.load(1);
        await loader.load(1);

        expect(result).toEqual({ kind: 'error', message: '書き込み中です' });
        expect(log.calls).toBe(1);
    });

    test('古い版の答えは、20 件を超えたら捨てる', async () => {
        const { fetchProject, log } = fakeFetch(Array.from({ length: 30 }, (_, index) => index));
        const loader = createProjectLoader(fetchProject);

        for (let revision = 0; revision < 25; revision += 1) {
            await loader.load(revision);
        }
        await loader.load(0);

        expect(log.calls).toBe(26);
    });
});
