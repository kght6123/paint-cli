export type ZoomState = { readonly fit: boolean; readonly scale: number; readonly x: number; readonly y: number };

export type ZoomAction =
    | { readonly type: 'fit' }
    | { readonly type: 'actual' }
    | {
          readonly type: 'zoomBy';
          readonly factor: number;
          readonly px: number;
          readonly py: number;
          readonly fit: number;
      }
    | { readonly type: 'pan'; readonly dx: number; readonly dy: number };

const MAX_SCALE = 64;
const PIXELATED_FROM = 4;
const WHEEL_STEP = 0.002;

export const FIT: ZoomState = { fit: true, scale: 1, x: 0, y: 0 };

export function fitScale(boxWidth: number, boxHeight: number, width: number, height: number): number {
    return width > 0 && height > 0 ? Math.min(boxWidth / width, boxHeight / height) : 1;
}

export function wheelFactor(deltaY: number): number {
    return Math.exp(-deltaY * WHEEL_STEP);
}

export function isPixelated(zoom: ZoomState): boolean {
    return !zoom.fit && zoom.scale >= PIXELATED_FROM;
}

export function zoomLabel(zoom: ZoomState): string {
    return zoom.fit ? '画面に合わせる' : `${Math.round(zoom.scale * 100)}%`;
}

export function zoomReducer(state: ZoomState, action: ZoomAction): ZoomState {
    switch (action.type) {
        case 'fit':
            return FIT;
        case 'actual':
            return { fit: false, scale: 1, x: 0, y: 0 };
        case 'pan':
            return state.fit ? state : { ...state, x: state.x + action.dx, y: state.y + action.dy };
        case 'zoomBy': {
            const base = state.fit ? action.fit : state.scale;
            const scale = Math.min(MAX_SCALE, base * action.factor);
            if (scale <= action.fit) return FIT;
            if (scale === base) return state;
            const from = state.fit ? FIT : state;

            return {
                fit: false,
                scale,
                x: action.px - ((action.px - from.x) * scale) / base,
                y: action.py - ((action.py - from.y) * scale) / base,
            };
        }
    }
}
