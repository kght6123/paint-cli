// テスト用の道具。一時フォルダに、わざと違反したファイルの木をその場で作る（JS のファイルをリポジトリに置かないため）。
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
// afterEach は、各テストのあとに動かす処理を登録する。
import { afterEach } from 'vitest';

// 自作の検査のソースに、止める文字をそのまま書かないための組み立て。書くと、文字検索が検査自身を見つけてしまう。
// export const は、ほかのファイルが読み込める定数。
export const DISABLE_WORDS = [
    ['oxlint', '-disable'],
    ['eslint', '-disable'],
    ['@ts', '-ignore'],
    ['@ts', '-nocheck'],
    // 説明つきの expect-error（検査が止める文字の 3 つ目）。
    ['@ts', '-expect-error'],
].map((pieces) => pieces.join(''));

// web/ のフォルダ。実行する自作の検査（checks/run.mts）の場所を決めるために使う。
// import.meta.dirname は、このファイルのあるフォルダ（tests/）。その1つ上が web/。
export const WEB = join(import.meta.dirname, '..');

// string[] は、文字の並びの型。made は、作った一時フォルダの場所を覚えておく。
const made: string[] = [];

// afterEach は、各テストのあとに動く。作った一時フォルダを消す（自分で作ったものだけ）。
// made.splice(0) は、並びを空にして、取り出した中身を返す。rmSync の force は、無くても失敗にしない、recursive は、中も全部消す。
afterEach(() => {
    made.splice(0).forEach((root) => rmSync(root, { force: true, recursive: true }));
});

// files は「パス: 中身」の表。一時フォルダの下に、そのとおりのファイルを作って、フォルダの場所を返す。
// Record<文, 文> は、「名前: 値」の表の型。Object.entries は、表を [名前, 値] の組の並びにする。mkdtempSync は、名前の頭を決めて、重ならない一時フォルダを作る。
export function makeTree(files: Record<string, string>): string {
    const root = mkdtempSync(join(tmpdir(), 'paint-web-checks-'));
    made.push(root);
    Object.entries(files).forEach(([path, text]) => {
        mkdirSync(join(root, dirname(path)), { recursive: true });
        writeFileSync(join(root, path), text);
    });
    return root;
}

// checks/run.mts を、Node でそのまま動かす。root は検査するリポジトリの場所（省くと、このリポジトリ自身）。
// root?: string の ? は、渡さなくてもよい引数。戻り値の型は、{ 項目: 型 } の形のオブジェクト。process.execPath は、いま動いている node の場所。`...配列` は、並びの中身を並べる。
export function runChecks(root?: string): { status: number | null; stderr: string; stdout: string } {
    const args = ['checks/run.mts', ...(root === undefined ? [] : [root])];
    const run = spawnSync(process.execPath, args, { cwd: WEB, encoding: 'utf8' });
    return { status: run.status, stderr: run.stderr, stdout: run.stdout };
}
