import { contrastRatio } from '../hooks/contrast.ts';
import type { Rgb } from '../hooks/contrast.ts';

// ブラウザの 1 画素の canvas に、色を重ねて塗って、重なった結果の色を読む。CSS の色の書き方（rgb()・color()・oklab() など）は、canvas の fillStyle がそのまま読める。
function paint(layers: ReadonlyArray<{ color: string; alpha: number }>): Rgb {
    const context = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
    if (context === null) throw new Error('canvas を使えません');
    context.canvas.width = 1;
    context.canvas.height = 1;
    context.fillStyle = '#ffffff';
    context.fillRect(0, 0, 1, 1);
    for (const layer of layers) {
        context.globalAlpha = layer.alpha;
        context.fillStyle = layer.color;
        context.fillRect(0, 0, 1, 1);
    }
    const [red = 0, green = 0, blue = 0] = context.getImageData(0, 0, 1, 1).data;

    return [red, green, blue];
}

/** 要素の、見えている文字の色と背景の色（祖先の背景の上に重ねた色）と、その明るさの比。ブラウザの computed style から読む（hover などの状態も反映される） */
export function readability(element: HTMLElement): { text: Rgb; background: Rgb; ratio: number } {
    const chain: HTMLElement[] = [];
    for (let node: HTMLElement | null = element; node !== null; node = node.parentElement) {
        chain.unshift(node);
    }
    const backgrounds = chain.map((node) => {
        const style = getComputedStyle(node);

        return { color: style.backgroundColor, alpha: Number(style.opacity) };
    });
    const style = getComputedStyle(element);
    const background = paint(backgrounds);
    const text = paint([...backgrounds, { color: style.color, alpha: Number(style.opacity) }]);

    return { text, background, ratio: contrastRatio(text, background) };
}

/** state（hover か focus-visible）のときの、文字と背景の色と明るさの比。userEvent では本物の :hover が付かないので、スタイルシートの `:state` の規則を、目印のクラスに替えた写しを一時的に足して、同じ規則を要素に当てる（Tailwind v4 の入れ子の `&:hover { }` もそのまま写せる） */
export function readabilityIn(element: HTMLElement, state: 'hover' | 'focus-visible') {
    const marker = `paint-state-${state}`;
    const rules = [...document.styleSheets].flatMap((sheet) => [...sheet.cssRules].map((rule) => rule.cssText));
    const style = document.createElement('style');
    style.textContent = rules
        .filter((text) => text.includes(`:${state}`))
        .map((text) => text.replaceAll(`:${state}`, `.${marker}`))
        .join('\n');
    document.head.append(style);
    element.classList.add(marker);
    const result = readability(element);
    element.classList.remove(marker);
    style.remove();

    return result;
}
