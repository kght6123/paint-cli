// 画面の差分の撮影と見比べ（scripts/ui-review/compare.mts と run-capture.mts）の E2E。本物の Chromium で、小さな偽の Storybook を 2 つ（base と head）撮って見比べる。CI の e2e ジョブだけで流す。
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, beforeAll, expect, test } from 'vitest';
import { runCapture } from '../scripts/ui-review/run-capture.mts';
import type { Report } from '../scripts/ui-review/report.mts';

let root: string;

// 偽の Storybook を作る。colors は「見本の id: 四角の色」。dot があれば、左上に 3 画素だけの白い点を足す（ノイズの見本）。window.__STORYBOOK_PREVIEW__ は、描画が終わったことを伝える本物の Storybook の目印。
function makeStorybook(name: string, colors: Record<string, string>, dotIds: string[] = []): string {
    const dir = join(root, name);
    mkdirSync(dir);
    const entries = Object.fromEntries(
        Object.keys(colors).map((id) => [id, { id, type: 'story', title: `部品 ${id}`, name: '基本' }]),
    );
    writeFileSync(join(dir, 'index.json'), JSON.stringify({ entries }));
    writeFileSync(
        join(dir, 'iframe.html'),
        `<!doctype html><body style="margin:0"><script>
window.__STORYBOOK_PREVIEW__ = { currentRender: { phase: 'completed' } };
const colors = ${JSON.stringify(colors)};
const dots = ${JSON.stringify(dotIds)};
const id = new URLSearchParams(location.search).get('id');
const dot = dots.includes(id) ? '<i style="position:absolute;left:0;top:0;width:3px;height:1px;background:#fff"></i>' : '';
document.body.innerHTML = '<div style="width:200px;height:100px;background:' + colors[id] + '"></div>' + dot;
</script></body>`,
    );
    return dir;
}

beforeAll(() => {
    root = mkdtempSync(join(tmpdir(), 'paint-ui-capture-'));
});

afterAll(() => {
    rmSync(root, { force: true, recursive: true });
});

test('base と head を撮って見比べ、変更・追加・削除・変化なし・ノイズを見分けて、画像と report.json を書く', async () => {
    const base = makeStorybook('base', { same: '#f00', changed: '#00f', gone: '#0f0', noisy: '#888' });
    const head = makeStorybook('head', { same: '#f00', changed: '#0ff', fresh: '#f0f', noisy: '#888' }, ['noisy']);
    const out = join(root, 'out');

    await runCapture({ base, head, out, noisePixels: 50, baseSha: 'b1', headSha: 'h1' });

    const report = JSON.parse(readFileSync(join(out, 'report.json'), 'utf8')) as Report;
    const byId = Object.fromEntries(report.stories.map((story) => [story.id, story]));
    expect(report.stories.map((story) => story.id)).toEqual(['changed', 'fresh', 'gone', 'noisy', 'same']);
    expect([byId.same?.status, byId.changed?.status, byId.gone?.status, byId.fresh?.status]).toEqual([
        'unchanged',
        'changed',
        'removed',
        'added',
    ]);
    // 点は 3 画素で、上限（50）以下なので、変化なし（ノイズ）。
    expect(byId.noisy).toMatchObject({ status: 'unchanged', noise: true });
    expect(byId.changed?.diffPixels).toBe(200 * 100);
    expect(report).toMatchObject({ baseSha: 'b1', headSha: 'h1', errors: [] });
    // 変わった画面は、base・head・差分の画像を書く。追加は head だけ、削除は base だけ。変化なしは書かない。
    expect(['base', 'head', 'diff'].every((kind) => existsSync(join(out, `images/changed.${kind}.jpg`)))).toBe(true);
    expect(byId.fresh?.base).toBeUndefined();
    expect(existsSync(join(out, 'images/fresh.head.jpg'))).toBe(true);
    expect(existsSync(join(out, 'images/gone.base.jpg'))).toBe(true);
    expect(existsSync(join(out, 'images/same.head.jpg'))).toBe(false);
}, 90_000);

test('base の Storybook が無ければ、全部の見本を追加として扱う', async () => {
    const head = makeStorybook('head-only', { a: '#f00' });
    const out = join(root, 'out-added');

    await runCapture({ base: join(root, 'no-such-dir'), head, out, noisePixels: 50 });

    const report = JSON.parse(readFileSync(join(out, 'report.json'), 'utf8')) as Report;
    expect(report.stories.map((story) => story.status)).toEqual(['added']);
}, 60_000);

test('head の Storybook が無ければ、使い方の誤りとして止まる', async () => {
    await expect(
        runCapture({ head: join(root, 'no-such-dir'), out: join(root, 'out-none'), noisePixels: 50 }),
    ).rejects.toThrow('head の Storybook');
});
