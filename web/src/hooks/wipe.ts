// import { 名前 } from 'ファイル' は、そのファイルから名前を指定して読む（vite.config.ts で説明済み）。CURRENT は「いまの状態」を表す文字（viewer.ts）。
import { CURRENT } from './viewer.ts';
// CheckpointInfo は、チェックポイント 1 つの形（viewer.ts）。import type は、型だけを読む。
import type { CheckpointInfo, ProjectInfo } from './viewer.ts';
import type { Size } from './stage.ts';

// type 名前 = { ... } は、オブジェクトの形に名前を付ける（viewer.ts で説明済み）。ワイプ比較の状態。open は比べる画面を開いているか、before は前の絵（まだ選んでいなければ undefined = いちばん新しいチェックポイント）、after は後ろの絵、ratio は境目の位置（0 が左端、1 が右端）。
export type WipeState = {
    readonly open: boolean;
    readonly before: string | undefined;
    readonly after: string;
    readonly ratio: number;
};

// 先頭の | と、{ type: '...' } の並びは、操作の種類を type の文字で見分けるユニオン型（viewer.ts で説明済み）。toggle は開閉、before と after は絵を選ぶ、ratio は境目を動かす。
export type WipeAction =
    | { readonly type: 'toggle' }
    | { readonly type: 'before'; readonly id: string }
    | { readonly type: 'after'; readonly id: string }
    | { readonly type: 'ratio'; readonly ratio: number };

// 選択肢 1 つ。id は API に渡す名前（cp-0001 や current）、title は画面に出す名前。
export type CompareOption = { readonly id: string; readonly title: string };

// 矢印キー 1 回で動く割合（5%）と、PageUp / PageDown 1 回で動く割合（10%）。
const KEY_STEP = 0.05;
const PAGE_STEP = 0.1;

// 最初の状態。閉じていて、前は未選択、後ろは現在、境目は真ん中。
export const INITIAL_WIPE: WipeState = { open: false, before: undefined, after: CURRENT, ratio: 0.5 };

// Math.max(0, x) は大きいほう、Math.min(1, y) は小さいほう。組み合わせて、割合を 0 以上 1 以下に収める。
function clamp(ratio: number): number {
    return Math.min(1, Math.max(0, ratio));
}

// reducer は「いまの状態と操作から、次の状態を返す」関数（viewer.ts で説明済み）。
export function wipeReducer(state: WipeState, action: WipeAction): WipeState {
    // switch (値) { case 'a': ... } は、値ごとに行き先を分ける。action.type を調べると、その case の中では、action のその種類の項目（action.id など）が使える。return で、その場で次の状態を返す。
    switch (action.type) {
        // { ...state, open: !state.open } は、state を取り込み、open だけ逆（!）にした新しいオブジェクト。
        case 'toggle':
            return { ...state, open: !state.open };
        // 同じ絵を選び直したときは、同じ state をそのまま返す（描き直さない）。
        case 'before':
            return action.id === state.before ? state : { ...state, before: action.id };
        case 'after':
            return action.id === state.after ? state : { ...state, after: action.id };
        // case の中で const を使うときは { } で囲む。囲まないと、ほかの case と名前が重なる。
        case 'ratio': {
            const ratio = clamp(action.ratio);

            return ratio === state.ratio ? state : { ...state, ratio };
        }
    }
}

// ポインターの横の位置（clientX）を、絵の左端（left）と幅（width）から、割合にする。幅が 0 より大きいときだけ割り算する（0 で割らない）。
export function pointerRatio(clientX: number, left: number, width: number): number {
    return width > 0 ? clamp((clientX - left) / width) : 0.5;
}

// 押されたキーの名前から、動かしたあとの境目の割合を返す。Record<string, number> は、文字をキーに、数を値に持つオブジェクトの型。ArrowLeft: ... のように、キー名: 値 を並べる。
// moves[key] は、表からキーの値を引く。表に無いキーなら undefined（戻り値の型 number | undefined）。
export function keyRatio(key: string, ratio: number): number | undefined {
    const moves: Record<string, number> = {
        ArrowLeft: ratio - KEY_STEP,
        ArrowRight: ratio + KEY_STEP,
        PageUp: ratio + PAGE_STEP,
        PageDown: ratio - PAGE_STEP,
        Home: 0,
        End: 1,
    };

    return moves[key];
}

// 選択肢の並びを作る。[...checkpoints].reverse() は、配列をコピーして逆順にする（元は変えない）。.map((checkpoint) => ({ ... })) の ({ }) は、オブジェクトを返す書き方（かっこで囲まないと、{ } が関数の本体と読まれる）。名前が空なら id を出す。
// [{ ... }, ...newest] は、先頭に「現在」を置き、そのあとに newest の中身を 1 つずつ並べる（... は展開）。
export function compareOptions(checkpoints: readonly CheckpointInfo[]): readonly CompareOption[] {
    const newest = [...checkpoints].reverse().map((checkpoint) => ({
        id: checkpoint.id,
        title: checkpoint.name === '' ? checkpoint.id : checkpoint.name,
    }));

    return [{ id: CURRENT, title: '現在' }, ...newest];
}

// スライダーが読み上げる文（aria-valuetext）。前の絵（左）は ratio、後ろの絵（右）は残り。
export function wipeText(ratio: number): string {
    const before = Math.round(ratio * 100);

    return `前の絵 ${before}%、後ろの絵 ${100 - before}%`;
}

// 選んでいる前と後ろの id。履歴から消えた id（rollback などのあと）が選ばれたままなら、選択を外して初めの状態に戻す（前は最新のチェックポイント、後ろは現在）。some は、1 つでも合えば真。
export function chooseCompare(
    wipe: WipeState,
    checkpoints: readonly CheckpointInfo[],
): { readonly before: string; readonly after: string } {
    const known = (id: string) => id === CURRENT || checkpoints.some((entry) => entry.id === id);
    const before = wipe.before !== undefined && known(wipe.before) ? wipe.before : (checkpoints.at(-1)?.id ?? CURRENT);

    return { before, after: known(wipe.after) ? wipe.after : CURRENT };
}

// id の絵の大きさ。チェックポイントはその大きさ、見つからなければ（現在なら）プロジェクトの大きさ。
export function pictureSize(project: ProjectInfo, id: string): Size {
    const entry = project.checkpoints.find((checkpoint) => checkpoint.id === id) ?? project;

    return { width: entry.width, height: entry.height };
}
