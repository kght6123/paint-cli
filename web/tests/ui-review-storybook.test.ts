// Storybook のビルドの置き場を配る小さなサーバーと、index.json から見本の一覧を読む部品（scripts/ui-review/）のテスト。
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { get } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { serve } from '../scripts/ui-review/static-server.mts';
import { loadStories } from '../scripts/ui-review/stories.mts';

const made: string[] = [];
// (() => Promise<void>)[] は、「引数が無く、あとで終わる約束を返す関数」の並びの型。サーバーを止める関数を覚えておく。
const closers: (() => Promise<void>)[] = [];

// ビルドの置き場の見本を、一時フォルダに作る。index.json があれば Storybook のビルドとみなされる。
function makeBuild(files: Record<string, string>): string {
    const dir = mkdtempSync(join(tmpdir(), 'paint-ui-sb-'));
    made.push(dir);
    Object.entries(files).forEach(([path, text]) => {
        mkdirSync(join(dir, path, '..'), { recursive: true });
        writeFileSync(join(dir, path), text);
    });
    return dir;
}

// 道を、そのまま送って、状態コードと中身と Content-Type を返す。fetch は道を畳んでしまうことがあるので、http.get を使う。
// new Promise((resolve, reject) => ...) は、コールバックの結果を、await で待てる約束にする書き方。
function request(url: string, path: string): Promise<{ status: number; type: string | undefined; text: string }> {
    return new Promise((resolve, reject) => {
        const { hostname, port } = new URL(url);
        get({ hostname, port, path }, (res) => {
            const chunks: Buffer[] = [];
            res.on('data', (chunk: Buffer) => chunks.push(chunk));
            res.on('end', () =>
                resolve({
                    status: res.statusCode ?? 0,
                    type: res.headers['content-type'],
                    text: Buffer.concat(chunks).toString(),
                }),
            );
        }).on('error', reject);
    });
}

afterEach(async () => {
    await Promise.all(closers.splice(0).map((close) => close()));
    made.splice(0).forEach((dir) => rmSync(dir, { force: true, recursive: true }));
});

describe('ビルドの置き場を配るサーバー', () => {
    async function start(files: Record<string, string>) {
        const served = await serve(makeBuild({ 'index.json': '{}', ...files }));
        if (!served) throw new Error('起動できませんでした');
        closers.push(served.close);
        return served;
    }

    test('ファイルを、拡張子に合った Content-Type で返す', async () => {
        const { url } = await start({ 'a.css': 'body{}', 'sub/b.json': '{"k":1}' });

        const css = await request(url, '/a.css');
        const json = await request(url, '/sub/b.json');

        expect([css.status, css.type, css.text]).toEqual([200, 'text/css; charset=utf-8', 'body{}']);
        expect([json.status, json.type]).toEqual([200, 'application/json; charset=utf-8']);
    });

    test('フォルダを指されたら index.html を返し、知らない拡張子は octet-stream にする', async () => {
        const { url } = await start({ 'sub/index.html': '<p>sub</p>', 'x.unknown': 'x' });

        expect((await request(url, '/sub/')).text).toBe('<p>sub</p>');
        expect((await request(url, '/x.unknown')).type).toBe('application/octet-stream');
    });

    test('無いファイルは 404、置き場の外へ出る道（..%2f）は 403', async () => {
        const { url } = await start({});

        expect((await request(url, '/none.js')).status).toBe(404);
        // ../ をそのまま書くと、URL を読む段階で畳まれて 404 になる。/ を %2f と書いた道は、読み戻したあとに外へ出るので、403 で止める。
        expect((await request(url, '/..%2f..%2fetc/hosts')).status).toBe(403);
    });

    test('index.json が無いフォルダでは、サーバーを立てず null を返す', async () => {
        expect(await serve(makeBuild({ 'a.txt': 'x' }))).toBeNull();
        expect(await serve(join(tmpdir(), `paint-ui-none-${process.pid}`))).toBeNull();
    });
});

describe('index.json から見本の一覧を読む', () => {
    test('type が story のものだけを、id をキーにした表にする', async () => {
        const index = {
            entries: {
                'a--one': { id: 'a--one', type: 'story', title: 'A', name: 'One' },
                'a--docs': { id: 'a--docs', type: 'docs', title: 'A', name: 'Docs' },
            },
        };

        const stories = await loadStories(makeBuild({ 'index.json': JSON.stringify(index) }));

        expect([...stories.keys()]).toEqual(['a--one']);
        expect(stories.get('a--one')).toMatchObject({ title: 'A', name: 'One' });
    });

    test('ファイルが無い・壊れているときは、空の表にして、止まらない', async () => {
        expect((await loadStories(makeBuild({ 'index.json': '{壊れた' }))).size).toBe(0);
        expect((await loadStories(join(tmpdir(), `paint-ui-none-${process.pid}`))).size).toBe(0);
    });
});
