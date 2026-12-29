// 画面の差分の撮影（scripts/ui-review/shoot.mts）の E2E。本物の Chromium で、小さな偽の Storybook を撮る。CI の e2e ジョブだけで流す（check.sh には入れない）。
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium } from 'playwright';
import type { Browser } from 'playwright';
import { afterAll, beforeAll, expect, test } from 'vitest';
import { shoot, visualHash } from '../scripts/ui-review/shoot.mts';
import { serve } from '../scripts/ui-review/static-server.mts';
import type { Served } from '../scripts/ui-review/static-server.mts';

// 偽の iframe.html。?id= の色の四角を出し、今の時刻（Date.now）も文字で出す（時計が止まっていなければ、撮るたびに変わる）。window.__STORYBOOK_PREVIEW__ は、描画が終わったことを伝える本物の Storybook の目印。
const IFRAME = `<!doctype html><body><script>
window.__STORYBOOK_PREVIEW__ = { currentRender: { phase: 'completed' } };
const colors = { red: '#f00', blue: '#00f' };
const id = new URLSearchParams(location.search).get('id');
document.body.innerHTML = '<div style="width:100px;height:50px;background:' + colors[id] + '"></div><p>' + Date.now() + '</p>';
</script></body>`;

// let は、あとで入れ直す名前。ブラウザと偽の Storybook は、全テストで 1 つを使い回す（beforeAll で作り、afterAll で片付ける）。
let browser: Browser;
let root: string;
let served: Served | null;

beforeAll(async () => {
    root = mkdtempSync(join(tmpdir(), 'paint-ui-shoot-'));
    mkdirSync(root, { recursive: true });
    writeFileSync(join(root, 'index.json'), '{}');
    writeFileSync(join(root, 'iframe.html'), IFRAME);
    served = await serve(root);
    browser = await chromium.launch();
});

afterAll(async () => {
    await browser.close();
    await served?.close();
    rmSync(root, { force: true, recursive: true });
});

function url(): string {
    if (!served) throw new Error('サーバーが無い');
    return served.url;
}

test('同じ見本を 2 回撮ると、時計が止まっているので同じ画像で、落ち着いた印が付く', async () => {
    const first = await shoot(browser, url(), 'red');
    await new Promise((resolve) => setTimeout(resolve, 50));
    const second = await shoot(browser, url(), 'red');

    expect(first.unstable).toBe(false);
    expect(first.png.equals(second.png)).toBe(true);
    // PNG の先頭の 8 バイト（89 50 4E 47 ...）は、PNG の印。
    expect(first.png.subarray(1, 4).toString()).toBe('PNG');
});

test('見た目の指紋は、同じ画像なら同じ 12 文字で、色が違えば別の値になる', async () => {
    const page = await browser.newPage();
    const red = (await shoot(browser, url(), 'red')).png;
    const blue = (await shoot(browser, url(), 'blue')).png;

    const [redHash, redAgain, blueHash] = [
        await visualHash(page, red),
        await visualHash(page, red),
        await visualHash(page, blue),
    ];
    await page.close();

    expect(redHash).toMatch(/^[0-9a-f]{12}$/);
    expect(redAgain).toBe(redHash);
    expect(blueHash).not.toBe(redHash);
});
