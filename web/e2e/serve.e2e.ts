import { chromium } from 'playwright';
import type { Browser, Page } from 'playwright';
import { afterAll, afterEach, beforeAll, expect, test } from 'vitest';
import { startServe } from './harness.ts';
import type { Served } from './harness.ts';

const BLUE = [40, 90, 200, 255];
const ORANGE = [224, 162, 58, 255];

let browser: Browser;
let served: Served | undefined;

beforeAll(async () => {
    browser = await chromium.launch();
});

afterAll(async () => {
    await browser.close();
});

afterEach(() => {
    served?.stop();
});

async function open(): Promise<{ page: Page; served: Served }> {
    served = await startServe();
    const page = await browser.newPage({ viewport: { width: 1100, height: 700 } });
    await page.goto(served.url);

    return { page, served };
}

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

test('開く: 現在の絵が見え、その画素が元の色', async () => {
    const { page } = await open();

    await page.getByRole('img', { name: '現在の絵' }).waitFor();
    expect(await pixel(page, '現在の絵', 50, 35)).toEqual(BLUE);
});

test('拡大する: ホイールで拡大して画素が見える表示になり、ドラッグで動き、画面に合わせると戻る', async () => {
    const { page } = await open();
    const image = page.getByRole('img', { name: '現在の絵' });
    const fit = await image.boundingBox();
    await page.mouse.move((fit?.x ?? 0) + (fit?.width ?? 0) / 2, (fit?.y ?? 0) + (fit?.height ?? 0) / 2);

    await page.mouse.wheel(0, -300);
    await page.getByText(/^\d+%$/).waitFor();
    expect(await image.evaluate((element) => getComputedStyle(element).imageRendering)).toBe('pixelated');
    const zoomed = await image.boundingBox();
    expect(zoomed?.width).toBeGreaterThan(fit?.width ?? 0);

    await page.mouse.down();
    await page.mouse.move((fit?.x ?? 0) + (fit?.width ?? 0) / 2 + 60, (fit?.y ?? 0) + (fit?.height ?? 0) / 2, {
        steps: 4,
    });
    await page.mouse.up();
    expect(((await image.boundingBox())?.x ?? 0) - (zoomed?.x ?? 0)).toBeCloseTo(60, 0);

    await page.getByRole('button', { name: '画面に合わせる' }).click();
    expect((await image.boundingBox())?.width).toBeCloseTo(fit?.width ?? 0, 0);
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

test('変更範囲が出る: paint fill で変えてチェックポイントを作ると、比べたとき変えた場所に枠が出る', async () => {
    const { page, served } = await open();
    await page.getByRole('img', { name: '現在の絵' }).waitFor();

    served.run('fill', '--region', 'r1', '--color', '#e0a23a');
    served.run('checkpoint', '塗った');
    await page.getByRole('button', { name: /塗った/ }).waitFor();
    await page.getByRole('button', { name: 'ワイプで比べる' }).click();
    await page.getByRole('combobox', { name: '前' }).selectOption({ label: '下描き' });
    await page.getByRole('combobox', { name: '後ろ' }).selectOption({ label: '塗った' });

    const frame = page.getByRole('img', { name: '変更範囲' });
    await frame.waitFor();
    await page.getByText(/変更 704 画素/).waitFor();
    const stage = await page.getByRole('img', { name: '後: 塗った' }).boundingBox();
    const box = await frame.boundingBox();
    expect(((box?.x ?? 0) - (stage?.x ?? 0)) / (stage?.width ?? 1)).toBeCloseTo(8 / 64, 1);
    expect((box?.width ?? 0) / (stage?.width ?? 1)).toBeCloseTo(32 / 64, 1);
});
