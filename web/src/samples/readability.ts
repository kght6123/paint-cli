// import type は型だけを読む。{ contrastRatio } は、名前を指定して読む。
import { contrastRatio } from '../hooks/contrast.ts';
import type { Rgb } from '../hooks/contrast.ts';

// ブラウザの 1 画素の canvas に、色を重ねて塗って、重なった結果の色を読む。CSS の色の書き方（rgb()・color()・oklab() など）は、canvas の fillStyle がそのまま読める。
// ReadonlyArray<{ color: string; alpha: number }> は、「色の文字と透明度」を持つオブジェクトの、書き換えない並び。
function paint(layers: ReadonlyArray<{ color: string; alpha: number }>): Rgb {
    const context = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
    // context が null（canvas を使えない）なら、throw で、エラーを投げて止める。以降は、TypeScript が、context が null でないと分かる。
    if (context === null) throw new Error('canvas を使えません');
    context.canvas.width = 1;
    context.canvas.height = 1;
    context.fillStyle = '#ffffff';
    context.fillRect(0, 0, 1, 1);
    // for (const x of 並び) は、並びを 1 つずつ取り出して繰り返す。globalAlpha は、これから塗る色の透明度。fillRect(x, y, 幅, 高さ) は、四角を塗る（今は 1 画素）。下の色の上に、順に重ねて塗られる。
    for (const layer of layers) {
        context.globalAlpha = layer.alpha;
        context.fillStyle = layer.color;
        context.fillRect(0, 0, 1, 1);
    }
    // getImageData(0, 0, 1, 1).data は、1 画素の赤・緑・青・透明度の 4 つの数。[red = 0, ...] は、先頭から名前に分け、無ければ 0 を入れる（分割代入と既定値）。
    const [red = 0, green = 0, blue = 0] = context.getImageData(0, 0, 1, 1).data;

    return [red, green, blue];
}

/** 要素の、見えている文字の色と背景の色（祖先の背景の上に重ねた色）と、その明るさの比。ブラウザの computed style から読む（hover などの状態も反映される） */
// 要素全体にかかる opacity を、背景と文字に別々にかけて重ねるので、押せないボタンのような半透明の要素の値は、おおよその値（本物は、要素全体を 1 回で重ねる）。
export function readability(element: HTMLElement): { text: Rgb; background: Rgb; ratio: number } {
    // HTMLElement[] は、要素の並び。for (let node ...; node !== null; node = node.parentElement) は、要素から親へ、無くなるまで上る繰り返し。unshift は、並びの先頭に足す（外側の祖先が先頭になる）。
    const chain: HTMLElement[] = [];
    for (let node: HTMLElement | null = element; node !== null; node = node.parentElement) {
        chain.unshift(node);
    }
    // getComputedStyle(要素) は、ブラウザが決めた、最終の見た目（hover などの状態も入る）。style.opacity は、要素全体の透明度（押せないボタンの opacity-50 が 0.5）。Number(文字) は数にする。
    const backgrounds = chain.map((node) => {
        const style = getComputedStyle(node);

        return { color: style.backgroundColor, alpha: Number(style.opacity) };
    });
    const style = getComputedStyle(element);
    const background = paint(backgrounds);
    const text = paint([...backgrounds, { color: style.color, alpha: Number(style.opacity) }]);

    // { text, background, ratio: ... } は、項目名と変数名が同じものを省いて書くオブジェクト。
    return { text, background, ratio: contrastRatio(text, background) };
}

/** state（hover か focus-visible）のときの、文字と背景の色と明るさの比。userEvent では本物の :hover が付かないので、スタイルシートの `:state` の規則を、目印のクラスに替えた写しを一時的に足して、同じ規則を要素に当てる（Tailwind v4 の入れ子の `&:hover { }` もそのまま写せる） */
// 'hover' | 'focus-visible' は、この 2 つの文字のどちらかだけを許す型。
export function readabilityIn(
    element: HTMLElement,
    state: 'hover' | 'focus-visible',
    // measure は、測る関数を受ける引数。(target: HTMLElement) => X は、「要素を受けて X を返す関数」の型。ReturnType<typeof readability> は、readability の戻り値の型をそのまま使う。= readability は、渡されなければ readability を使う（引数の既定値。テストが、例外を投げる関数に差し替える）。
    measure: (target: HTMLElement) => ReturnType<typeof readability> = readability,
) {
    const marker = `paint-state-${state}`;
    // [...x] は、並びのようなものを配列に広げる。flatMap は、各スタイルシートの規則の並びを 1 本につなぐ。rule.cssText は、規則を CSS の文字にしたもの（入れ子の規則も中に入る）。
    const rules = [...document.styleSheets].flatMap((sheet) => [...sheet.cssRules].map((rule) => rule.cssText));
    const style = document.createElement('style');
    // .filter で `:hover` を含む規則だけに絞り、replaceAll で `:hover` を `.目印` に置き換える（クラスなので、要素に付ければ、同じ規則が当たる）。join('\n') は、改行でつなぐ。document.head.append(要素) は、<head> に足す。classList.add / remove は、クラスを付ける・外す。
    style.textContent = rules
        .filter((text) => text.includes(`:${state}`))
        .map((text) => text.replaceAll(`:${state}`, `.${marker}`))
        .join('\n');
    // try { ... } finally { ... } は、try の中で例外が出ても、return しても、最後に finally の中を必ず動かす。目印のクラスと style を、どんなときも外す。
    try {
        document.head.append(style);
        element.classList.add(marker);

        // return は、finally を動かしてから、値を返す。
        return measure(element);
    } finally {
        element.classList.remove(marker);
        style.remove();
    }
}
