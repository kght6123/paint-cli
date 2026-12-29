// 自作の検査の入口（checks/run.mts）と、check.sh・CI への組み込みのテスト。
import { spawnSync } from 'node:child_process';
import { copyFileSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, test } from 'vitest';
import { DISABLE_WORDS, WEB, makeTree, runChecks } from './tree.ts';

// join(WEB, '..') は、web/ の1つ上（リポジトリの一番上）。
const REPO = join(WEB, '..');
const STORY_MISSING = { 'web/src/components/atoms/Button.tsx': 'x\n' };

// test.each([[名前, 値], ...]) は、組の並びで、組ごとにテストを作る。_name は、使わない引数の名前（先頭の _ は「使わない」の印）。
describe('checks/run.mts は、違反があれば終了コード 1', () => {
    test.each([
        ['JS のファイル', { 'a.js': 'x\n' }],
        ['検査を黙らせるコメント', { 'web/src/a.ts': `// ${DISABLE_WORDS[2]}\n` }],
        ['ストーリーの無い部品', STORY_MISSING],
        [
            '順番の崩れた部品',
            {
                'web/src/a.tsx':
                    'export function A() {\n    const b = 1;\n    const c = useX();\n    return <p>{b}{c}</p>;\n}\n',
            },
        ],
    ])('%s があると赤で、見つけた場所を標準エラーに出す', (_name, files) => {
        const run = runChecks(makeTree(files));
        expect(run.status).toBe(1);
        expect(run.stderr).toContain('違反');
    });

    test('違反が無ければ緑', () => {
        expect(runChecks(makeTree({ 'web/src/a.ts': 'export const a = 1;\n' })).status).toBe(0);
    });

    test('このリポジトリ自身は、今の状態で緑', () => {
        const run = runChecks();
        expect(run.stderr).toBe('');
        expect(run.status).toBe(0);
    });
});

describe('web/check.sh は、Node の準備が無ければ飛ばさず失敗', () => {
    // check.sh を、node_modules の無い一時フォルダにコピーして動かす。env で CI の有無などを変える。
    // spawnSync は、別のコマンド（bash）を動かして、終わるまで待つ。cwd は動かす場所、env は渡す環境変数。env に PATH だけ渡し、CI や PAINT_LINT_VIOLATIONS を引き継がない。
    function runScript(args: string[], env: Record<string, string>) {
        const root = makeTree({ 'web/placeholder.txt': 'x\n' });
        copyFileSync(join(WEB, 'check.sh'), join(root, 'web/check.sh'));
        const run = spawnSync('bash', ['web/check.sh', ...args], {
            cwd: root,
            encoding: 'utf8',
            env: { PATH: process.env.PATH ?? '', ...env },
        });
        return { status: run.status, stderr: run.stderr };
    }

    test.each([[{}], [{ CI: 'true' }]])('node_modules が無いと、npm ci の案内を出して失敗（%o）', (env) => {
        const run = runScript(['lint'], env);
        expect(run.status).toBe(1);
        expect(run.stderr).toContain('npm ci');
    });

    test('PAINT_LINT_VIOLATIONS が付いていると失敗', () => {
        const run = runScript(['lint'], { PAINT_LINT_VIOLATIONS: '1' });
        expect(run.status).toBe(1);
        expect(run.stderr).toContain('PAINT_LINT_VIOLATIONS');
    });

    // runScript(['build'], {}) は、build の段を、node_modules の無い場所で動かす。toContain は、文字を含むか。
    test('build の段も、node_modules が無ければ失敗', () => {
        const run = runScript(['build'], {});
        expect(run.status).toBe(1);
        expect(run.stderr).toContain('npm ci');
    });

    test('知らない段の名前は失敗', () => {
        const run = runScript(['unknown'], {});
        expect(run.status).toBe(1);
        expect(run.stderr).toContain('使い方');
    });
});

describe('check.sh と CI の組み込み', () => {
    // [...文.matchAll(/正規表現/gm)] は、合った所を全部集める。m は行ごとに ^ $ を見るフラグ、g は全部。match[1] は、( ) で囲んだ所。
    const script = readFileSync(join(REPO, 'check.sh'), 'utf8');
    const stages = [...script.matchAll(/^step "(.*)"$/gm)].map((match) => match[1] ?? '');

    test('順番は 書式 → 画面のビルド → 静的解析 → 自作チェック → ユニット → ゴールデン画像 で、web の段が入っている', () => {
        const heads = stages.map((stage) => stage.slice(0, stage.indexOf('（')));
        expect(heads).toEqual([
            '書式',
            '書式',
            '画面のビルド',
            '静的解析',
            '静的解析',
            '自作チェック',
            '自作チェック',
            'ユニットテスト',
            'ユニットテスト',
            'ゴールデン画像',
        ]);
        expect(stages.filter((stage) => stage.includes('web'))).toHaveLength(5);
    });

    // script.indexOf(文) は、文が最初に出る位置（無ければ -1）。小さい方が先に流れる。(text: string) => ... は、文字を受け取る関数。
    test('画面のビルド（vp build）は、paint-web を作る cargo の段より前に流す', () => {
        const at = (text: string) => script.indexOf(text);
        expect(at('bash web/check.sh build')).toBeGreaterThan(0);
        expect(at('bash web/check.sh build')).toBeLessThan(at('cargo clippy'));
        expect(at('bash web/check.sh build')).toBeLessThan(at('cargo test'));
    });

    test('PAINT_LINT_VIOLATIONS は、check.sh にも CI にも書かない', () => {
        const ci = readFileSync(join(REPO, '.github/workflows/ci.yml'), 'utf8');
        expect(`${script}${ci}`).not.toMatch(/PAINT_LINT_VIOLATIONS=|PAINT_LINT_VIOLATIONS:/);
    });

    test('CI は、check.sh の前に Node を入れて npm ci を流す', () => {
        const ci = readFileSync(join(REPO, '.github/workflows/ci.yml'), 'utf8');
        // split('\n') は、行ごとの並びにする。
        const lines = ci.split('\n');
        const order = [/uses: actions\/setup-node@/, /run: npm ci/, /run: \.\/check\.sh$/].map((pattern) =>
            lines.findIndex((line) => pattern.test(line.trim().replace(/^- /, ''))),
        );
        expect(order.every((at) => at >= 0)).toBe(true);
        // [...order].sort((a, b) => a - b) は、コピーを小さい順に並べる（元の並びは変えない）。並べても同じなら、順番どおり。
        expect(order).toEqual([...order].sort((a, b) => a - b));
    });
});

// check.sh の、step "見出し…" の段の中身。step "…" の行から、次の step の手前まで。コメントの行（# で始まる）と、段の見出し（step の行）は数えない。cargo test を流す行だけを見る。
function stageBody(head: string): string[] {
    // indexOf は、文の中で最初に合う場所。slice(a, b) は、a から b の手前までを取り出す（b が undefined なら最後まで）。
    const script = readFileSync(join(REPO, 'check.sh'), 'utf8');
    const from = script.indexOf(`step "${head}`);
    const rest = script.slice(from + 1);
    const next = rest.indexOf('\nstep "');
    // split('\n') は、改行で区切って行の並びにする。trim() は前後の空白を除く。startsWith('#') は、# で始まるか。
    return rest
        .slice(0, next < 0 ? undefined : next)
        .split('\n')
        .filter((line) => !line.trim().startsWith('#'));
}

describe('check.sh の cargo test の段と最後の段', () => {
    // ゴールデン画像のテスト（golden.rs）は、最後の段で流す。cargo test の段では重ねて流さない（--skip で除く）。最後の段は絞り込まない（テスト名が変わっても抜けない）。
    test('cargo test の段は、ゴールデン画像のテストを --skip で除き、最後の段は絞り込まない', () => {
        // 段の中に cargo test の行が1つも無ければ、every が空の並びで真になって通ってしまうので、先に数を確かめる。
        const unit = stageBody('ユニットテスト（cargo test）').filter((line) => /^\s*cargo test\b/.test(line));
        expect(unit.length).toBeGreaterThan(0);
        // every は、全部の行が条件に合うか。/-- --skip \S+/ は、「-- --skip」のあとに、空白でない文字が続く形。
        expect(unit.every((line) => /-- --skip \S+/.test(line))).toBe(true);
        const golden = stageBody('ゴールデン画像').filter((line) => /^\s*cargo test\b/.test(line));
        expect(golden.length).toBeGreaterThan(0);
        // some は、1つでも条件に合う行があるか。ここでは、--skip が1行も無いことを確かめる。
        expect(golden.some((line) => line.includes('--skip'))).toBe(false);
    });

    test('PAINT_REPORT_DIR が決まっていれば、最後の段の出力も cargo-test.txt に足す（テスト結果から見本の絵の比較が消えない）', () => {
        // join('\n') は、行の並びを、改行でつないだ1つの文にする。toMatch は、文が正規表現に合うか。\$ と \/ と \. は、その記号そのものを表す。
        const golden = stageBody('ゴールデン画像').join('\n');
        expect(golden).toContain('PAINT_REPORT_DIR');
        expect(golden).toMatch(/tee -a "\$PAINT_REPORT_DIR\/cargo-test\.txt"/);
    });
});

describe('ゴールデン画像のテストは、どれも合計1回だけ流れる', () => {
    // golden.rs の全文。テストの関数名は、ここから実物を読む（名前が変わっても、このテストは追いかける）。
    // join(REPO, 'crates/...') は、場所をつなぐ。readFileSync(場所, 'utf8') は、ファイルを文字として読む。
    const goldenSource = readFileSync(join(REPO, 'crates/paint-cli/tests/golden.rs'), 'utf8');
    // matchAll は、正規表現に合う所を全部拾う。^\s*#\[test\] は、行頭の #[test]（// の説明の中の #[test] は数えない）。(?:#\[[^\]]*\]\s*)* は、間に入る別の属性（#[...]）が 0 個以上。そのあとの fn (名前)( が、テストの名前。m[1] は、括りで取り出した名前。m は、^ を行ごとに見る印。
    // [...x] は、x の中身を並びに広げる（スプレッド）。.map((m) => m[1]) は、並びの要素を1つずつ別の値に替える。ここでは、合った所から名前だけを取り出す。
    const goldenNames = [...goldenSource.matchAll(/^\s*#\[test\]\s*(?:#\[[^\]]*\]\s*)*fn ([^(\s]+)\(/gm)].map(
        (m) => m[1],
    );
    // cargo test の段の cargo test の行。
    const unit = stageBody('ユニットテスト（cargo test）').filter((line) => /^\s*cargo test\b/.test(line));

    // どのテストも合計1回。cargo のテスト名は「モジュールの道.関数名」で、--skip は名前の一部に合えば除く。
    // golden.rs の全テストを mod golden に入れ、--skip golden:: で除く。これで、25 件が cargo test の段では流れず、最後の段（絞り込まない）だけで流れる。
    test('golden.rs の全テストは mod golden の中にあり、cargo test の段の --skip が全部に合う（最後の段だけで1回）', () => {
        // テスト名を1つも読めていない（正規表現が外れた）と、下の every が空の並びで真になって通ってしまうので、先に数を確かめる。
        expect(goldenNames.length).toBeGreaterThan(0);
        // indexOf は、文の中で最初に合う場所（無ければ -1）。mod golden { は、最初の #[test] より前になければならない。
        const mod = goldenSource.indexOf('\nmod golden {');
        // toBeGreaterThan(-1) は、-1 より大きい（= 見つかった）。
        expect(mod).toBeGreaterThan(-1);
        // toBeLessThan は、より小さいか。mod が最初の #[test] より前（= 全部のテストが mod の中）。
        expect(mod).toBeLessThan(goldenSource.indexOf('#[test]'));
        // for (const 名前 of 並び) は、並びの要素を1つずつ取り出して、中を繰り返す。
        for (const line of unit) {
            // 正規表現.exec(文) は、合った所の情報（無ければ null）。?.[1] は、null でなければ括りの1番目を取る（?. は、null のとき失敗にせず undefined にする）。?? '' は、undefined のとき空の文にする。
            const skip = /-- --skip (\S+)/.exec(line)?.[1] ?? '';
            // skip が空だと、全部に合ってしまうので、必ず中身があることも確かめる。
            // not.toBe('') は、空の文ではないこと。
            expect(skip).not.toBe('');
            // `golden::${name}` は、cargo が付けるテスト名（モジュール名:: 関数名）。includes(skip) は、skip の文を含むか（--skip と同じ「名前の一部に合う」判定）。
            expect(goldenNames.every((name) => `golden::${name}`.includes(skip))).toBe(true);
        }
    });

    // --skip の名前が、ほかのテストを巻き込まない。cargo のテスト名に golden:: が入るのは、golden という名前のモジュールの中だけ。ワークスペースの .rs に、mod golden が golden.rs の1つだけなら、巻き込まない。
    test('mod golden は、ワークスペースで golden.rs の1つだけ（--skip golden:: がほかのテストを除かない）', () => {
        // readdirSync(場所, { recursive: true }) は、下のフォルダまで全部の名前を返す。endsWith('.rs') で、Rust のファイルだけ残す。
        // flatMap は、各要素から並びを作り、1つの並びにつなぐ。String(name) は、readdirSync の戻りの要素を文にそろえる。includes('target/') は、ビルドの出力の中を除く印。&& は「かつ」、! は「でない」。
        const files = ['crates', 'tools'].flatMap((top) =>
            readdirSync(join(REPO, top), { recursive: true })
                .map((name) => join(top, String(name)))
                .filter((name) => name.endsWith('.rs') && !name.includes('target/')),
        );
        // /\bmod golden\b/ の \b は単語の切れ目。.test(文) は、合うか。合うファイルだけ残す。
        const holders = files.filter((file) => /\bmod golden\b/.test(readFileSync(join(REPO, file), 'utf8')));
        // toEqual は、中身が同じか。mod golden を持つのは、golden.rs だけ。
        expect(holders).toEqual(['crates/paint-cli/tests/golden.rs']);
    });
});
