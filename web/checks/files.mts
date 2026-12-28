// 自作の検査が共通で使う、ファイルの探し方。
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

// 中を見ないフォルダの名前。ライブラリ、ビルドの出力、git の中身。
const SKIPPED_DIRS = new Set(['node_modules', 'target', 'dist', '.git']);

// root の下のファイルを、root からの相対パス（/ 区切り）の並びで返す。シンボリックリンクは、たどらない。
export function listFiles(root: string, dir = ''): string[] {
    const entries = readdirSync(join(root, dir), { withFileTypes: true });
    return entries.flatMap((entry) => {
        const path = dir === '' ? entry.name : `${dir}/${entry.name}`;
        if (entry.isDirectory()) return SKIPPED_DIRS.has(entry.name) ? [] : listFiles(root, path);
        return entry.isFile() ? [path] : [];
    });
}

// 検査の対象にしない、わざと違反したファイルの置き場と、テストのフォルダか。
export function isUnderTests(path: string): boolean {
    return path.split('/').includes('tests');
}

// ファイルの中身を文字で読む。
export function readText(root: string, path: string): string {
    return readFileSync(join(root, path), 'utf8');
}
