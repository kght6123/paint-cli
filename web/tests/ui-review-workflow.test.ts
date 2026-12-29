// 画面の差分の workflow（.github/workflows/ui-review*.yml）の中身のテスト。YAML を読み込む部品は足さず、行で読む。
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, test } from 'vitest';
import { WEB } from './tree.ts';

// join は、場所をつなぐ。WEB は web/ のフォルダ、'..' はその 1 つ上（リポジトリの一番上）。
const WORKFLOWS = join(WEB, '..', '.github/workflows');
// as const は付けない。文字の並び（string[]）として、test.each に渡す。
const FILES = ['ui-review.yml', 'ui-review-publish.yml', 'ui-review-approve.yml'];

// ファイル 1 つを文字として読む。readFileSync(場所, 'utf8') は、ファイルを UTF-8 の文字として読む。
function read(file: string): string {
    return readFileSync(join(WORKFLOWS, file), 'utf8');
}

// 「run:」の中身の行（1 行の run: と、| で始まる複数行）を集める。コメントの行は除く。
function runLines(text: string): string[] {
    // split('\n') は、行ごとの並びにする。found は、集めた行の入れ物（string[] は文字の並びの型）。let は、あとで値を替えられる変数（const は替えられない）。indent は、いま読んでいる run: の字下げ（-1 は、run: の中ではない）。
    const lines = text.split('\n');
    const found: string[] = [];
    let indent = -1;
    // for (const x of 並び) は、並びの要素を 1 つずつ取り出してくり返す。
    for (const line of lines) {
        // 正規表現の ( ) は、合った所を取り出す。\s* は空白の連続、(?:- )? は「- 」があってもなくてもよい（取り出さない）、(.*) は残りの全部。exec は、合えば [全体, 1 番目, 2 番目] の並び、合わなければ null。
        const key = /^(\s*)(?:- )?run:\s*(.*)$/.exec(line);
        // trimStart() は、行頭の空白を取る。取る前と後の長さの差が、この行の字下げ。
        const own = line.length - line.trimStart().length;
        // key が null でない（run: の行）とき。
        if (key) {
            // key[1]?.length の ?. は、key[1] が無ければ undefined にして止まらない。?? 0 は、undefined のとき 0。
            indent = (key[1]?.length ?? 0) + (line.trimStart().startsWith('- ') ? 2 : 0);
            // && は「かつ」。| の行（複数行の始まり）でなければ、同じ行に書かれたコマンドとして集める。push は、並びの終わりに足す。
            if (key[2] && key[2] !== '|') found.push(key[2]);
        } else if (indent >= 0 && line.trim() !== '' && own > indent) {
            // startsWith('#') は、文字が # で始まるか。コメントの行は集めない。
            if (!line.trim().startsWith('#')) found.push(line);
        } else if (line.trim() !== '') {
            indent = -1;
        }
    }
    return found;
}

// 手順（- で始まる塊）のうち、文字を含む 1 つを返す。
function stepWith(text: string, needle: string): string {
    // split(正規表現) は、合った所で切る。 {6} は空白が 6 個、m は行ごとに ^ を見るフラグ。ここでは、手順の先頭の「      - 」で切る。
    const steps = text.split(/^ {6}- /m);
    // find は、条件に合う最初の 1 つ（無ければ undefined）。a ?? b は、a が undefined のとき b。
    return steps.find((step) => step.includes(needle)) ?? '';
}

describe('workflow の run: に、誰でも書ける値を直接入れない', () => {
    // test.each(並び)(名前, 関数) は、値ごとにテストを作る。%s は、名前の中に値を入れる印。
    test.each(FILES)('%s の run: に ${{ }} が無い（値は env: 経由で読む）', (file) => {
        const runs = runLines(read(file));
        expect(runs.length).toBeGreaterThan(0);
        // filter は、条件に合う要素だけ残す。toEqual([]) は、空の並びと同じ（1 行も無い）こと。
        expect(runs.filter((line) => line.includes('${{'))).toEqual([]);
    });
});

describe('ui-review.yml は、base の先頭ではなく merge-base と比べる', () => {
    const text = read('ui-review.yml');

    test('merge-base を求める手順があり、求められなければ止まる（失敗を許さない）', () => {
        // toContain は、文の中に含むこと。not は、その逆。
        const step = stepWith(text, 'name: 比べる相手（merge-base）を求める');
        expect(step).toContain('git merge-base "$BASE_TIP" HEAD');
        expect(step).toContain('exit 1');
        expect(step).not.toContain('continue-on-error');
    });

    test('merge-base は BASE_SHA に書き、base の Storybook の取り出しと撮影（report.json の base）より前に求める', () => {
        const step = stepWith(text, 'name: 比べる相手（merge-base）を求める');
        expect(step).toContain('echo "BASE_SHA=$sha" >> "$GITHUB_ENV"');
        // indexOf は、文が最初に出る位置。小さい方が先に流れる。
        const at = (needle: string) => text.indexOf(needle);
        expect(at('比べる相手（merge-base）を求める')).toBeLessThan(at('git worktree add "'));
        expect(at('git worktree add "')).toBeLessThan(at('node web/scripts/ui-review/capture.mts'));
        // BASE_SHA は、merge-base の手順以外では、値を決めない（env: で上書きしない）。
        expect(text.split('\n').filter((line) => /^\s*BASE_SHA:/.test(line))).toEqual([]);
    });

    test('base の先頭の SHA は、merge-base を求める手順の env だけで使う', () => {
        const uses = text.split('\n').filter((line) => line.includes('github.event.pull_request.base.sha'));
        expect(
            uses.filter((line) => !line.includes('BASE_TIP: ')).filter((line) => !line.trim().startsWith('#')),
        ).toEqual([]);
    });

    test('merge-base を求めるために、履歴を全部取る（fetch-depth: 0）', () => {
        expect(text).toContain('fetch-depth: 0');
    });
});
