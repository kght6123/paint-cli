import { CURRENT } from './viewer.ts';

export type WipeState = {
    readonly open: boolean;
    readonly before: string | undefined;
    readonly after: string;
    readonly ratio: number;
};

export type WipeAction =
    | { readonly type: 'toggle' }
    | { readonly type: 'before'; readonly id: string }
    | { readonly type: 'after'; readonly id: string }
    | { readonly type: 'ratio'; readonly ratio: number };

const KEY_STEP = 0.05;

export const INITIAL_WIPE: WipeState = { open: false, before: undefined, after: CURRENT, ratio: 0.5 };

function clamp(ratio: number): number {
    return Math.min(1, Math.max(0, ratio));
}

export function wipeReducer(state: WipeState, action: WipeAction): WipeState {
    switch (action.type) {
        case 'toggle':
            return { ...state, open: !state.open };
        case 'before':
            return action.id === state.before ? state : { ...state, before: action.id };
        case 'after':
            return action.id === state.after ? state : { ...state, after: action.id };
        case 'ratio': {
            const ratio = clamp(action.ratio);

            return ratio === state.ratio ? state : { ...state, ratio };
        }
    }
}

export function pointerRatio(clientX: number, left: number, width: number): number {
    return width > 0 ? clamp((clientX - left) / width) : 0.5;
}

export function keyRatio(key: string, ratio: number): number | undefined {
    const moves: Record<string, number> = {
        ArrowLeft: ratio - KEY_STEP,
        ArrowRight: ratio + KEY_STEP,
        Home: 0,
        End: 1,
    };

    return moves[key];
}
