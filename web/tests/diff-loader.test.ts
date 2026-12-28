import { afterEach, describe, expect, test, vi } from 'vitest';
import { createDiffLoader, httpError } from '../src/hooks/diffLoader.ts';
import type { DiffInfo } from '../src/hooks/diff.ts';

const diff: DiffInfo = {
    changed_pixels: 1,
    bbox: { x: 0, y: 0, w: 1, h: 1 },
    size_changed: false,
    canvas: { width: 2, height: 2 },
    regions: { added: [], changed: [], removed: [] },
};

afterEach(() => {
    vi.useRealTimers();
});

describe('createDiffLoader（比べた結果の読み込み）', () => {
    test('最初は undefined で取得を始め、届いたら購読者に知らせて、同じ結果を返し続ける', async () => {
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => diff);
        const loader = createDiffLoader(fetchDiff);
        const listener = vi.fn<() => void>();
        loader.subscribe(listener);

        expect(loader.peek('cp-0001', 'cp-0002')).toBeUndefined();
        expect(loader.peek('cp-0001', 'cp-0002')).toBeUndefined();
        await vi.waitFor(() => expect(listener).toHaveBeenCalledTimes(1));

        const result = loader.peek('cp-0001', 'cp-0002');
        expect(result).toEqual({ kind: 'ok', diff });
        expect(loader.peek('cp-0001', 'cp-0002')).toBe(result);
        expect(fetchDiff).toHaveBeenCalledTimes(1);
    });

    test('前と後ろを入れ替えた組は、別の取得になる', async () => {
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => diff);
        const loader = createDiffLoader(fetchDiff);

        loader.peek('cp-0001', 'cp-0002');
        loader.peek('cp-0002', 'cp-0001');

        expect(fetchDiff).toHaveBeenCalledTimes(2);
    });

    test('購読をやめた人には、知らせない', async () => {
        const loader = createDiffLoader(async () => diff);
        const listener = vi.fn<() => void>();
        loader.subscribe(listener)();

        loader.peek('cp-0001', 'cp-0002');
        await vi.waitFor(() => expect(loader.peek('cp-0001', 'cp-0002')).toBeDefined());

        expect(listener).not.toHaveBeenCalled();
    });
});

// 失敗のあと、結果は「失敗」のまま見せ続け（undefined に戻さないので、表示がちらつかない）、時間をおいて読み直す。読み直しが成功したら、結果が成功に替わる。
describe('createDiffLoader（失敗の読み直し）', () => {
    test('5xx は、間隔を伸ばして読み直し、失敗の表示を消さずに、成功したら替える', async () => {
        vi.useFakeTimers();
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => {
            if (fetchDiff.mock.calls.length === 1) throw httpError('書き込み中です', 503);

            return diff;
        });
        const loader = createDiffLoader(fetchDiff, 100);
        const listener = vi.fn<() => void>();
        loader.subscribe(listener);

        loader.peek('cp-0001', 'cp-0002');
        await vi.advanceTimersByTimeAsync(0);
        expect(loader.peek('cp-0001', 'cp-0002')).toEqual({ kind: 'error', message: '書き込み中です' });

        await vi.advanceTimersByTimeAsync(99);
        expect(fetchDiff).toHaveBeenCalledTimes(1);
        await vi.advanceTimersByTimeAsync(1);
        expect(loader.peek('cp-0001', 'cp-0002')).toEqual({ kind: 'ok', diff });
        expect(fetchDiff).toHaveBeenCalledTimes(2);
    });

    test('4xx は、読み直さない', async () => {
        vi.useFakeTimers();
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => {
            throw httpError('見つかりません', 404);
        });
        const loader = createDiffLoader(fetchDiff, 100);

        loader.peek('cp-0001', 'cp-0002');
        await vi.advanceTimersByTimeAsync(60_000);

        expect(fetchDiff).toHaveBeenCalledTimes(1);
        expect(loader.peek('cp-0001', 'cp-0002')).toEqual({ kind: 'error', message: '見つかりません' });
    });

    test('5xx や接続の失敗は、3 回まで、間隔を倍にして読み直し、その後は止める', async () => {
        vi.useFakeTimers();
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => {
            throw new Error('つながりません');
        });
        const loader = createDiffLoader(fetchDiff, 100);

        loader.peek('cp-0001', 'cp-0002');
        await vi.advanceTimersByTimeAsync(0);
        await vi.advanceTimersByTimeAsync(100);
        expect(fetchDiff).toHaveBeenCalledTimes(2);
        await vi.advanceTimersByTimeAsync(199);
        expect(fetchDiff).toHaveBeenCalledTimes(2);
        await vi.advanceTimersByTimeAsync(1);
        expect(fetchDiff).toHaveBeenCalledTimes(3);
        await vi.advanceTimersByTimeAsync(400);
        expect(fetchDiff).toHaveBeenCalledTimes(4);

        await vi.advanceTimersByTimeAsync(60_000);
        expect(fetchDiff).toHaveBeenCalledTimes(4);
        expect(loader.peek('cp-0001', 'cp-0002')).toEqual({ kind: 'error', message: 'つながりません' });
    });
});

// 3 回の読み直しをやり尽くしたあとも、エラーを永久には残さない。次に見た（peek した）とき、やり尽くしてから retryMs の 8 倍たっていれば、回数を 0 に戻して読み直す。見るたびには読み直さない（描き直しのたびに叩く無限ループにしない）。
describe('createDiffLoader（やり尽くしたあとの読み直し）', () => {
    test('やり尽くしたあと、十分たってから次に見たとき、回数を戻して読み直す', async () => {
        vi.useFakeTimers();
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => {
            if (fetchDiff.mock.calls.length < 5) throw httpError('つながりません', 503);

            return diff;
        });
        const loader = createDiffLoader(fetchDiff, 100);

        loader.peek('cp-0001', 'cp-0002');
        await vi.advanceTimersByTimeAsync(700);
        expect(fetchDiff).toHaveBeenCalledTimes(4);

        loader.peek('cp-0001', 'cp-0002');
        await vi.advanceTimersByTimeAsync(799);
        loader.peek('cp-0001', 'cp-0002');
        expect(fetchDiff).toHaveBeenCalledTimes(4);

        await vi.advanceTimersByTimeAsync(1);
        expect(loader.peek('cp-0001', 'cp-0002')).toEqual({ kind: 'error', message: 'つながりません' });
        await vi.advanceTimersByTimeAsync(0);
        expect(fetchDiff).toHaveBeenCalledTimes(5);
        expect(loader.peek('cp-0001', 'cp-0002')).toEqual({ kind: 'ok', diff });
    });

    test('4xx は、時間がたっても、見るだけでは読み直さない', async () => {
        vi.useFakeTimers();
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => {
            throw httpError('見つかりません', 404);
        });
        const loader = createDiffLoader(fetchDiff, 100);

        loader.peek('cp-0001', 'cp-0002');
        await vi.advanceTimersByTimeAsync(60_000);
        loader.peek('cp-0001', 'cp-0002');

        expect(fetchDiff).toHaveBeenCalledTimes(1);
    });
});
