// 2 枚の PNG（base と head）を、ブラウザの中の canvas（絵を描ける板）で見比べる部品。
// pr-ui-review スキルの capture.mjs の compare を、型を付け、60 行までの小さな 3 つの手順に分けて .mts にしたもの。
// ブラウザの中の関数は、外の変数を使えない。手順の間で渡す canvas は、window の __uiReview に置く。

import type { Page } from 'playwright';

// 1 色（R・G・B・A のどれか）の差がこれ以下なら「同じ」とみなす。PNG は劣化しない画像なので、丸めの誤差（1〜2）だけを許す。細い枠や文字の、わずかな色の変化は、違いとして見つける（以前の 16 は、広すぎて見逃した）。
const TOLERANCE = 2;

// 見比べの結果。違う画素の数と割合、画像（data:image/jpeg の文字）。片方しか無いときの数は null。
export type Comparison = {
    diffPixels: number | null;
    diffRatio: number | null;
    base: string | null;
    head: string | null;
    diff: string | null;
};

// 手順の間で、window に置いておく canvas。base と head は大きい方にそろえて描いたもの、diff は違う画素を赤で塗ったもの。
type Stash = { base: HTMLCanvasElement; head: HTMLCanvasElement; diff?: HTMLCanvasElement };
type StashWindow = Window & { __uiReview?: Stash };

// 2 枚の大きさ。w と h はそろえた大きさ、bw と bh は base、hw と hh は head。
type Sizes = { w: number; h: number; bw: number; bh: number; hw: number; hh: number };

// 手順 1: 2 枚を canvas に描いて window に置き、大きさを返す。余白は白で塗ってから絵を置く（サイズ違いの画像を同じ大きさにそろえるため）。
async function prepare(page: Page, base: string, head: string): Promise<Sizes> {
    return page.evaluate(
        async ({ b, h }) => {
            // 画像を読み込む小さな関数。onload で読み込み完了を待つ。
            const load = (src: string) =>
                new Promise<HTMLImageElement>((ok, ng) => {
                    const img = new Image();
                    img.onload = () => ok(img);
                    img.onerror = ng;
                    img.src = src;
                });
            const [bi, hi] = await Promise.all([
                load(`data:image/png;base64,${b}`),
                load(`data:image/png;base64,${h}`),
            ]);
            // Math.max で大きい方の幅・高さにそろえる。
            const w = Math.max(bi.width, hi.width);
            const h2 = Math.max(bi.height, hi.height);
            const draw = (img: HTMLImageElement) => {
                const c = document.createElement('canvas');
                c.width = w;
                c.height = h2;
                const ctx = c.getContext('2d');
                if (!ctx) throw new Error('canvas を使えません');
                ctx.fillStyle = '#fff';
                ctx.fillRect(0, 0, w, h2);
                ctx.drawImage(img, 0, 0);
                return c;
            };
            (window as StashWindow).__uiReview = { base: draw(bi), head: draw(hi) };
            return { w, h: h2, bw: bi.width, bh: bi.height, hw: hi.width, hh: hi.height };
        },
        { b: base, h: head },
    );
}

// 手順 2: 画素ごとに見比べ、違う画素を赤で塗った差分の canvas を window に置いて、違う画素の数を返す。
// 差分画像は、head を薄く（透明度 0.25）描いた上に、違う画素を赤（R=255, G=0, B=0, 不透明）で塗る。
async function paintDiff(page: Page, sizes: Sizes): Promise<number> {
    return page.evaluate(
        ({ s, tol }) => {
            const stash = (window as StashWindow).__uiReview;
            if (!stash) throw new Error('手順 1 が終わっていません');
            // getImageData で画素の色（R,G,B,A が 4 つずつ並んだ配列）を取り出す。
            const read = (c: HTMLCanvasElement) => c.getContext('2d')?.getImageData(0, 0, s.w, s.h).data;
            const bd = read(stash.base);
            const hd = read(stash.head);
            const diff = document.createElement('canvas');
            diff.width = s.w;
            diff.height = s.h;
            const dctx = diff.getContext('2d');
            if (!bd || !hd || !dctx) throw new Error('canvas を使えません');
            dctx.fillStyle = '#fff';
            dctx.fillRect(0, 0, s.w, s.h);
            dctx.globalAlpha = 0.25;
            dctx.drawImage(stash.head, 0, 0);
            dctx.globalAlpha = 1;
            const out = dctx.getImageData(0, 0, s.w, s.h);
            let count = 0;
            // 画素ごとに見比べる。i は 4 ずつ進む（1 画素 = R,G,B,A の 4 つ）。
            for (let i = 0; i < bd.length; i += 4) {
                const x = (i / 4) % s.w;
                const y = Math.floor(i / 4 / s.w);
                // 片方の画像の外（そろえるために足した余白）は「違う」として数える。
                const outside = x >= s.bw || y >= s.bh || x >= s.hw || y >= s.hh;
                const differ = outside || [0, 1, 2, 3].some((k) => Math.abs((bd[i + k] ?? 0) - (hd[i + k] ?? 0)) > tol);
                if (differ) {
                    count++;
                    out.data.set([255, 0, 0, 255], i);
                }
            }
            dctx.putImageData(out, 0, 0);
            stash.diff = diff;
            return count;
        },
        { s: sizes, tol: TOLERANCE },
    );
}

// 手順 3: window に置いた 3 枚の canvas を、JPEG（data URI）にして返す。
async function exportJpegs(page: Page): Promise<{ base: string; head: string; diff: string }> {
    return page.evaluate(() => {
        const stash = (window as StashWindow).__uiReview;
        if (!stash?.diff) throw new Error('手順 2 が終わっていません');
        const toJpeg = (c: HTMLCanvasElement) => c.toDataURL('image/jpeg', 0.75);
        return { base: toJpeg(stash.base), head: toJpeg(stash.head), diff: toJpeg(stash.diff) };
    });
}

// 片方しか無いとき、ある方だけを JPEG にして返す。
async function singleJpeg(page: Page, png: string): Promise<string> {
    return page.evaluate(async (b: string) => {
        const img = new Image();
        await new Promise((ok, ng) => {
            img.onload = ok;
            img.onerror = ng;
            img.src = `data:image/png;base64,${b}`;
        });
        const c = document.createElement('canvas');
        c.width = img.width;
        c.height = img.height;
        const ctx = c.getContext('2d');
        if (!ctx) throw new Error('canvas を使えません');
        ctx.fillStyle = '#fff';
        ctx.fillRect(0, 0, c.width, c.height);
        ctx.drawImage(img, 0, 0);
        return c.toDataURL('image/jpeg', 0.75);
    }, png);
}

// base と head の PNG を見比べる。片方が null（片方しか無い）なら、ある方だけを JPEG にして返す。
export async function compare(page: Page, basePng: Buffer | null, headPng: Buffer | null): Promise<Comparison> {
    if (!basePng || !headPng) {
        const only = basePng ?? headPng;
        if (!only) throw new Error('比べる画像がありません');
        const jpg = await singleJpeg(page, only.toString('base64'));
        return {
            diffPixels: null,
            diffRatio: null,
            base: basePng ? jpg : null,
            head: headPng ? jpg : null,
            diff: null,
        };
    }
    const sizes = await prepare(page, basePng.toString('base64'), headPng.toString('base64'));
    const count = await paintDiff(page, sizes);
    // 違いが無ければ画像は作らない（埋め込む量を減らす）。
    if (count === 0) return { diffPixels: 0, diffRatio: 0, base: null, head: null, diff: null };
    return { diffPixels: count, diffRatio: count / (sizes.w * sizes.h), ...(await exportJpegs(page)) };
}
