// 自作の検査が共通で使う、ファイルの探し方。
// readdirSync は、フォルダの中身の一覧を読む。readFileSync は、ファイルの中身を読む。node:... は、Node に入っている部品。
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

// 中を見ないフォルダの名前。ライブラリと git の中身は、どこにあっても見ない。
// new Set([...]) は、重複しない値の集まり。.has(値) で、入っているかを調べる。
const SKIPPED_ANYWHERE = new Set(['node_modules', '.git']);
// ビルドの出力（target、dist）は、リポジトリの一番上と web/ の直下だけ見ない。ほかの場所の同じ名前のフォルダ（src/dist など）は、ふつうのフォルダとして見る。
const SKIPPED_AT_TOP = new Set(['target', 'dist']);
const TOP_DIRS = new Set(['', 'web']);

// root の下のファイルを、root からの相対パス（/ 区切り）の並びで返す。シンボリックリンクは、たどらない。
// withLinks が true なら、シンボリックリンクも「ファイル」として並びに入れる（中身は読まず、名前だけ見る検査のため）。
// export は、外のファイルから読めるようにする。dir = '' と withLinks = false は、引数の既定値。戻り値の型 string[] は、文字の並び。
// 再帰は、関数が自分自身を呼ぶ書き方。フォルダの中を、深さに関係なく読める。
export function listFiles(root: string, dir = '', withLinks = false): string[] {
    // withFileTypes: true を付けると、名前だけでなく、フォルダかファイルかも分かる（Dirent）。
    const entries = readdirSync(join(root, dir), { withFileTypes: true });
    // flatMap は、1つずつ並びに直してから、1本の並びにつなぐ。[] を返せば、その要素は無かったことになる。
    return entries.flatMap((entry) => {
        // `a === '' ? A : B` は、条件が真なら A、偽なら B。`${...}` は、文字に値を埋め込むテンプレート文字列。
        const path = dir === '' ? entry.name : `${dir}/${entry.name}`;
        // if (条件) 式; は、中括弧なしの短い if。フォルダなら、除くフォルダは空の並び、それ以外は中を読む。
        // `A || (B && C)` は「A か、B かつ C」。ビルドの出力は、親が一番上か web/ のときだけ除く。
        if (entry.isDirectory()) {
            const skipped = SKIPPED_ANYWHERE.has(entry.name) || (SKIPPED_AT_TOP.has(entry.name) && TOP_DIRS.has(dir));
            return skipped ? [] : listFiles(root, path, withLinks);
        }
        // 通常のファイルなら [path]。シンボリックリンクは、withLinks のときだけ [path]、それ以外は空の並び。
        return entry.isFile() || (withLinks && entry.isSymbolicLink()) ? [path] : [];
    });
}

// 検査の対象にしない、web/tests/（テストと、わざと違反した見本の置き場）の中か。
// ほかの場所の tests/ という名前のフォルダ（web/src/components/atoms/tests/ など）は、ふつうのフォルダとして見る。
// startsWith は、先頭が一致するか。
export function isUnderTests(path: string): boolean {
    return path.startsWith('web/tests/');
}

// ファイルの中身を文字で読む。
// readFileSync(場所, 'utf8') は、ファイルを UTF-8 の文字として読む。join は、パスをつなぐ。
export function readText(root: string, path: string): string {
    return readFileSync(join(root, path), 'utf8');
}
