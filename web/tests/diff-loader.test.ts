import { afterEach, describe, expect, test, vi } from 'vitest';
import { createDiffLoader } from '../src/hooks/diffLoader.ts';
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

describe('createDiffLoader（失敗の読み直し）', () => {
    test('失敗は、理由つきの結果にして、retryMs たったら捨てて知らせ、次に見たとき読み直す', async () => {
        vi.useFakeTimers();
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => {
            if (fetchDiff.mock.calls.length === 1) throw new Error('書き込み中です');

            return diff;
        });
        const loader = createDiffLoader(fetchDiff, 100);
        const listener = vi.fn<() => void>();
        loader.subscribe(listener);

        loader.peek('cp-0001', 'cp-0002');
        await vi.advanceTimersByTimeAsync(0);
        expect(loader.peek('cp-0001', 'cp-0002')).toEqual({ kind: 'error', message: '書き込み中です' });

        await vi.advanceTimersByTimeAsync(100);
        expect(listener).toHaveBeenCalledTimes(2);
        expect(loader.peek('cp-0001', 'cp-0002')).toBeUndefined();
        await vi.advanceTimersByTimeAsync(0);

        expect(loader.peek('cp-0001', 'cp-0002')).toEqual({ kind: 'ok', diff });
    });
});
