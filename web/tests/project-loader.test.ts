import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { createProjectLoader } from '../src/hooks/projectLoader.ts';
import type { ProjectInfo } from '../src/hooks/viewer.ts';

// テスト用のプロジェクトを作る。型 ProjectInfo は viewer.ts。
function project(revision: number): ProjectInfo {
    return { width: 4, height: 3, project_revision: revision, checkpoints: [] };
}

// 呼ばれた回数を数える、偽の取得。取得のたびに、決めた版の答えを順に返す。
// 偽の取得。log.calls で呼ばれた回数を数える。async () => ... は、Promise を返す関数（await で待てる）。revisions[log.calls] ?? 0 は、順に決めた版を返し、足りなければ 0。
function fakeFetch(revisions: number[]) {
    const log = { calls: 0 };
    const fetchProject = async () => {
        const revision = revisions[log.calls] ?? 0;
        log.calls += 1;

        return project(revision);
    };

    return { fetchProject, log };
}

// describe / test / expect は、lint-violations.test.ts で説明済み。async のテストは、await で Promise の結果を待つ。
describe('createProjectLoader（版ごとにプロジェクトを読み込む）', () => {
    // toBe は同じ物か（Promise が同じ物＝取得は 1 回）。toEqual は中身が等しいか。await first は、約束が果たされるのを待って結果を受け取る。
    test('同じ版は 1 回しか読み込まず、同じ Promise を返す', async () => {
        const { fetchProject, log } = fakeFetch([3]);
        const loader = createProjectLoader(fetchProject, { intervalMs: 0 });

        const first = loader.load(3);

        expect(loader.load(3)).toBe(first);
        expect(await first).toEqual({ kind: 'ok', project: project(3) });
        expect(log.calls).toBe(1);
    });

    test('版が変わると、読み直す', async () => {
        const { fetchProject, log } = fakeFetch([3, 4]);
        const loader = createProjectLoader(fetchProject, { intervalMs: 0 });

        await loader.load(3);
        const next = await loader.load(4);

        expect(next).toEqual({ kind: 'ok', project: project(4) });
        expect(log.calls).toBe(2);
    });

    // load(undefined) は、版が分からない最初の読み込み。結果の版（5）を覚えるので、load(5) は読み直さない。
    test('版が分からない最初の読み込みの結果は、その版の答えとして覚える', async () => {
        const { fetchProject, log } = fakeFetch([5]);
        const loader = createProjectLoader(fetchProject, { intervalMs: 0 });

        await loader.load(undefined);
        const again = await loader.load(5);

        expect(again).toEqual({ kind: 'ok', project: project(5) });
        expect(log.calls).toBe(1);
    });
});

describe('createProjectLoader（失敗と覚える数）', () => {
    // Array.from({ length: 30 }, (_, index) => index) は、0 から 29 までの数の配列を作る。for (let revision = 0; revision < 25; revision += 1) は、25 回くり返す。上限 20 を超えて、最初の 0 が捨てられるので、load(0) でもう一度読み込む（26 回目）。
    test('古い版の答えは、20 件を超えたら捨てる', async () => {
        const { fetchProject, log } = fakeFetch(Array.from({ length: 30 }, (_, index) => index));
        const loader = createProjectLoader(fetchProject, { intervalMs: 0 });

        for (let revision = 0; revision < 25; revision += 1) {
            await loader.load(revision);
        }
        await loader.load(0);

        expect(log.calls).toBe(26);
    });
});

// vi.useFakeTimers() は、setTimeout や Date を偽の時計にする（時間を自分で進める）。beforeEach / afterEach は、各テストの前後に動く。advanceTimersByTimeAsync(ミリ秒) は、偽の時計を進め、その間に果たされる約束も動かす。
describe('createProjectLoader（失敗は覚えず、少し待って読み直す）', () => {
    beforeEach(() => {
        vi.useFakeTimers();
    });

    afterEach(() => {
        vi.useRealTimers();
    });

    // vi.fn<() => void>() は、呼ばれた回数を数える偽の関数（<> の中は、その関数の型）。not.toHaveBeenCalled は「呼ばれていない」。toHaveBeenCalledTimes(1) は 1 回だけ呼ばれた。
    test('失敗は error の結果で返し、待つ間は同じ結果で、待ったあとは読み直す', async () => {
        const log = { calls: 0 };
        const fetchProject = async () => {
            log.calls += 1;
            if (log.calls === 1) throw new Error('書き込み中です');

            return project(1);
        };
        const loader = createProjectLoader(fetchProject, { intervalMs: 0, retryMs: 1000 });
        const notified = vi.fn<() => void>();
        loader.subscribe(notified);

        const first = loader.load(1);
        // 間隔 0 でも、取得は setTimeout のあとに始まるので、時計を 0 ミリ秒進めて動かす。
        await vi.advanceTimersByTimeAsync(0);

        expect(await first).toEqual({ kind: 'error', message: '書き込み中です' });
        expect(loader.load(1)).toBe(first);
        expect(log.calls).toBe(1);
        expect(notified).not.toHaveBeenCalled();

        await vi.advanceTimersByTimeAsync(1000);

        expect(notified).toHaveBeenCalledTimes(1);
        expect(loader.getVersion()).toBe(1);
        const retried = loader.load(1);
        await vi.advanceTimersByTimeAsync(0);
        expect(await retried).toEqual({ kind: 'ok', project: project(1) });
        expect(log.calls).toBe(2);
    });

    test('成功した結果は、待っても捨てず、通知もしない', async () => {
        const { fetchProject, log } = fakeFetch([1]);
        const loader = createProjectLoader(fetchProject, { intervalMs: 0, retryMs: 1000 });
        const notified = vi.fn<() => void>();
        loader.subscribe(notified);

        const ok = loader.load(1);
        await vi.advanceTimersByTimeAsync(5000);

        expect(loader.load(1)).toBe(ok);
        expect(notified).not.toHaveBeenCalled();
        expect(log.calls).toBe(1);
    });
});

// Array(3).fill(値) は、同じ値が 3 つ並んだ配列。Promise.all([...]) は、全部の約束が果たされるのを待ち、結果を同じ順の配列で返す。void 式は、約束を待たずに捨てる印（検査が「待っていない」と怒らないように）。
describe('createProjectLoader（連続の知らせは間引く）', () => {
    beforeEach(() => {
        vi.useFakeTimers();
    });

    afterEach(() => {
        vi.useRealTimers();
    });

    test('同じ間隔の中で続いた読み込みは、1 回の取得にまとめて、全部に同じ結果を返す', async () => {
        const { fetchProject, log } = fakeFetch([3, 9]);
        const loader = createProjectLoader(fetchProject, { intervalMs: 100 });

        const first = loader.load(1);
        const second = loader.load(2);
        const third = loader.load(3);
        await vi.advanceTimersByTimeAsync(0);

        expect(log.calls).toBe(1);
        expect(await Promise.all([first, second, third])).toEqual(Array(3).fill({ kind: 'ok', project: project(3) }));
    });

    test('取得の間は、少なくとも間隔だけあけて、そのあいだの読み込みは最後の 1 回にまとまる', async () => {
        const { fetchProject, log } = fakeFetch([1, 9]);
        const loader = createProjectLoader(fetchProject, { intervalMs: 100 });
        void loader.load(1);
        await vi.advanceTimersByTimeAsync(0);

        void loader.load(2);
        await vi.advanceTimersByTimeAsync(30);
        void loader.load(3);
        await vi.advanceTimersByTimeAsync(30);
        expect(log.calls).toBe(1);

        await vi.advanceTimersByTimeAsync(40);

        expect(log.calls).toBe(2);
        expect(await loader.load(9)).toEqual({ kind: 'ok', project: project(9) });
    });
});

// run は、取得の様子を覚える入れ物。running は走っている数、most は同時に走った最大、starts は取得を始めた時刻。[] as number[] は、空の配列を number の並びとして扱う書き方。await new Promise((resolve) => setTimeout(resolve, 300)) は、300 ミリ秒（偽の時計）かかる応答。map((at) => at - origin) は、始めた時刻を、最初からの経過に直す。
describe('createProjectLoader（取得は 1 本ずつ）', () => {
    beforeEach(() => {
        vi.useFakeTimers();
    });

    afterEach(() => {
        vi.useRealTimers();
    });

    test('応答が間隔より遅くても、知らせが続く間、同時に走る取得は 1 本だけで、次の取得は読み込みを頼んだあとに始まる', async () => {
        const run = { running: 0, most: 0, starts: [] as number[] };
        const fetchProject = async () => {
            run.running += 1;
            run.most = Math.max(run.most, run.running);
            run.starts.push(Date.now());
            await new Promise((resolve) => setTimeout(resolve, 300));
            run.running -= 1;

            return project(run.starts.length);
        };
        const loader = createProjectLoader(fetchProject, { intervalMs: 100 });
        const origin = Date.now();

        const first = loader.load(1);
        await vi.advanceTimersByTimeAsync(120);
        const second = loader.load(2);
        await vi.advanceTimersByTimeAsync(120);
        const third = loader.load(3);
        await vi.advanceTimersByTimeAsync(2000);

        expect(run.most).toBe(1);
        expect(run.starts.map((at) => at - origin)).toEqual([0, 300]);
        expect(await first).toEqual({ kind: 'ok', project: project(1) });
        expect(await second).toEqual({ kind: 'ok', project: project(2) });
        expect(await third).toBe(await second);
    });
});
