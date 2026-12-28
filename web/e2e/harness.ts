// node:child_process は、別のプログラムを動かす Node.js の部品。execFileSync は、終わるまで待って出力を返す。spawn は、動かしたまま子のプロセスを返す。ChildProcess は、その子の型。
import { execFileSync, spawn } from 'node:child_process';
import type { ChildProcess } from 'node:child_process';
// node:fs は、ファイルを扱う部品。mkdtempSync は、名前の最後にランダムな文字を足した、空の一時フォルダを作る。rmSync は消す。writeFileSync は、ファイルに書く。node:os の tmpdir() は、一時フォルダの場所、node:path の join は、道順をつなぐ。
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
// node:zlib の deflateSync は、データを zlib で圧縮する（PNG の画素の入れ方）。crc32 は、PNG の各ブロックに付ける検査用の数（CRC）を計算する。
import { crc32, deflateSync } from 'node:zlib';

// process.env.PAINT_BIN は環境変数。?? は、無ければ右の値（a ?? b）。import.meta.dirname は、このファイルのあるフォルダ。そこから 2 つ上（リポジトリの一番上）の target/debug/paint が、cargo で作った本物の paint。
const PAINT = process.env.PAINT_BIN ?? join(import.meta.dirname, '..', '..', 'target', 'debug', 'paint');

// 起動した paint serve の入れ物。url は開く道、run は、同じフォルダで paint を動かして出力を返す関数（...args: string[] は、引数を何個でも受けて配列にする rest 引数）、stop は、止めて一時フォルダを消す関数。
export type Served = {
    url: string;
    dir: string;
    run: (...args: string[]) => string;
    stop: () => Promise<void>;
    stderr: () => string;
};

// PNG の 1 ブロックを作る。形は 長さ（4 バイト）・種類（4 文字）・中身・CRC（4 バイト）。Buffer は、バイト（0〜255）の並び。Buffer.concat は、つなぐ。writeUInt32BE(数) は、4 バイトの整数を、大きい桁から書く（Big Endian）。
function chunk(type: string, data: Buffer): Buffer {
    const body = Buffer.concat([Buffer.from(type), data]);
    const head = Buffer.alloc(4);
    head.writeUInt32BE(data.length);
    const tail = Buffer.alloc(4);
    tail.writeUInt32BE(crc32(body));

    return Buffer.concat([head, body, tail]);
}

// 1 色だけの PNG を作る。header（IHDR ブロック）は、幅・高さ・色の深さ 8 ビット・RGBA（6）など 13 バイト。header.set([...], 8) は、8 バイト目から値を書く。
// row は 1 行分。先頭の 0 は、行ごとの圧縮の種類（フィルターなし）、そのあとに、画素（rgba）を幅の数だけ並べる（Array.from({ length: n }, () => 値) は、n 個の同じ値の配列、.flat() は、入れ子の配列を平らにする）。... は展開。
// 最初の 8 バイトは PNG の印。IDAT ブロックに、圧縮した画素を入れ、IEND で終わる。絵は、テスト用に作った単色で、実在の絵ではない。
function solidPng(width: number, height: number, rgba: number[]): Buffer {
    const header = Buffer.alloc(13);
    header.writeUInt32BE(width, 0);
    header.writeUInt32BE(height, 4);
    header.set([8, 6, 0, 0, 0], 8);
    const row = Buffer.from([0, ...Array.from({ length: width }, () => rgba).flat()]);
    const pixels = Buffer.concat(Array.from({ length: height }, () => row));

    return Buffer.concat([
        Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
        chunk('IHDR', header),
        chunk('IDAT', deflateSync(pixels)),
        chunk('IEND', Buffer.alloc(0)),
    ]);
}

// 標準エラーの文字を覚える上限（後ろの 8192 文字だけ残す）。出しすぎる子でも、メモリを使い切らない。
const ERRORS_LIMIT = 8192;

// 起動の 1 行を読む。new Promise((resolve, reject) => { ... }) は、あとで値が届く約束を、自分で作る書き方。resolve(値) で成功、reject(エラー) で失敗にする。
// onData は、子の標準出力に文字が届くたびに動く関数。届いた分を text にためて、改行（\n）まで届いたら、その 1 行を返す（1 回の data に 1 行が丸ごと入るとは限らないため）。返すとき、child.stdout.off('data', onData) で、この関数を外し、resume() で、あとの出力を読み捨てる（読まないと、パイプがいっぱいになって、子が止まる）。paint serve は、起動すると最初の 1 行に JSON（{"port": 番号, ...}）を出す。
// 起動に失敗して終わったとき（'exit'）は、reject で約束を失敗にする。errors() は、それまでに子が標準エラーに出した文字で、失敗の理由として、エラーに付ける。
function firstLine(child: ChildProcess, errors: () => string): Promise<string> {
    return new Promise((resolve, reject) => {
        let text = '';
        const onData = (data: Buffer) => {
            text += String(data);
            if (!text.includes('\n')) return;
            child.stdout?.off('data', onData);
            child.stdout?.resume();
            resolve(text.split('\n')[0] ?? '');
        };
        child.stdout?.on('data', onData);
        child.once('error', reject);
        child.once('exit', () => reject(new Error(`paint serve が、起動の 1 行を出す前に終わりました\n${errors()}`)));
    });
}

// 子を止めて、終わるのを待つ。もう終わっていれば（exitCode か signalCode がある）何もしない。kill() は終わるよう頼むだけなので、'exit' が来るまで待つ。5 秒たっても終わらなければ、SIGKILL（強制終了）にする。setTimeout の戻り値は、clearTimeout で取り消す。
async function terminate(child: ChildProcess | undefined): Promise<void> {
    if (child === undefined || child.exitCode !== null || child.signalCode !== null) return;
    const exited = new Promise<void>((resolve) => child.once('exit', () => resolve()));
    const timer = setTimeout(() => child.kill('SIGKILL'), 5000);
    child.kill();
    await exited;
    clearTimeout(timer);
}

// 準備の順番: 一時フォルダを作る → 単色の PNG を書く → paint init → 範囲 r1（多角形、ぼかしなし）→ チェックポイント「下描き」→ paint serve --port 0（0 は、OS が空きポートを選ぶ）を起動。
// stdio: ['ignore', 'pipe', 'pipe'] は、標準入力を使わず、標準出力と標準エラーを読めるようにつなぐ（標準エラーは、失敗したときの理由に使う。errors は、後ろの ERRORS_LIMIT 文字だけ残す: slice(-n) は、後ろから n 文字）。
// 途中で失敗したときは、try { ... } catch (error) { ... } の catch で、子を止め、終わるのを待ってから一時フォルダを消し、throw error で、同じエラーを投げ直す（片付けが残らない）。子が終わる前にフォルダを消すと、子がまだ書いている途中で消えるので、待つ。
// JSON.parse(...) as { port: number } は、読んだ JSON を、port を持つ型として扱う（as は型の言い換え。paint serve の出力の形は、Rust 側のテストで確かめてある）。stop は、子を止め（terminate）、一時フォルダを消す（force は無くても失敗にしない、recursive は中も全部）。stderr は、子がこれまでに標準エラーに出した文字。
/** 空のフォルダに、青い 64×40 の絵を init し、範囲 r1 とチェックポイント「下描き」を作ってから、本物の paint serve を空きポートで起動する */
export async function startServe(): Promise<Served> {
    const dir = mkdtempSync(join(tmpdir(), 'paint-e2e-'));
    const run = (...args: string[]) => execFileSync(PAINT, args, { cwd: dir, encoding: 'utf8' });
    let errors = '';
    let child: ChildProcess | undefined;
    const stop = async () => {
        await terminate(child);
        rmSync(dir, { force: true, recursive: true });
    };

    try {
        writeFileSync(join(dir, 'in.png'), solidPng(64, 40, [40, 90, 200, 255]));
        run('init', '--from', 'in.png');
        run('region', 'add', '--polygon', '8,8 40,8 40,30 8,30', '--feather', '0');
        run('checkpoint', '下描き');
        child = spawn(PAINT, ['serve', '--port', '0'], { cwd: dir, stdio: ['ignore', 'pipe', 'pipe'] });
        child.stderr?.on('data', (data) => (errors = `${errors}${data}`.slice(-ERRORS_LIMIT)));
        const { port } = JSON.parse(await firstLine(child, () => errors)) as { port: number };

        return { url: `http://127.0.0.1:${port}/`, dir, run, stop, stderr: () => errors };
    } catch (error) {
        await stop();
        throw error;
    }
}
