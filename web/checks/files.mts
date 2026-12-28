// 自作の検査が共通で使う、ファイルの探し方。
// readdirSync は、フォルダの中身の一覧を読む。readFileSync は、ファイルの中身を読む。node:... は、Node に入っている部品。
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

// 中を見ないフォルダの名前。ライブラリ、ビルドの出力、git の中身。
// new Set([...]) は、重複しない値の集まり。.has(値) で、入っているかを調べる。
const SKIPPED_DIRS = new Set(['node_modules', 'target', 'dist', '.git']);

// root の下のファイルを、root からの相対パス（/ 区切り）の並びで返す。シンボリックリンクは、たどらない。
// export は、外のファイルから読めるようにする。dir = '' は、引数の既定値（渡さなければ空の文字）。戻り値の型 string[] は、文字の並び。
// 再帰は、関数が自分自身を呼ぶ書き方。フォルダの中を、深さに関係なく読める。
export function listFiles(root: string, dir = ''): string[] {
    // withFileTypes: true を付けると、名前だけでなく、フォルダかファイルかも分かる（Dirent）。
    const entries = readdirSync(join(root, dir), { withFileTypes: true });
    // flatMap は、1つずつ並びに直してから、1本の並びにつなぐ。[] を返せば、その要素は無かったことになる。
    return entries.flatMap((entry) => {
        // `a === '' ? A : B` は、条件が真なら A、偽なら B。`${...}` は、文字に値を埋め込むテンプレート文字列。
        const path = dir === '' ? entry.name : `${dir}/${entry.name}`;
        // if (条件) 式; は、中括弧なしの短い if。フォルダなら、除くフォルダは空の並び、それ以外は中を読む。
        if (entry.isDirectory()) return SKIPPED_DIRS.has(entry.name) ? [] : listFiles(root, path);
        // 通常のファイルなら [path]、シンボリックリンクなどなら空の並び。
        return entry.isFile() ? [path] : [];
    });
}

// 検査の対象にしない、わざと違反したファイルの置き場と、テストのフォルダか。
// path.split('/') は、/ で区切って並びにする。.includes('tests') は、その名前が並びに入っているか。
export function isUnderTests(path: string): boolean {
    return path.split('/').includes('tests');
}

// ファイルの中身を文字で読む。
// readFileSync(場所, 'utf8') は、ファイルを UTF-8 の文字として読む。join は、パスをつなぐ。
export function readText(root: string, path: string): string {
    return readFileSync(join(root, path), 'utf8');
}
