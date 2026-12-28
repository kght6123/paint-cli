// 色は、赤・緑・青（0〜255）の 3 つ。Rgba は、4 つ目が透明度（0 が透明、1 が不透明）。
export type Rgb = readonly [number, number, number];
export type Rgba = readonly [number, number, number, number];

// 1 つの色の成分（0〜255）を、明るさの計算に使う値（0〜1）にする。WCAG の式: 0.04045 以下は 12.92 で割り、それより上は ((v + 0.055) / 1.055) の 2.4 乗。
function linear(channel: number): number {
    const value = channel / 255;

    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
}

// 色の明るさ（相対輝度）。赤・緑・青に、目に見える強さの重み（0.2126・0.7152・0.0722）を掛けて足す。
function luminance([red, green, blue]: Rgb): number {
    return 0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue);
}

/** 2 つの色の明るさの比（1〜21）。文字と背景は 4.5 以上で読める（WCAG の AA） */
export function contrastRatio(first: Rgb, second: Rgb): number {
    const [light, dark] = [luminance(first), luminance(second)].sort((a, b) => b - a);

    return ((light ?? 0) + 0.05) / ((dark ?? 0) + 0.05);
}

/** 半透明の色 top を、不透明な背景 bottom に重ねた色。成分ごとに、top × 透明度 + bottom × (1 - 透明度)（四捨五入） */
export function overColor([red, green, blue, alpha]: Rgba, bottom: Rgb): Rgb {
    const mix = (top: number, under: number) => Math.round(top * alpha + under * (1 - alpha));

    return [mix(red, bottom[0]), mix(green, bottom[1]), mix(blue, bottom[2])];
}
