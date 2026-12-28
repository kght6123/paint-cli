// import type { ... } は「型だけ」を読む（main.tsx で説明済み）。EventItem は、SSE の 1 つの出来事（id と data）の型。
// './eventLog.ts' の ./ は、同じフォルダ。
import type { EventItem } from './eventLog.ts';

// export const は、外のファイルからも読める、入れ直せない名前。値は文字 'current'。
// API の ?cp=current が「いまの状態」を指す。チェックポイントの id（cp-0001 など）とは重ならない。
// /** ... */ は、ドキュメントコメント（エディタが説明として出す）。
/** 「いまの状態」を表す名前（API の cp= に渡す。チェックポイントの id と重ならない） */
export const CURRENT = 'current';

// type 名前 = { ... } は、オブジェクトの形に名前を付ける。項目ごとに 名前: 型。
// readonly は「あとから書き換えない」印。number は数、string は文字。
// string | null の | は「または」。戻していないチェックポイントは null（値が無い）、戻したものは元の id（文字）。
// 形は、GET /api/project が返す JSON と同じ（paint-web の api.rs の project_json）。
export type CheckpointInfo = {
    readonly id: string;
    readonly name: string;
    readonly seq: number;
    readonly project_revision: number;
    readonly restored_from: string | null;
    readonly width: number;
    readonly height: number;
};

// 同じ形の型。readonly CheckpointInfo[] は、CheckpointInfo を並べた配列（書き換えない）。
export type ProjectInfo = {
    readonly width: number;
    readonly height: number;
    readonly project_revision: number;
    readonly checkpoints: readonly CheckpointInfo[];
};

// 見ている絵の状態。selected は、チェックポイントの id か CURRENT。
export type ViewerState = { readonly selected: string };

// 型のユニオン（A | B）で、操作の種類を表す。今は 1 種類だけ（type が 'select'）。type の文字で種類を見分ける。
/** id は、チェックポイントの id か、いまの状態を表す CURRENT */
export type ViewerAction = { readonly type: 'select'; readonly id: string };

// reducer は「今の状態 と 操作 から、次の状態を返す」関数。React の useReducer に渡す。画面を描く部品に頼らないので、Vitest で直接テストできる。
// (state: ViewerState, action: ViewerAction): ViewerState は、引数の型と、戻り値の型。
export function viewerReducer(state: ViewerState, action: ViewerAction): ViewerState {
    // 条件 ? A : B は、条件が真なら A、偽なら B。同じ絵を選び直したときは、同じ state をそのまま返す（描き直さない）。
    // { ...state, selected: action.id } は、state の項目を取り込み、selected だけ新しい値にした新しいオブジェクト（元は変えない）。
    return action.id === state.selected ? state : { ...state, selected: action.id };
}

/** 絵の道。いまの絵は版が変わると中身も変わるので、版を付けて読み直させる。チェックポイントの絵は変わらない */
// 関数の戻り値の型は : string。引数は selected と revision。
export function imageUrl(selected: string, revision: number): string {
    // `...${式}...` はテンプレート文字列（バッククォートで囲み、${ } に値を埋め込む）。いまの絵だけ &v=版 を付け、版が変わると道（URL）も変わるので、<img> が読み直す。
    const version = selected === CURRENT ? `&v=${revision}` : '';

    return `/api/image?cp=${selected}${version}`;
}

/** SSE の data（{"project_revision":N}）から版を読む。読めなければ undefined */
// 戻り値の number | undefined は、数か、無い（undefined）のどちらか。
export function parseRevision(data: string): number | undefined {
    // unknown は「何が入っているか分からない値」の型。そのままでは使えず、typeof などで調べてから使う（any より安全）。
    const value = parseJson(data);
    // isRecord(value) ? value.project_revision : undefined は、オブジェクトのときだけ中の項目を読む。
    const revision = isRecord(value) ? value.project_revision : undefined;

    // typeof x === 'number' は、x が数か。Number.isInteger は、整数か。&& は「かつ」（左が偽なら右は見ない）。0 以上の整数だけを版として認める。
    return typeof revision === 'number' && Number.isInteger(revision) && revision >= 0 ? revision : undefined;
}

/** 出来事の並びを後ろから読んで、読める最初の版を返す */
// readonly EventItem[] は、EventItem の配列（書き換えない）。
export function latestRevision(items: readonly EventItem[]): number | undefined {
    // items.map((item) => ...) は、配列の 1 つずつを関数で変えて新しい配列にする。(item) => 式 はアロー関数。.filter((revision) => revision !== undefined) は、undefined を除く（!== は「等しくない」）。
    const revisions = items.map((item) => parseRevision(item.data)).filter((revision) => revision !== undefined);

    // at(-1) は、配列の最後の要素（空なら undefined）。
    return revisions.at(-1);
}

/** API の答え（GET /api/project の JSON）の形を確かめて、必要な項目だけを取り出す。合わなければ undefined */
// API の答えは unknown（何が入っているか分からない）として受け取り、形を 1 つずつ確かめてから使う。確かめずに as で型を言い張らない。
export function parseProject(value: unknown): ProjectInfo | undefined {
    // const { a, b: c } = 式 は、オブジェクトから項目を取り出す（分割代入）。project_revision: revision は、項目 project_revision を revision という名前で受ける。isRecord(value) ? value : ({} as Record<string, unknown>) は、オブジェクトでなければ空のオブジェクトで代用する（そのあとの確かめで、undefined になり落ちる）。as は、型を言い換える書き方。
    const {
        width,
        height,
        project_revision: revision,
        checkpoints,
    } = isRecord(value) ? value : ({} as Record<string, unknown>);
    // valid は真偽。&& でつないだ条件が全部真のときだけ true。Array.isArray(x) は、配列か。checkpoints.every(isCheckpoint) は、全部の要素が isCheckpoint を満たすか。一度 valid に入れたあとも、TypeScript は、width が数、checkpoints が CheckpointInfo の配列だと分かった状態で使わせてくれる。
    const valid =
        typeof width === 'number' &&
        typeof height === 'number' &&
        typeof revision === 'number' &&
        Array.isArray(checkpoints) &&
        checkpoints.every(isCheckpoint);

    // { width, height, ... } は、名前と値が同じ項目の省略。余計な項目（regions など）は捨てる。
    return valid ? { width, height, project_revision: revision, checkpoints } : undefined;
}

// value is CheckpointInfo は型の述語（isRecord で説明済み）。(a === null || typeof a === 'string') の || は「または」。restored_from は null か文字。
function isCheckpoint(value: unknown): value is CheckpointInfo {
    return (
        isRecord(value) &&
        typeof value.id === 'string' &&
        typeof value.name === 'string' &&
        typeof value.seq === 'number' &&
        typeof value.project_revision === 'number' &&
        (value.restored_from === null || typeof value.restored_from === 'string') &&
        typeof value.width === 'number' &&
        typeof value.height === 'number'
    );
}

// try { } catch { } は、中で失敗（例外）が起きたら、catch の中へ進む。JSON.parse は、文字を JSON として読んで値にする。壊れた文字だと例外になるので、undefined にする。
function parseJson(text: string): unknown {
    try {
        return JSON.parse(text);
    } catch {
        return undefined;
    }
}

// value is Record<string, unknown> は「型の述語」。true を返したとき、呼んだ側で value を Record<string, unknown>（文字の名前から値を引くオブジェクト）として扱ってよい、とコンパイラに伝える。
// !== null が要るのは、typeof null が 'object' になるため。
export function isRecord(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null;
}
