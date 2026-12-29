// 見本（story）を 1 つ撮影し、見た目の指紋を作る部品。ブラウザ（Playwright の Chromium）で開く。
// pr-ui-review スキルの capture.mjs の shoot と visualHash を、型を付けて .mts にしたもの。

// createHash はハッシュ（中身から作る短い指紋のような値）を作る関数。同じ画像なら同じ値になる。
import { createHash } from 'node:crypto';
// import type は、型だけを読み込む（実行するときは消える）。Browser と Page は、ブラウザと、開いたタブの型。
import type { Browser, Page } from 'playwright';

// 動きを止める CSS。アニメーションや点滅するカーソルで、撮るたびに画像が変わるのを防ぐ。
const FREEZE_CSS = `*, *::before, *::after {
  animation-duration: 0s !important; animation-delay: 0s !important; animation-iteration-count: 1 !important;
  transition-duration: 0s !important; transition-delay: 0s !important; caret-color: transparent !important;
}`;

// 時計を止める日時。「3 日前」のような相対の日付が、撮るたびに変わらないようにする。
const FIXED_TIME = new Date('2026-01-01T09:00:00+09:00');
// Storybook の描画（play 関数も含む）が終わったことを表す段階の名前（Storybook 8 以降の StoryRender.phase）。
const DONE_PHASES = ['completed', 'finished', 'errored', 'aborted'];
// 撮り直す最大の回数と、撮り直す間の待ち（ミリ秒）。
const MAX_SHOTS = 8;
const SHOT_INTERVAL = 200;

// ブラウザの window に Storybook が付ける目印の型。? は、あってもなくてもよい項目。
// A & B は、A と B の両方の項目を持つ型（交差型）。Window は、ブラウザの window の型。
type PreviewWindow = Window & { __STORYBOOK_PREVIEW__?: { currentRender?: { phase?: string } } };

// 標準出力に 1 行出す（console.log は使わない決まり）。
// : void は、値を返さない関数の型。
function log(text: string): void {
    process.stdout.write(`${text}\n`);
}

// sha256 の 16 進数の文字を作る。digest('hex') で 0-9a-f の文字にする。
// Uint8Array は、バイト（0〜255）の並びの型。Buffer も、その仲間。
export function sha256(data: Uint8Array): string {
    return createHash('sha256').update(data).digest('hex');
}

// Storybook の描画と play 関数が終わるまで待つ。最大 10 秒で時間切れ。古い Storybook などで値が無いときも、時間切れのあと撮影は続ける。
// Promise<void> は、「あとで終わる（値は無い）約束」。
async function waitForRender(page: Page, id: string): Promise<void> {
    // waitForFunction は「この関数が true を返すまで待つ」。関数はブラウザの中で動くので、外の変数は第 2 引数で渡す。
    await page
        .waitForFunction(
            // (done: string[]) => ... は、引数の型を書いたアロー関数。(window as PreviewWindow) は、window を PreviewWindow として扱う（as）。?. は、無ければ undefined。
            (done: string[]) =>
                done.includes((window as PreviewWindow).__STORYBOOK_PREVIEW__?.currentRender?.phase ?? ''),
            DONE_PHASES,
            { timeout: 10000, polling: 100 },
        )
        .catch(() => log(`::notice::描画の完了を確認できないまま撮影します ${id}`));
}

// ページ内のすべての <img> の読み込みと decode（画面に出せる形への変換）が終わるのを待つ。最大 5 秒で打ち切り、止まらないようにする。
async function waitForImages(page: Page): Promise<void> {
    await page.evaluate(() =>
        Promise.race([
            // document.images はページ内の <img> の一覧。[...x] で配列に変えて map を使えるようにする。
            Promise.all(
                [...document.images].map((img) =>
                    // complete は読み込みが終わったか。終わっていれば decode を待つ。まだなら load か error が起きるまで待つ。
                    img.complete
                        ? img.decode().catch(() => undefined)
                        : new Promise<void>((done) => {
                              img.addEventListener('load', () => done(), { once: true });
                              img.addEventListener('error', () => done(), { once: true });
                          }),
                ),
            ),
            new Promise((done) => setTimeout(done, 5000)),
        ]),
    );
}

// 画像が落ち着くまで撮り直す。続けて撮った 2 枚がまったく同じなら「落ち着いた」とみなす。
// play 関数のあとの通信（保存ボタンなど）が終わる前に撮ってしまうのを防ぐ。
// Promise<{ png: Buffer; unstable: boolean }> は、「あとでこの形の値が届く約束」。
async function settle(page: Page): Promise<{ png: Buffer; unstable: boolean }> {
    // Buffer | null は「バイトの並びか、null（まだ撮っていない）」。let は、あとで入れ直す名前。
    let previous: Buffer | null = null;
    for (let i = 0; i < MAX_SHOTS; i++) {
        // fullPage: true はスクロールしないと見えない所まで撮る。
        const png = await page.screenshot({ fullPage: true, animations: 'disabled', caret: 'hide' });
        // Buffer の equals は、バイトが 1 つ残らず同じかを比べる。
        if (previous?.equals(png)) return { png, unstable: false };
        previous = png;
        await page.waitForTimeout(SHOT_INTERVAL);
    }
    // 8 回撮っても落ち着かなければ、最後の 1 枚を使い、unstable の印を付ける。
    // previous as Buffer は、「ここでは必ず撮ってある」と型に伝える書き方。
    return { png: previous as Buffer, unstable: true };
}

// 1 つの見本を、毎回まっさらな利用者（context）で開いて、ページ全体の PNG を撮る。
// 戻り値は { png, unstable }。unstable は「何度撮っても画像が落ち着かなかった」印。
export async function shoot(
    browser: Browser,
    baseUrl: string,
    id: string,
): Promise<{ png: Buffer; unstable: boolean }> {
    // newContext は、クッキーや保存データが別々の利用者を作る。毎回作るので、base と head の間で保存データがもれない。
    // timezoneId と locale で、時刻と言語の表示を CI のマシンに関係なく日本にそろえる。
    const context = await browser.newContext({
        viewport: { width: 1280, height: 800 },
        deviceScaleFactor: 1,
        reducedMotion: 'reduce',
        timezoneId: 'Asia/Tokyo',
        locale: 'ja-JP',
    });
    // try { ... } finally { ... } は「途中でエラーが起きても、最後に必ず finally を動かす」書き方。context を必ず閉じる。
    try {
        // clock.setFixedTime は、Date.now() などが返す時刻を固定する。setTimeout などのタイマーは普通に進む。
        await context.clock.setFixedTime(FIXED_TIME);
        const page = await context.newPage();
        // encodeURIComponent で id を URL に安全に入れる。
        await page.goto(`${baseUrl}iframe.html?id=${encodeURIComponent(id)}&viewMode=story`, {
            waitUntil: 'networkidle',
            timeout: 30000,
        });
        await page.addStyleTag({ content: FREEZE_CSS });
        await waitForRender(page, id);
        // document.fonts.ready はフォントの読み込みが終わるのを待つ Promise。
        await page.evaluate(() => document.fonts.ready);
        await waitForImages(page);
        return await settle(page);
    } finally {
        await context.close();
    }
}

// 承認に使う「見た目の指紋」を作る。生の PNG のバイトではなく、
// 1/4 に縮めて、色を 16 段階に丸めた（>> 4）画素から作るので、文字のにじみ程度の揺れでは変わらない。
export async function visualHash(page: Page, png: Buffer): Promise<string> {
    // page.evaluate(関数, 引数) は、関数をブラウザの中で動かす。ここでは画像を canvas に縮めて描き、丸めた画素を返す。
    const data = await page.evaluate(async (base64: string) => {
        const img = new Image();
        // await new Promise(...) で画像の読み込みを待つ。
        await new Promise((ok, ng) => {
            img.onload = ok;
            img.onerror = ng;
            img.src = `data:image/png;base64,${base64}`;
        });
        // Math.ceil は小数点以下を切り上げる。最低 1 画素にする。
        const w = Math.max(1, Math.ceil(img.width / 4));
        const h = Math.max(1, Math.ceil(img.height / 4));
        const canvas = document.createElement('canvas');
        canvas.width = w;
        canvas.height = h;
        const ctx = canvas.getContext('2d');
        if (!ctx) throw new Error('canvas を使えません');
        // drawImage(img, x, y, 幅, 高さ) で縮めて描く。
        ctx.drawImage(img, 0, 0, w, h);
        // >> 4 は「2 進数で右に 4 けたずらす」。0〜255 の色を 0〜15 に丸める。Array.from(配列, 関数) で、普通の配列にして Node.js 側へ返す。
        return { w, h, px: Array.from(ctx.getImageData(0, 0, w, h).data, (v) => v >> 4) };
    }, png.toString('base64'));
    // 大きさも指紋に含める（大きさが違えば別の見た目）。Uint8Array.from で数の配列をバイト列にする。
    return sha256(Buffer.concat([Buffer.from(`${data.w}x${data.h}:`), Uint8Array.from(data.px)])).slice(0, 12);
}
