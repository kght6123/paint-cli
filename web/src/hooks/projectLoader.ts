import type { ProjectInfo } from './viewer.ts';

/** 古い版の答えを覚えておく数。超えたら、古いものから捨てる */
const KEEP = 20;

/** 版が分からない最初の読み込みの鍵 */
const INITIAL = -1;

export type ProjectResult =
    | { readonly kind: 'ok'; readonly project: ProjectInfo }
    | { readonly kind: 'error'; readonly message: string };

export type ProjectLoader = { readonly load: (revision: number | undefined) => Promise<ProjectResult> };

/**
 * 版ごとにプロジェクトを読み込む。同じ版には同じ Promise を返す（use に渡す Promise が、描き直しのたびに変わらないように）。
 * 失敗は投げずに error の結果にする。同じ版では読み直さず、次の版が届いたときに読み直す。
 */
export function createProjectLoader(fetchProject: () => Promise<ProjectInfo>): ProjectLoader {
    const cache = new Map<number, Promise<ProjectResult>>();

    function remember(key: number, promise: Promise<ProjectResult>) {
        cache.set(key, promise);
        const oldest = cache.keys().next().value;
        if (cache.size > KEEP && oldest !== undefined) cache.delete(oldest);
    }

    function load(revision: number | undefined): Promise<ProjectResult> {
        const key = revision ?? INITIAL;
        const cached = cache.get(key);
        const promise: Promise<ProjectResult> =
            cached ??
            fetchProject().then(
                (project) => {
                    if (key === INITIAL) remember(project.project_revision, promise);

                    return { kind: 'ok', project };
                },
                (error: unknown) => ({
                    kind: 'error',
                    message: error instanceof Error ? error.message : '読み込めませんでした',
                }),
            );
        if (cached === undefined) remember(key, promise);

        return promise;
    }

    return { load };
}
