import { execFileSync, spawn } from 'node:child_process';
import type { ChildProcess } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { crc32, deflateSync } from 'node:zlib';

const PAINT = process.env.PAINT_BIN ?? join(import.meta.dirname, '..', '..', 'target', 'debug', 'paint');

export type Served = { url: string; run: (...args: string[]) => string; stop: () => void };

function chunk(type: string, data: Buffer): Buffer {
    const body = Buffer.concat([Buffer.from(type), data]);
    const head = Buffer.alloc(4);
    head.writeUInt32BE(data.length);
    const tail = Buffer.alloc(4);
    tail.writeUInt32BE(crc32(body));

    return Buffer.concat([head, body, tail]);
}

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

function firstLine(child: ChildProcess): Promise<string> {
    return new Promise((resolve, reject) => {
        child.stdout?.once('data', (data) => resolve(String(data).split('\n')[0] ?? ''));
        child.once('error', reject);
        child.once('exit', () => reject(new Error('paint serve が、起動の 1 行を出す前に終わりました')));
    });
}

/** 空のフォルダに、青い 64×40 の絵を init し、範囲 r1 とチェックポイント「下描き」を作ってから、本物の paint serve を空きポートで起動する */
export async function startServe(): Promise<Served> {
    const dir = mkdtempSync(join(tmpdir(), 'paint-e2e-'));
    const run = (...args: string[]) => execFileSync(PAINT, args, { cwd: dir, encoding: 'utf8' });
    writeFileSync(join(dir, 'in.png'), solidPng(64, 40, [40, 90, 200, 255]));
    run('init', '--from', 'in.png');
    run('region', 'add', '--polygon', '8,8 40,8 40,30 8,30', '--feather', '0');
    run('checkpoint', '下描き');
    const child = spawn(PAINT, ['serve', '--port', '0'], { cwd: dir, stdio: ['ignore', 'pipe', 'ignore'] });
    const { port } = JSON.parse(await firstLine(child)) as { port: number };

    return {
        url: `http://127.0.0.1:${port}/`,
        run,
        stop: () => {
            child.kill();
            rmSync(dir, { force: true, recursive: true });
        },
    };
}
