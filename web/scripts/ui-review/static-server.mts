// Storybook のビルドの置き場（storybook-static）を配る、小さな Web サーバー。撮影のとき、ブラウザがここから見本のページを開く。
// pr-ui-review スキルの capture.mjs の serve を、型を付けて .mts にしたもの。

// node:http は Web サーバーを作る部品。createServer でサーバーを作る。
import { createServer } from 'node:http';
// import type は、型だけを読み込む（実行するときは消える）。AddressInfo は、サーバーの住所（port など）の型。
import type { AddressInfo } from 'node:net';
// mkdir はフォルダを作る、stat はファイルの情報を得る関数。
import { readFile, stat } from 'node:fs/promises';
// join は場所をつなげる、extname は拡張子（.js など）を取り出す、normalize は ../ などを整理する。
import { extname, join, normalize, resolve, sep } from 'node:path';

// 拡張子ごとの Content-Type（ブラウザに「これは何のファイルか」を伝える値）。
// Record<string, string> は、「文字の名前: 文字の値」の表の型。
const TYPES: Record<string, string> = {
    '.html': 'text/html; charset=utf-8',
    '.js': 'text/javascript; charset=utf-8',
    '.mjs': 'text/javascript; charset=utf-8',
    '.css': 'text/css; charset=utf-8',
    '.json': 'application/json; charset=utf-8',
    '.svg': 'image/svg+xml',
    '.png': 'image/png',
    '.jpg': 'image/jpeg',
    '.jpeg': 'image/jpeg',
    '.gif': 'image/gif',
    '.webp': 'image/webp',
    '.ico': 'image/x-icon',
    '.woff': 'font/woff',
    '.woff2': 'font/woff2',
    '.ttf': 'font/ttf',
    '.map': 'application/json',
    '.txt': 'text/plain; charset=utf-8',
};

// 立てたサーバー。url は開く住所（最後が /）、close は止める関数。
// () => Promise<void> は、引数が無く、「あとで終わる約束」を返す関数の型。
export type Served = { url: string; close: () => Promise<void> };

// フォルダの中身を配る小さな Web サーバーを作り、{ url, close } を返す。index.json が無ければ（Storybook のビルドではないので）null。
// Promise<Served | null> は、「あとで Served か null が届く約束」。async の関数は、必ず Promise を返す。
export async function serve(dir: string): Promise<Served | null> {
    // .catch(() => null) で「無ければエラーではなく null」にする。
    const info = await stat(join(dir, 'index.json')).catch(() => null);
    if (!info) return null;
    const root = resolve(dir);
    // createServer((req, res) => ...) の req は届いた要求、res は返す応答。
    const server = createServer(async (req, res) => {
        try {
            // new URL(...) で要求の URL を分解する。pathname は ? より前の道の部分。
            // req.url は、型の上では「無いかもしれない」ので、?? '/' で代わりの値を決める。
            const { pathname } = new URL(req.url ?? '/', 'http://x');
            // decodeURIComponent で %20 などを元の文字に戻し、normalize で ../ を整理する。
            let file = normalize(join(root, decodeURIComponent(pathname)));
            // root の外のファイル（../../ で外に出る要求）は配らない。
            if (file !== root && !file.startsWith(root + sep)) {
                res.writeHead(403).end();
                return;
            }
            // フォルダが指定されたら index.html を返す。
            if ((await stat(file).catch(() => null))?.isDirectory()) file = join(file, 'index.html');
            const body = await readFile(file);
            // TYPES[拡張子] が無ければ application/octet-stream（よく分からないバイト列）とする。
            res.writeHead(200, { 'Content-Type': TYPES[extname(file).toLowerCase()] ?? 'application/octet-stream' });
            res.end(body);
        } catch {
            // ファイルが無いときは 404。
            res.writeHead(404).end();
        }
    });
    // new Promise((ok) => ...) で「listen が終わったら ok を呼ぶ」待ち合わせを作る。
    // ポート 0 は「空いている番号を OS に選んでもらう」。127.0.0.1 は自分のマシンだけから見える住所。
    // Promise<void> の <void> は、「値は無く、終わりだけを伝える」約束の型。
    await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
    // as AddressInfo は「この型として扱う」という約束（address() は、文字か null も返しうるが、ここでは住所だとわかっている）。
    const { port } = server.address() as AddressInfo;
    return { url: `http://127.0.0.1:${port}/`, close: () => new Promise<void>((ok) => server.close(() => ok())) };
}
