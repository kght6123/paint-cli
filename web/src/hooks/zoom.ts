// 拡大の状態。fit が true なら「画面に合わせた」状態（scale・x・y は使わない）。false なら、scale は絵の 1 画素を画面の何 px で出すか（1 が等倍、4 が 400%）、x と y は、真ん中からの移動（px）。readonly は、書き換えない印。
export type ZoomState = { readonly fit: boolean; readonly scale: number; readonly x: number; readonly y: number };

// 操作の種類（type の文字で見分けるユニオン。wipe.ts で説明済み）。fit は画面に合わせる、actual は等倍、zoomBy は factor 倍にする（px と py は、表示領域の真ん中から見た、倍率の中心の位置。fit は、いま画面に合わせたときの倍率）、pan は dx と dy だけ動かす。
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

// 倍率の上限（64 倍）。4 倍以上で、画素が見える表示（pixelated）にする。ホイールの回転 1（deltaY の 1）あたりの、倍率の指数の係数。
const MAX_SCALE = 64;
const PIXELATED_FROM = 4;
const WHEEL_STEP = 0.002;

// 最初の状態。画面に合わせている。
export const FIT: ZoomState = { fit: true, scale: 1, x: 0, y: 0 };

// 画面に合わせたときの倍率。表示領域の幅 ÷ 絵の幅 と、高さ ÷ 絵の高さ の、小さいほう（Math.min）。絵の大きさが 0 のときは、割り算をせず 1。
export function fitScale(boxWidth: number, boxHeight: number, width: number, height: number): number {
    return width > 0 && height > 0 ? Math.min(boxWidth / width, boxHeight / height) : 1;
}

// deltaMode は、deltaY の単位（WheelEvent.deltaMode）。0 は画素、1 は行、2 はページ。行は 16 画素、ページは 400 画素として、画素に換算する。deltaMode = 0 は、渡されなければ 0（引数の既定値）。[1, 16, 400][deltaMode] は、deltaMode 番目の倍率（画素 1、行 16、ページ 400）を引き、範囲外なら undefined なので ?? 1。
// Math.exp(x) は、e の x 乗。ホイールを上に回す（deltaY が負）と 1 より大きく、下に回すと 1 より小さい。同じ量を逆に回すと、掛けて 1 に戻る。
export function wheelFactor(deltaY: number, deltaMode = 0): number {
    return Math.exp(-deltaY * ([1, 16, 400][deltaMode] ?? 1) * WHEEL_STEP);
}

// 実際の倍率が 4 倍以上のとき、画素が見える表示。実際の倍率は、拡大しているときは scale、画面に合わせた状態のときは fit（表示領域と絵の大きさで決まる倍率。fitScale）。
export function isPixelated(zoom: ZoomState, fit: number): boolean {
    return (zoom.fit ? fit : zoom.scale) >= PIXELATED_FROM;
}

// 画面に合わせていれば、その文字。そうでなければ、倍率を % にした文字（Math.round は四捨五入）。
export function zoomLabel(zoom: ZoomState): string {
    return zoom.fit ? '画面に合わせる' : `${Math.round(zoom.scale * 100)}%`;
}

// reducer は、いまの状態と操作から、次の状態を返す関数（viewer.ts で説明済み）。switch と case は wipe.ts で説明済み。
// zoomBy: 倍率の元（base）は、画面に合わせた状態なら action.fit、そうでなければいまの倍率。新しい倍率は、base × factor を上限に収めたもの。上限は、64 倍、いまの画面に合わせた倍率（action.fit）、いまの倍率（base）の最大（小さい絵は、最初から 64 倍より大きく見えるので、拡大して 64 倍に縮めない）。倍率の下限は、画面に合わせた倍率（action.fit）と 1 の小さいほう（Math.max で、下限より小さくしない）。大きい絵（fit が 1 以下）は、下限まで縮めたら、画面に合わせた状態（FIT）に戻す。小さい絵（fit が 1 より大きい）は、下限が等倍（1）で、そこで止める（FIT に戻すと、縮めたのに大きくなって、跳ぶため）。倍率が変わらなければ、同じ state を返す（描き直さない）。
// 中心の点が動かないよう、移動量を x = px - (px - いまの x) × 新しい倍率 ÷ base と決める（カーソルの下の絵の点が、拡大しても同じ場所に残る）。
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
            // Math.max(a, b, c) は、いちばん大きい値。Math.min(a, b) は、小さいほう。内側の Math.max(MAX_SCALE, action.fit, base) が上限、外側の Math.max(下限, Math.min(上限, 拡大した倍率)) が、下限と上限の間に収める計算。
            const scale = Math.max(
                Math.min(action.fit, 1),
                Math.min(Math.max(MAX_SCALE, action.fit, base), base * action.factor),
            );
            if (scale <= action.fit && action.fit <= 1) return FIT;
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
