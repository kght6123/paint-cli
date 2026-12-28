// playwright は、本物のブラウザを動かすライブラリ（Storybook のテストと同じ版）。chromium.launch() は、Chromium を、画面を出さずに起動する。Browser と Page は、ブラウザと、開いたタブの型。
import { existsSync } from 'node:fs';
import { chromium } from 'playwright';
import type { Browser, Locator, Page } from 'playwright';
// vitest の beforeAll / afterAll は、全テストの前・後に 1 回、afterEach は、各テストのあとに動く。test は 1 つのテスト（名前は日本語）、expect は「こうなるはず」の確かめ。
import { afterAll, afterEach, beforeAll, expect, test } from 'vitest';
import { contrastRatio } from '../src/hooks/contrast.ts';
import { startServe } from './harness.ts';
import type { Served } from './harness.ts';

// 色は RGBA（赤・緑・青・透明度の 0〜255）。BLUE は、準備で作った絵の色、ORANGE は、paint fill で塗る #e0a23a。
const BLUE = [40, 90, 200, 255];
const ORANGE = [224, 162, 58, 255];

// let は、あとで入れ直す変数。Served | undefined は「Served か、まだ無い」。ブラウザは全テストで 1 つを使い回し、paint serve はテストごとに作って、あとで止める。
let browser: Browser;
let served: Served | undefined;
const pages: Page[] = [];

beforeAll(async () => {
    browser = await chromium.launch();
});

afterAll(async () => {
    await browser.close();
});

// afterEach の関数は、テストの情報（task）を受け取る。失敗したテストでは、paint serve の標準エラーを出す（process.stderr.write は、標準エラーへ書く）。開いたタブを全部閉じ（pages.splice(0) は、配列の中身を全部取り出して空にする）、paint serve を止める。
afterEach(async ({ task }) => {
    if (task.result?.state === 'fail') process.stderr.write(`${served?.stderr() ?? ''}\n`);
    await Promise.all(pages.splice(0).map((page) => page.close()));
    await served?.stop();
    served = undefined;
});

// テストごとに、新しい paint serve を起動し、新しいタブ（幅 1100、高さ 700）で開く。await は、約束の結果を待つ。{ page, served } は、名前と値が同じ項目のオブジェクト（省略）。
async function open(): Promise<{ page: Page; served: Served }> {
    served = await startServe();
    const page = await browser.newPage({ viewport: { width: 1100, height: 700 } });
    pages.push(page);
    await page.goto(served.url);

    return { page, served };
}

// 絵の 1 画素の色を読む。page.getByRole('img', { name }) は、役割と名前で探す（Storybook と同じ）。image.evaluate(関数, 引数) は、その関数を、ブラウザの中で動かす（関数は、外の変数を使えない。第 2 引数で渡す）。
// ブラウザの中では、絵を <canvas> に描き、getImageData(x, y, 1, 1).data（RGBA の 4 つの数）を読む。element.decode() は、絵が読み込まれるのを待つ。a ?? 0 は、無ければ 0（型を満たすため）。Array.from(...) は、並びを配列にする。
async function pixel(page: Page, name: string, x: number, y: number): Promise<number[]> {
    const image = page.getByRole('img', { name });

    return image.evaluate(
        async (element: HTMLImageElement, point: number[]) => {
            await element.decode();
            const canvas = document.createElement('canvas');
            canvas.width = element.naturalWidth;
            canvas.height = element.naturalHeight;
            const context = canvas.getContext('2d');
            context?.drawImage(element, 0, 0);

            return Array.from(context?.getImageData(point[0] ?? 0, point[1] ?? 0, 1, 1).data ?? []);
        },
        [x, y],
    );
}

// ホイールの 1 回は、page.mouse.wheel(横, 縦)。縦が負だと上に回す（拡大）。boundingBox() は、画面上の位置と大きさ。toBeGreaterThan は「より大きい」、toBeCloseTo(値, 桁) は、近い値。
test('開く: 現在の絵が見え、その画素が元の色', async () => {
    const { page } = await open();

    await page.getByRole('img', { name: '現在の絵' }).waitFor();
    expect(await pixel(page, '現在の絵', 50, 35)).toEqual(BLUE);
});

// 画面が描かれるのを待つ（expect.poll は、値が期待どおりになるまで繰り返し調べる）。width は、絵の幅（画面上）を返す小さな関数。
async function width(image: Locator): Promise<number> {
    return (await image.boundingBox())?.width ?? 0;
}

// ホイールの 1 回は、page.mouse.wheel(横, 縦)。縦が負だと上に回す（拡大）。boundingBox() は、画面上の位置と大きさ。toBeGreaterThan は「より大きい」、toBeCloseTo(値, 桁) は、近い値。getComputedStyle(要素).imageRendering は、描かれた結果の image-rendering。
// page.mouse.down() と up() は、ボタンを押す・離す、move の steps は、途中の位置を何回に分けて動かすか。どの確かめも expect.poll で、描き直しを待つ。
test('拡大する: ホイールで拡大して画素が見える表示になり、ドラッグで動き、画面に合わせると戻る', async () => {
    const { page } = await open();
    const image = page.getByRole('img', { name: '現在の絵' });
    await expect.poll(() => width(image)).toBeGreaterThan(0);
    const fit = await image.boundingBox();
    const cx = (fit?.x ?? 0) + (fit?.width ?? 0) / 2;
    const cy = (fit?.y ?? 0) + (fit?.height ?? 0) / 2;
    await page.mouse.move(cx, cy);

    await page.mouse.wheel(0, -300);
    await expect.poll(() => image.evaluate((element) => getComputedStyle(element).imageRendering)).toBe('pixelated');
    await expect.poll(() => width(image)).toBeGreaterThan((fit?.width ?? 0) + 1);
    const zoomed = await image.boundingBox();

    await page.mouse.down();
    await page.mouse.move(cx + 60, cy, { steps: 4 });
    await page.mouse.up();
    await expect.poll(async () => ((await image.boundingBox())?.x ?? 0) - (zoomed?.x ?? 0)).toBeCloseTo(60, 0);

    await page.getByRole('button', { name: '画面に合わせる' }).click();
    await expect.poll(() => width(image)).toBeCloseTo(fit?.width ?? 0, 0);
});

test('履歴を切り替える: 選ぶと、その時点の絵に替わり、現在を選ぶと戻る', async () => {
    const { page, served } = await open();
    await page.getByRole('img', { name: '現在の絵' }).waitFor();

    served.run('fill', '--region', 'r1', '--color', '#e0a23a');
    await expect.poll(() => pixel(page, '現在の絵', 20, 20)).toEqual(ORANGE);

    await page.getByRole('button', { name: /下描き/ }).click();
    await expect.poll(() => pixel(page, '下描き の絵', 20, 20)).toEqual(BLUE);

    await page.getByRole('button', { name: /現在/ }).click();
    await expect.poll(() => pixel(page, '現在の絵', 20, 20)).toEqual(ORANGE);
});

// ハンドルの位置から、絵の幅の 25% の位置までドラッグする。slider.getAttribute('aria-valuenow') は、境目の割合（0〜100）。
test('ワイプで比べる: 境目をマウスでドラッグすると、境目が動く', async () => {
    const { page } = await open();
    await page.getByRole('button', { name: 'ワイプで比べる' }).click();
    const slider = page.getByRole('slider', { name: '前後の境目' });
    const handle = await slider.boundingBox();
    const stage = await page.getByRole('img', { name: '後: 現在' }).boundingBox();

    await page.mouse.move((handle?.x ?? 0) + (handle?.width ?? 0) / 2, (handle?.y ?? 0) + 50);
    await page.mouse.down();
    await page.mouse.move((stage?.x ?? 0) + (stage?.width ?? 0) * 0.25, (handle?.y ?? 0) + 50, { steps: 5 });
    await page.mouse.up();

    await expect.poll(() => slider.getAttribute('aria-valuenow')).toBe('25');
});

// 変更範囲の枠の位置と大きさを、絵の画素に直して返す（x, y, 幅, 高さ）。絵は 64 画素の幅なので、画面上の長さ × 64 ÷ 絵の幅。stageName は、枠を重ねている絵の名前。枠が無ければ、現れるまで待つ（waitFor）。
async function framePixels(page: Page, stageName: string): Promise<number[]> {
    const frame = page.getByRole('img', { name: '変更範囲' });
    await frame.waitFor();
    const stage = await page.getByRole('img', { name: stageName }).boundingBox();
    const box = await frame.boundingBox();
    const scale = 64 / (stage?.width ?? 1);

    return [
        ((box?.x ?? 0) - (stage?.x ?? 0)) * scale,
        ((box?.y ?? 0) - (stage?.y ?? 0)) * scale,
        (box?.width ?? 0) * scale,
        (box?.height ?? 0) * scale,
    ];
}

// 期待する画素（x, y, 幅, 高さ）との、いちばん大きいずれ（画素）。確かめる側で ±1 画素までを許す（Math.abs は絶対値、Math.max(...配列) は、いちばん大きい値、map は 1 つずつ変える）。
function gap(actual: number[], expected: number[]): number {
    return Math.max(...expected.map((value, index) => Math.abs((actual[index] ?? 0) - value)));
}

// 準備: 範囲 r1（8,8 から 32×22 = 704 画素）を塗り、チェックポイント「塗った」を作る（チェックポイントどうしの比べ）。selectOption({ label }) は、見た目の名前で選ぶ。枠は、8・8・32・22 画素から ±1 画素までのずれを許す（toBeLessThanOrEqual は「以下」）。
test('変更範囲が出る: paint fill で変えてチェックポイントを作ると、比べたとき変えた場所に枠が出る', async () => {
    const { page, served } = await open();
    await page.getByRole('img', { name: '現在の絵' }).waitFor();

    served.run('fill', '--region', 'r1', '--color', '#e0a23a');
    served.run('checkpoint', '塗った');
    await page.getByRole('button', { name: /塗った/ }).waitFor();
    await page.getByRole('button', { name: 'ワイプで比べる' }).click();
    await page.getByRole('combobox', { name: '前' }).selectOption({ label: '下描き' });
    await page.getByRole('combobox', { name: '後ろ' }).selectOption({ label: '塗った' });

    await page.getByText(/変更 704 画素/).waitFor();
    expect(gap(await framePixels(page, '後: 塗った'), [8, 8, 32, 22])).toBeLessThanOrEqual(1);
});

// 現在との比べ（チェックポイントを作らない）。ワイプの既定は、前が最新のチェックポイント（下描き）、後ろが現在。最初は同じ絵なので「変更なし」。r1 を塗った直後に 8,8 から 32×22 の枠が出て、開いたまま、別の範囲 r2（48,2 から 12×8 = 96 画素）を塗ると、枠が 2 つの変更を含む範囲（8,2 から 52×28）に替わり、数も 800 画素になる。
// served.run は、本物の paint を同じフォルダで動かす（チェックポイントは作らない）。page.getByText(/変更 704 画素/) は、文字（正規表現）で探し、waitFor で現れるまで待つ。expect.poll(関数) は、値が期待どおりになるまで繰り返し調べる。[2] は、配列の 3 つ目（枠の幅）。
test('現在との比較: paint fill の直後に枠が出て、開いたままもう一度塗ると、枠と数が新しくなる', async () => {
    const { page, served } = await open();
    await page.getByRole('button', { name: 'ワイプで比べる' }).click();
    await page.getByText('変更なし').waitFor();

    served.run('fill', '--region', 'r1', '--color', '#e0a23a');

    await page.getByText(/変更 704 画素/).waitFor();
    expect(gap(await framePixels(page, '後: 現在'), [8, 8, 32, 22])).toBeLessThanOrEqual(1);

    served.run('region', 'add', '--polygon', '48,2 60,2 60,10 48,10', '--feather', '0');
    served.run('fill', '--region', 'r2', '--color', '#c2487a');

    await page.getByText(/変更 800 画素/).waitFor();
    await expect.poll(async () => (await framePixels(page, '後: 現在'))[2]).toBeGreaterThan(40);
    expect(gap(await framePixels(page, '後: 現在'), [8, 2, 52, 28])).toBeLessThanOrEqual(1);
});

// 本物のマウスを載せた（page.hover は、Playwright が本物のポインターを動かすので、本物の :hover が付く）ボタンの、文字の色と背景の色を読む。ブラウザの中で、1 画素の <canvas> に、祖先の背景を外から順に塗り重ね、そこに文字の色を塗って、重なった色を取る（半透明の背景も、下の暗い面に重ねた色になる）。
// button.evaluate((element: HTMLElement) => ...) は、その関数を、ブラウザの中で動かす（外の変数は使えない）。paint は、色を 1 画素に塗る小さな関数、read は、その画素の赤・緑・青を読む（slice(0, 3) は、先頭の 3 つ）。chain.forEach((node) => 式) は、並びを 1 つずつ見る。
async function hoveredColors(button: Locator): Promise<{ text: number[]; background: number[] }> {
    return button.evaluate((element: HTMLElement) => {
        const context = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
        if (context === null) throw new Error('canvas を使えません');
        const paint = (color: string) => {
            context.fillStyle = color;
            context.fillRect(0, 0, 1, 1);
        };
        const read = () => Array.from(context.getImageData(0, 0, 1, 1).data).slice(0, 3);
        const chain: HTMLElement[] = [];
        for (let node: HTMLElement | null = element; node !== null; node = node.parentElement) chain.unshift(node);
        paint('#ffffff');
        chain.forEach((node) => paint(getComputedStyle(node).backgroundColor));
        const background = read();
        paint(getComputedStyle(element).color);

        return { text: read(), background };
    });
}

// 拡大の操作の 4 つのボタンに、本物のマウスを載せる。暗い舞台の上でも、文字と背景の明るさの比が 4.5 以上（以前は、hover の背景が暗い色の 10% で、文字が読めなかった）。
// button.hover() は、本物のポインターを、そのボタンの上へ動かす。text as [number, number, number] は、数の並びを、3 つの数のタプルとして扱う（型の言い換え）。unreadable.push(...) は、配列に足す。expect(unreadable).toEqual([]) は、読めないものが 1 つも無い（空の配列）こと。
test('ボタンの hover: 本物のマウスを載せても、拡大の操作のボタンの文字が読める', async () => {
    const { page } = await open();
    await page.getByRole('img', { name: '現在の絵' }).waitFor();

    // window.matchMedia('(hover: hover)').matches は、いまの画面が hover できる（マウスなど）か。expect({ 名前: 値 }).toEqual({ 名前: true }) は、失敗したとき、名前が出るように、値を名前つきのオブジェクトにして比べる。
    // Tailwind の hover: は (hover: hover) の media の中だけで効く。この media に合わないブラウザでは、hover の規則が当たらず、測っても空振りになるので、先に確かめる。
    expect({
        'hover が使える画面（(hover: hover)）': await page.evaluate(() => window.matchMedia('(hover: hover)').matches),
    }).toEqual({
        'hover が使える画面（(hover: hover)）': true,
    });
    const unreadable: string[] = [];
    for (const name of ['縮小', '拡大', '等倍', '画面に合わせる']) {
        const button = page.getByRole('button', { name });
        await button.hover();
        const { text, background } = await hoveredColors(button);
        const ratio = contrastRatio(text as [number, number, number], background as [number, number, number]);
        if (ratio < 4.5) unreadable.push(`${name}: ${ratio.toFixed(2)}`);
    }

    expect(unreadable).toEqual([]);
});

// 止めたあと、paint serve が終わっていて（fetch が、つながらず失敗する）、一時フォルダも消えている。existsSync は、道があるか。rejects.toThrow('fetch failed') は、約束が失敗することを確かめる。
test('後片付け: 止めると、paint serve が終わり、一時フォルダも消える', async () => {
    const running = await startServe();

    await running.stop();

    expect(existsSync(running.dir)).toBe(false);
    await expect(fetch(running.url)).rejects.toThrow('fetch failed');
});
