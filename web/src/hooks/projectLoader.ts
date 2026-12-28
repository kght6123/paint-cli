import type { ProjectInfo } from './viewer.ts';

/** 古い版の答えを覚えておく数。超えたら、古いものから捨てる */
const KEEP = 20;

/** 版が分からない最初の読み込みの鍵 */
const INITIAL = -1;

export type ProjectResult =
    | { readonly kind: 'ok'; readonly project: ProjectInfo }
    | { readonly kind: 'error'; readonly message: string };

export type LoaderOptions = {
    /** 取得を始める間隔の最小（ミリ秒）。連続の知らせは、この間隔でまとめる */
    readonly intervalMs?: number;
    /** 失敗の結果を、この時間（ミリ秒）だけ返して、そのあとは捨てて読み直す */
    readonly retryMs?: number;
};

export type ProjectLoader = {
    readonly load: (revision: number | undefined) => Promise<ProjectResult>;
    readonly subscribe: (listener: () => void) => () => void;
    readonly getVersion: () => number;
};

async function settle(fetchProject: () => Promise<ProjectInfo>): Promise<ProjectResult> {
    try {
        return { kind: 'ok', project: await fetchProject() };
    } catch (error: unknown) {
        return { kind: 'error', message: error instanceof Error ? error.message : '読み込めませんでした' };
    }
}

/**
 * 取得を、間隔をあけて 1 つずつにする。待っている間に来た呼び出しは、同じ 1 回の取得にまとめる（連続の知らせで、取得が重ならないように）。
 * 失敗は投げずに error の結果にする。
 */
export function createThrottledFetch(
    fetchProject: () => Promise<ProjectInfo>,
    intervalMs: number,
): () => Promise<ProjectResult> {
    let shared: Promise<ProjectResult> | undefined = undefined;
    let lastStart = Number.NEGATIVE_INFINITY;

    function start(): Promise<ProjectResult> {
        lastStart = Date.now();
        shared = undefined;

        return settle(fetchProject);
    }

    return function request() {
        const wait = Math.max(0, lastStart + intervalMs - Date.now());
        shared ??= new Promise<void>((resolve) => setTimeout(resolve, wait)).then(start);

        return shared;
    };
}

/**
 * 版ごとにプロジェクトを読み込む。同じ版には同じ Promise を返す（use に渡す Promise が、描き直しのたびに変わらないように）。
 * 成功は覚える。失敗は retryMs だけ返したあと捨て、購読している側に知らせる（次の描き直しで、読み直しが始まる）。
 */
export function createProjectLoader(
    fetchProject: () => Promise<ProjectInfo>,
    options: LoaderOptions = {},
): ProjectLoader {
    const { intervalMs = 150, retryMs = 2000 } = options;
    const request = createThrottledFetch(fetchProject, intervalMs);
    const cache = new Map<number, Promise<ProjectResult>>();
    const listeners = new Set<() => void>();
    let version = 0;

    function remember(key: number, promise: Promise<ProjectResult>) {
        cache.set(key, promise);
        const oldest = cache.keys().next().value;
        if (cache.size > KEEP && oldest !== undefined) cache.delete(oldest);
    }

    function forget(key: number, promise: Promise<ProjectResult>) {
        if (cache.get(key) !== promise) return;
        cache.delete(key);
        version += 1;
        listeners.forEach((listener) => listener());
    }

    function load(revision: number | undefined): Promise<ProjectResult> {
        const key = revision ?? INITIAL;
        const cached = cache.get(key);
        const promise: Promise<ProjectResult> =
            cached ??
            request().then((result) => {
                if (result.kind === 'error') setTimeout(() => forget(key, promise), retryMs);
                else if (!cache.has(result.project.project_revision)) {
                    remember(result.project.project_revision, Promise.resolve(result));
                }

                return result;
            });
        if (cached === undefined) remember(key, promise);

        return promise;
    }

    function subscribe(listener: () => void) {
        listeners.add(listener);

        return () => {
            listeners.delete(listener);
        };
    }

    return { load, subscribe, getVersion: () => version };
}
