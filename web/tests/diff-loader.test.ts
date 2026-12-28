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

        expect(loader.peek('cp-0001', 'cp-0002', 1)).toBeUndefined();
        expect(loader.peek('cp-0001', 'cp-0002', 1)).toBeUndefined();
        await vi.waitFor(() => expect(listener).toHaveBeenCalledTimes(1));

        const result = loader.peek('cp-0001', 'cp-0002', 1);
        expect(result).toEqual({ kind: 'ok', diff });
        expect(loader.peek('cp-0001', 'cp-0002', 1)).toBe(result);
        expect(fetchDiff).toHaveBeenCalledTimes(1);
    });

    test('前と後ろを入れ替えた組は、別の取得になる', async () => {
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => diff);
        const loader = createDiffLoader(fetchDiff);

        loader.peek('cp-0001', 'cp-0002', 1);
        loader.peek('cp-0002', 'cp-0001', 1);

        expect(fetchDiff).toHaveBeenCalledTimes(2);
    });

    test('購読をやめた人には、知らせない', async () => {
        const loader = createDiffLoader(async () => diff);
        const listener = vi.fn<() => void>();
        loader.subscribe(listener)();

        loader.peek('cp-0001', 'cp-0002', 1);
        await vi.waitFor(() => expect(loader.peek('cp-0001', 'cp-0002', 1)).toBeDefined());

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

        loader.peek('cp-0001', 'cp-0002', 1);
        await vi.advanceTimersByTimeAsync(0);
        expect(loader.peek('cp-0001', 'cp-0002', 1)).toEqual({ kind: 'error', message: '書き込み中です' });

        await vi.advanceTimersByTimeAsync(99);
        expect(fetchDiff).toHaveBeenCalledTimes(1);
        await vi.advanceTimersByTimeAsync(1);
        expect(loader.peek('cp-0001', 'cp-0002', 1)).toEqual({ kind: 'ok', diff });
        expect(fetchDiff).toHaveBeenCalledTimes(2);
    });

    test('4xx は、読み直さない', async () => {
        vi.useFakeTimers();
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => {
            throw httpError('見つかりません', 404);
        });
        const loader = createDiffLoader(fetchDiff, 100);

        loader.peek('cp-0001', 'cp-0002', 1);
        await vi.advanceTimersByTimeAsync(60_000);

        expect(fetchDiff).toHaveBeenCalledTimes(1);
        expect(loader.peek('cp-0001', 'cp-0002', 1)).toEqual({ kind: 'error', message: '見つかりません' });
    });

    test('5xx や接続の失敗は、3 回まで、間隔を倍にして読み直し、その後は止める', async () => {
        vi.useFakeTimers();
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => {
            throw new Error('つながりません');
        });
        const loader = createDiffLoader(fetchDiff, 100);

        loader.peek('cp-0001', 'cp-0002', 1);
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
        expect(loader.peek('cp-0001', 'cp-0002', 1)).toEqual({ kind: 'error', message: 'つながりません' });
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

        loader.peek('cp-0001', 'cp-0002', 1);
        await vi.advanceTimersByTimeAsync(700);
        expect(fetchDiff).toHaveBeenCalledTimes(4);

        loader.peek('cp-0001', 'cp-0002', 1);
        await vi.advanceTimersByTimeAsync(799);
        loader.peek('cp-0001', 'cp-0002', 1);
        expect(fetchDiff).toHaveBeenCalledTimes(4);

        await vi.advanceTimersByTimeAsync(1);
        expect(loader.peek('cp-0001', 'cp-0002', 1)).toEqual({ kind: 'error', message: 'つながりません' });
        await vi.advanceTimersByTimeAsync(0);
        expect(fetchDiff).toHaveBeenCalledTimes(5);
        expect(loader.peek('cp-0001', 'cp-0002', 1)).toEqual({ kind: 'ok', diff });
    });

    test('4xx は、時間がたっても、見るだけでは読み直さない', async () => {
        vi.useFakeTimers();
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => {
            throw httpError('見つかりません', 404);
        });
        const loader = createDiffLoader(fetchDiff, 100);

        loader.peek('cp-0001', 'cp-0002', 1);
        await vi.advanceTimersByTimeAsync(60_000);
        loader.peek('cp-0001', 'cp-0002', 1);

        expect(fetchDiff).toHaveBeenCalledTimes(1);
    });
});

// 現在（current）を含む比べは、現在の絵が変わるたびに結果が変わる。読み込みの組に、プロジェクトの版（project_revision）を足して区別する。チェックポイントどうしは、版が変わっても同じ結果。
// vi.fn は、呼ばれた回数と引数を覚える偽の関数。toHaveBeenCalledTimes(n) は「n 回呼ばれた」、toHaveBeenNthCalledWith(n, ...) は「n 回目の引数が、これ」の確かめ。
describe('createDiffLoader（現在との比較は版で読み直す）', () => {
    test('現在を含む組は、版が変わると新しく取得し、同じ版なら取得を使い回す', async () => {
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => diff);
        const loader = createDiffLoader(fetchDiff);

        loader.peek('cp-0001', 'current', 5);
        loader.peek('cp-0001', 'current', 5);
        loader.peek('cp-0001', 'current', 6);
        loader.peek('current', 'cp-0001', 6);

        expect(fetchDiff).toHaveBeenCalledTimes(3);
        expect(fetchDiff).toHaveBeenNthCalledWith(1, 'cp-0001', 'current');
    });

    test('チェックポイントどうしは、版が変わっても読み直さない', async () => {
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => diff);
        const loader = createDiffLoader(fetchDiff);

        loader.peek('cp-0001', 'cp-0002', 5);
        loader.peek('cp-0001', 'cp-0002', 6);

        expect(fetchDiff).toHaveBeenCalledTimes(1);
    });

    // { ...diff, changed_pixels: 9 } は、diff の項目を全部写して、changed_pixels だけ 9 に替えた新しいオブジェクト（スプレッド構文）。vi.waitFor(() => expect(...)) は、確かめが通るまで繰り返し待つ。
    test('新しい版の結果が届くまでは前の結果を見せ続け、届いたら替えて知らせる', async () => {
        const next: DiffInfo = { ...diff, changed_pixels: 9 };
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => {
            if (fetchDiff.mock.calls.length === 1) return diff;

            return next;
        });
        const loader = createDiffLoader(fetchDiff);
        const listener = vi.fn<() => void>();
        loader.subscribe(listener);
        loader.peek('cp-0001', 'current', 5);
        await vi.waitFor(() => expect(loader.peek('cp-0001', 'current', 5)).toEqual({ kind: 'ok', diff }));

        const during = loader.peek('cp-0001', 'current', 6);

        expect(during).toEqual({ kind: 'ok', diff });
        await vi.waitFor(() => expect(loader.peek('cp-0001', 'current', 6)).toEqual({ kind: 'ok', diff: next }));
        expect(listener).toHaveBeenCalledTimes(2);
    });

    test('前の結果が無ければ、新しい版でも届くまでは undefined', async () => {
        const loader = createDiffLoader(async () => diff);

        expect(loader.peek('cp-0001', 'current', 6)).toBeUndefined();
    });
});

// 古い応答が遅れて届く。
describe('createDiffLoader（遅れて届く古い応答）', () => {
    // 版 5 の応答が、版 6 の応答より後に届く（古い応答が遅れて届く）。前の結果として見せ続ける latest は、新しい版のものだけに替える。
    test('版 5 の応答が版 6 の応答より後に届いても、版 6 の結果が残る', async () => {
        const old: DiffInfo = { ...diff, changed_pixels: 5 };
        const fresh: DiffInfo = { ...diff, changed_pixels: 6 };
        // Array<(value: DiffInfo) => void> は、「結果を渡すと約束を果たす関数」の並び。new Promise((resolve) => resolvers.push(resolve)) は、果たす関数 resolve を並びに取っておき、テストの側から好きな順に呼ぶ（resolvers[1]?.(fresh) の ?. は、無ければ呼ばない）。
        const resolvers: Array<(value: DiffInfo) => void> = [];
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(
            () => new Promise<DiffInfo>((resolve) => resolvers.push(resolve)),
        );
        const loader = createDiffLoader(fetchDiff);
        loader.peek('cp-0001', 'current', 5);
        loader.peek('cp-0001', 'current', 6);

        resolvers[1]?.(fresh);
        await vi.waitFor(() => expect(loader.peek('cp-0001', 'current', 6)).toEqual({ kind: 'ok', diff: fresh }));
        resolvers[0]?.(old);
        await vi.waitFor(() => expect(loader.peek('cp-0001', 'current', 5)).toEqual({ kind: 'ok', diff: old }));

        expect(loader.peek('cp-0001', 'current', 6)).toEqual({ kind: 'ok', diff: fresh });
        expect(loader.peek('cp-0001', 'current', 7)).toEqual({ kind: 'ok', diff: fresh });
    });
});

// 結果の表（results・latest・gaveUp）は、古いものから捨てて、上限（20 組）を超えて増えない。直前に peek した 1 組だけは、捨てない（それ以外は、古ければ捨てる）。
// for (let revision = 1; revision <= 100; revision += 1) は、1 から 100 までくり返す。await vi.waitFor(...) は、結果が届くまで待つ。
describe('createDiffLoader（覚える数の上限）', () => {
    // fetchDiff.mock.calls.length は、fetchDiff が呼ばれた回数。before に覚えて、あとの回数と比べる。peek を 1 回呼ぶだけで取得が始まる（届くのは非同期）ので、版 1 は捨てられていれば、すぐ数が 1 増える。
    test('版を 100 回進めても、古い結果は捨てられ、いま見ている組は残る', async () => {
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => diff);
        const loader = createDiffLoader(fetchDiff);
        for (let revision = 1; revision <= 100; revision += 1) {
            loader.peek('cp-0001', 'current', revision);
            await vi.waitFor(() => expect(loader.peek('cp-0001', 'current', revision)).toEqual({ kind: 'ok', diff }));
        }
        const before = fetchDiff.mock.calls.length;

        expect(loader.peek('cp-0001', 'current', 100)).toEqual({ kind: 'ok', diff });
        expect(fetchDiff).toHaveBeenCalledTimes(before);
        loader.peek('cp-0001', 'current', 1);
        expect(fetchDiff).toHaveBeenCalledTimes(before + 1);
    });

    test('最近の 20 組は捨てない', async () => {
        const fetchDiff = vi.fn<() => Promise<DiffInfo>>(async () => diff);
        const loader = createDiffLoader(fetchDiff);
        for (let revision = 1; revision <= 100; revision += 1) {
            loader.peek('cp-0001', 'current', revision);
            await vi.waitFor(() => expect(loader.peek('cp-0001', 'current', revision)).toEqual({ kind: 'ok', diff }));
        }
        const before = fetchDiff.mock.calls.length;

        for (let revision = 81; revision <= 100; revision += 1) {
            loader.peek('cp-0001', 'current', revision);
        }

        expect(fetchDiff).toHaveBeenCalledTimes(before);
    });

    // vi.fn<(from: string, to: string) => ...>(async (from) => ...) は、引数の型を決めた偽の関数。fetchDiff.mock.calls は、呼ばれたときの引数の並びの並びで、.filter(([from]) => from === 'cp-0001') は、各回の最初の引数が 'cp-0001' のものだけに絞る（([from]) は、配列の最初の要素を取り出す分割代入）。String(index).padStart(4, '0') は、数を 4 桁になるまで 0 で埋める（2 → '0002'）。toHaveLength(n) は、並びの長さが n か。
    test('捨てた組の読み直しは続けず、捨てた組の結果で表を増やさない', async () => {
        vi.useFakeTimers();
        const fetchDiff = vi.fn<(from: string, to: string) => Promise<DiffInfo>>(async (from) => {
            if (from === 'cp-0001') throw httpError('つながりません', 503);

            return diff;
        });
        const loader = createDiffLoader(fetchDiff, 100);
        loader.peek('cp-0001', 'cp-0002', 1);
        await vi.advanceTimersByTimeAsync(0);
        for (let index = 2; index <= 30; index += 1) {
            loader.peek(`cp-${String(index).padStart(4, '0')}`, 'cp-0002', 1);
        }
        await vi.advanceTimersByTimeAsync(0);
        const before = fetchDiff.mock.calls.filter(([from]) => from === 'cp-0001').length;

        await vi.advanceTimersByTimeAsync(60_000);

        expect(fetchDiff.mock.calls.filter(([from]) => from === 'cp-0001')).toHaveLength(before);
        expect(loader.peek('cp-0001', 'cp-0002', 1)).toBeUndefined();
    });
});
