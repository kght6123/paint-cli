// 画面の差分の見比べ（scripts/ui-review/compare.mts）の E2E。本物の Chromium で、色つきの小さな PNG を見比べる。CI の e2e ジョブだけで流す（check.sh には入れない）。
import { afterAll, beforeAll, expect, test } from 'vitest';
import { chromium } from 'playwright';
import type { Browser, Page } from 'playwright';
import { compare } from '../scripts/ui-review/compare.mts';

// let は、あとで入れ直す名前。ブラウザは全テストで 1 つを使い回す。
let browser: Browser;
let page: Page;

beforeAll(async () => {
    browser = await chromium.launch();
    page = await browser.newPage();
});

afterAll(async () => {
    await browser.close();
});

// 指定の色と大きさの四角を、PNG で撮る。
async function square(color: string, width: number, height: number): Promise<Buffer> {
    const shot = await browser.newPage({ viewport: { width, height } });
    await shot.setContent(
        `<body style="margin:0"><div style="width:${width}px;height:${height}px;background:${color}"></div></body>`,
    );
    const png = await shot.screenshot();
    await shot.close();
    return png;
}

test('同じ画像どうしは、違う画素が 0 で、画像は作らない', async () => {
    const red = await square('#f00', 20, 10);

    const result = await compare(page, red, red);

    expect(result).toEqual({ diffPixels: 0, diffRatio: 0, base: null, head: null, diff: null });
});

test('色が違う画像は、全部の画素が違いになり、3 枚の JPEG を返す', async () => {
    const result = await compare(page, await square('#f00', 20, 10), await square('#00f', 20, 10));

    expect(result.diffPixels).toBe(200);
    expect(result.diffRatio).toBe(1);
    expect(result.diff?.startsWith('data:image/jpeg;base64,')).toBe(true);
    expect(result.base?.startsWith('data:image/jpeg;base64,')).toBe(true);
});

test('色の差が許す幅（16）以内なら、同じとみなす', async () => {
    const result = await compare(
        page,
        await square('rgb(100,100,100)', 20, 10),
        await square('rgb(110,100,100)', 20, 10),
    );

    expect(result.diffPixels).toBe(0);
});

test('大きさが違うと、はみ出した画素も違いに数える', async () => {
    const result = await compare(page, await square('#f00', 20, 10), await square('#f00', 20, 20));

    expect(result.diffPixels).toBe(200);
});

test('片方しか無いときは、ある方だけ JPEG にして、違う画素は null にする', async () => {
    const red = await square('#f00', 20, 10);

    const added = await compare(page, null, red);
    const removed = await compare(page, red, null);

    expect(added.diffPixels).toBeNull();
    expect(added.base).toBeNull();
    expect(added.head?.startsWith('data:image/jpeg;base64,')).toBe(true);
    expect(removed.head).toBeNull();
    expect(removed.base?.startsWith('data:image/jpeg;base64,')).toBe(true);
});
