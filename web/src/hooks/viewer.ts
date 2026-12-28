import type { EventItem } from './eventLog.ts';

/** 「いまの状態」を表す名前（API の cp= に渡す。チェックポイントの id と重ならない） */
export const CURRENT = 'current';

export type CheckpointInfo = {
    readonly id: string;
    readonly name: string;
    readonly seq: number;
    readonly project_revision: number;
    readonly restored_from: string | null;
    readonly width: number;
    readonly height: number;
};

export type ProjectInfo = {
    readonly width: number;
    readonly height: number;
    readonly project_revision: number;
    readonly checkpoints: readonly CheckpointInfo[];
};

export type ViewerState = { readonly selected: string };

/** id は、チェックポイントの id か、いまの状態を表す CURRENT */
export type ViewerAction = { readonly type: 'select'; readonly id: string };

export function viewerReducer(state: ViewerState, action: ViewerAction): ViewerState {
    return action.id === state.selected ? state : { ...state, selected: action.id };
}

/** 絵の道。いまの絵は版が変わると中身も変わるので、版を付けて読み直させる。チェックポイントの絵は変わらない */
export function imageUrl(selected: string, revision: number): string {
    const version = selected === CURRENT ? `&v=${revision}` : '';

    return `/api/image?cp=${selected}${version}`;
}

/** SSE の data（{"project_revision":N}）から版を読む。読めなければ undefined */
export function parseRevision(data: string): number | undefined {
    const value = parseJson(data);
    const revision = isRecord(value) ? value.project_revision : undefined;

    return typeof revision === 'number' && Number.isInteger(revision) && revision >= 0 ? revision : undefined;
}

/** 出来事の並びを後ろから読んで、読める最初の版を返す */
export function latestRevision(items: readonly EventItem[]): number | undefined {
    const revisions = items.map((item) => parseRevision(item.data)).filter((revision) => revision !== undefined);

    return revisions.at(-1);
}

function parseJson(text: string): unknown {
    try {
        return JSON.parse(text);
    } catch {
        return undefined;
    }
}

function isRecord(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null;
}
