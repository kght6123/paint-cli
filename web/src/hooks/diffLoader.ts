import { useSyncExternalStore } from 'react';
import type { DiffInfo } from './diff.ts';

export type DiffResult =
    | { readonly kind: 'ok'; readonly diff: DiffInfo }
    | { readonly kind: 'error'; readonly message: string };

export type DiffLoader = {
    readonly peek: (from: string, to: string) => DiffResult | undefined;
    readonly subscribe: (listener: () => void) => () => void;
};

export function createDiffLoader(
    fetchDiff: (from: string, to: string) => Promise<DiffInfo>,
    retryMs = 2000,
): DiffLoader {
    const results = new Map<string, DiffResult | undefined>();
    const listeners = new Set<() => void>();

    function notify() {
        listeners.forEach((listener) => listener());
    }

    function settle(key: string, result: DiffResult) {
        results.set(key, result);
        notify();
        if (result.kind === 'ok') return;
        setTimeout(() => {
            results.delete(key);
            notify();
        }, retryMs);
    }

    function peek(from: string, to: string): DiffResult | undefined {
        const key = `${from} ${to}`;
        if (!results.has(key)) {
            results.set(key, undefined);
            fetchDiff(from, to).then(
                (diff) => settle(key, { kind: 'ok', diff }),
                (error: unknown) =>
                    settle(key, {
                        kind: 'error',
                        message: error instanceof Error ? error.message : '読み込めませんでした',
                    }),
            );
        }

        return results.get(key);
    }

    function subscribe(listener: () => void) {
        listeners.add(listener);

        return () => {
            listeners.delete(listener);
        };
    }

    return { peek, subscribe };
}

/** 2 つのチェックポイントを比べた結果。届くまでは undefined。見るだけで、取得が始まる */
export function useDiff(diffs: DiffLoader, from: string, to: string): DiffResult | undefined {
    return useSyncExternalStore(diffs.subscribe, () => diffs.peek(from, to));
}
