// base（PR の元のコミット）と head（PR の最新のコミット）の Storybook を、見本（story）ごとに撮影して見比べ、report.json と画像を書く。
// pr-ui-review スキルの capture.mjs の main を、型を付け、小さな関数に分けて .mts にしたもの。
// 出力: out/report.json（結果の一覧）と out/images/*.jpg（変わった見本の画像）。

import { mkdir, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { chromium } from 'playwright';
import type { Browser, BrowserContext, Page } from 'playwright';
import { compare } from './compare.mts';
import type { Comparison } from './compare.mts';
import type { CaptureError } from './checklist.mts';
import type { Report, ReportStory } from './report.mts';
import { sha256, shoot } from './shoot.mts';
import { assertStoryIds, imageFile } from './story-id.mts';
import { initialStatus, pickStatus } from './status.mts';
import { serve } from './static-server.mts';
import { loadStories } from './stories.mts';
import type { StoryMeta } from './stories.mts';

// 同時に開くページの数。多すぎると CI のマシンが重くなる。
const CONCURRENCY = 4;

// 撮影の指定。base は base の storybook-static（無ければ全部「追加」）、head と out は必須、noiseRatio はノイズとみなす違いの割合の上限（status.mts の noiseLimit）。
export type CaptureOptions = {
    base?: string;
    head: string;
    out: string;
    noiseRatio: number;
    baseSha?: string | null;
    headSha?: string | null;
};

// 撮影の間、全員が共有するもの。baseUrl は base のサーバーの住所（無ければ null）。
type Shared = {
    browser: Browser;
    work: BrowserContext;
    baseUrl: string | null;
    headUrl: string;
    baseStories: Map<string, StoryMeta>;
    headStories: Map<string, StoryMeta>;
    outDir: string;
    noiseRatio: number;
};

// 標準出力に 1 行出す（console.log は使わない決まり）。
function log(text: string): void {
    process.stdout.write(`${text}\n`);
}

// data:image/jpeg;base64,... の文字から、ファイルに書けるバイト列（Buffer）を取り出す。
// split(',')[1] は「, で分けた 2 番目」、つまり Base64 の本体。
function fromDataUri(uri: string): Buffer {
    return Buffer.from(uri.split(',')[1] ?? '', 'base64');
}

// 変化なし以外は、画像をファイルに保存し、その場所（out からの相対）を返す。id は、撮る前に story-id.mts の決まりで確かめてあるので、ファイルの名前にそのまま使える（検査が、同じ決まりで読み戻す）。
async function saveImages(outDir: string, id: string, result: Comparison): Promise<Partial<ReportStory>> {
    const saved: Partial<ReportStory> = {};
    for (const kind of ['base', 'head', 'diff'] as const) {
        const uri = result[kind];
        if (!uri) continue;
        // imageFile は、story-id.mts の関数。検査が読み戻す名前と、同じ作り方で名前を付ける。
        const file = imageFile(id, kind);
        await writeFile(join(outDir, file), fromDataUri(uri));
        saved[kind] = file;
    }
    return saved;
}

// 見本 1 件を、base と head で撮って見比べ、結果の 1 件を返す。
async function captureOne(shared: Shared, page: Page, id: string): Promise<ReportStory> {
    // 見本の情報は head を優先し、無ければ base から取る。
    const meta = shared.headStories.get(id) ?? shared.baseStories.get(id);
    if (!meta) throw new Error(`見本 ${id} の情報がありません`);
    // 片方にしか無ければ、もう片方は撮らない（null）。
    const baseShot =
        shared.baseUrl && shared.baseStories.has(id) ? await shoot(shared.browser, shared.baseUrl, id) : null;
    const headShot = shared.headStories.has(id) ? await shoot(shared.browser, shared.headUrl, id) : null;
    const basePng = baseShot?.png ?? null;
    const headPng = headShot?.png ?? null;
    // どちらかが落ち着かなかったら印を残す。
    const unstable = Boolean(baseShot?.unstable || headShot?.unstable);
    if (unstable) log(`::warning::画像が落ち着きませんでした ${id}`);
    // 承認の引き継ぎのキーは、画像（PNG）の sha256 の全体。粗い指紋では、小さな色・文字の変化が、承認済みのまま通ってしまうため。
    const headHash = headPng ? sha256(headPng) : null;
    const initial = initialStatus(basePng, headPng);
    // 変化なし以外は、画素で比べる（追加・削除は、ある方の画像を JPEG にするため）。
    const result = initial === 'unchanged' ? null : await compare(page, basePng, headPng);
    const { status, noise } = pickStatus(initial, result?.diffRatio ?? 0, shared.noiseRatio);
    const images = status === 'unchanged' || !result ? {} : await saveImages(shared.outDir, id, result);
    log(`${status.padEnd(9)} ${id}`);
    return {
        id,
        title: meta.title,
        name: meta.name,
        status,
        diffPixels: result?.diffPixels ?? 0,
        diffRatio: result?.diffRatio ?? 0,
        headHash,
        unstable,
        ...(noise ? { noise: true } : {}),
        ...images,
    };
}

// 作業者 1 人分の処理。ページを 1 つ開き、見本がなくなるまで次々に撮る。1 つの見本が失敗しても、全体は止めずに errors に記録する。
async function worker(
    shared: Shared,
    ids: string[],
    cursor: { next: number },
    results: { stories: ReportStory[]; errors: CaptureError[] },
): Promise<void> {
    // 比べたり指紋を作ったりする作業用のページ。Storybook はここでは開かない。
    const page = await shared.work.newPage();
    // while (条件) は条件が true の間くり返す。cursor.next++ は「今の値を使ってから 1 足す」。
    while (cursor.next < ids.length) {
        const id = ids[cursor.next++] as string;
        try {
            results.stories.push(await captureOne(shared, page, id));
        } catch (e) {
            const message = e instanceof Error ? e.message : String(e);
            results.errors.push({ id, message: message.split('\n')[0] ?? message });
            log(`::warning::撮影に失敗しました ${id}: ${message}`);
        }
    }
    await page.close();
}

// 撮影して見比べ、report.json と画像を out に書く。戻り値は report.json と同じ中身。
export async function runCapture(options: CaptureOptions): Promise<Report> {
    const outDir = resolve(options.out);
    // recursive: true は「途中のフォルダもまとめて作る」。すでにあってもエラーにしない。
    await mkdir(join(outDir, 'images'), { recursive: true });
    const baseStories = options.base ? await loadStories(options.base) : new Map<string, StoryMeta>();
    const headStories = await loadStories(options.head);
    // 両方の id を合わせ、重複を除いて並べる。
    const ids = [...new Set([...baseStories.keys(), ...headStories.keys()])].sort((a, b) => a.localeCompare(b));
    // 合わない id があれば、撮る前に、どの id がなぜだめかを出して止める（あとの検査が、画像の名前を読み戻せなくなるため）。
    // ids は文字の並び。assertStoryIds は、使えない id があれば例外を投げて、ここで止まる（あとの try / finally には入らない）。
    assertStoryIds(ids);
    // base のサーバーは、見本があるときだけ立てる。
    const baseSrv = options.base && baseStories.size ? await serve(options.base) : null;
    const headSrv = await serve(options.head);
    if (!headSrv) throw new Error(`head の Storybook（${options.head}/index.json）が見つかりません`);
    if (!baseSrv) log('::warning::base の Storybook が無いため、すべての見本を「追加」として扱います');

    const browser = await chromium.launch();
    const results: { stories: ReportStory[]; errors: CaptureError[] } = { stories: [], errors: [] };
    try {
        // 撮影は見本ごとに新しい context で行う（shoot の中）。ここでは比べる作業用の context だけを作る。
        const work = await browser.newContext();
        const shared: Shared = {
            browser,
            work,
            baseUrl: baseSrv?.url ?? null,
            headUrl: headSrv.url,
            baseStories,
            headStories,
            outDir,
            noiseRatio: options.noiseRatio,
        };
        const cursor = { next: 0 };
        // Array.from({ length: n }, 関数) で n 個の要素を作る。作業者を CONCURRENCY 人動かして、全員が終わるのを待つ。
        await Promise.all(Array.from({ length: CONCURRENCY }, () => worker(shared, ids, cursor, results)));
    } finally {
        await browser.close();
        await baseSrv?.close();
        await headSrv.close();
    }
    return finish(outDir, options, results);
}

// 並べ方を id 順にそろえ（作業者の終わる順はばらばらなので）、report.json を書いて、件数を出す。
async function finish(
    outDir: string,
    options: CaptureOptions,
    results: { stories: ReportStory[]; errors: CaptureError[] },
): Promise<Report> {
    const stories = results.stories.sort((a, b) => a.id.localeCompare(b.id));
    const report: Report = {
        baseSha: options.baseSha ?? null,
        headSha: options.headSha ?? null,
        stories,
        errors: results.errors,
        // ノイズとして「変化なし」にした見本の数（見落としを後から調べられるよう、report に残す）。
        noiseCount: stories.filter((s) => s.noise).length,
    };
    // JSON.stringify(値, null, 2) は、2 文字の字下げで読みやすい JSON にする。
    await writeFile(join(outDir, 'report.json'), JSON.stringify(report, null, 2));
    const n = (status: string) => stories.filter((s) => s.status === status).length;
    log(
        `変更 ${n('changed')} / 追加 ${n('added')} / 削除 ${n('removed')} / 変化なし ${n('unchanged')}（うちノイズ ${report.noiseCount}）/ エラー ${results.errors.length}`,
    );
    return report;
}
