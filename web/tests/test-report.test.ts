// テスト結果の1ページ（scripts/test-report/）のテスト。cargo test の文字出力と、JUnit の XML を読み、表にまとめる。
// mkdtempSync は、重ならない名前の一時フォルダを作る。rmSync は消す（force は無くても失敗にしない、recursive は中ごと）。
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
// afterEach は、各テストのあとに動かす処理を登録する。describe はテストのまとまり、test は 1 つのテスト、expect は値を確かめる。
import { afterEach, describe, expect, test } from 'vitest';
import { cargoProblem, parseCargo, parseJunit, stripAnsi, toJunit } from '../scripts/test-report/junit.mts';
import type { TestCase } from '../scripts/test-report/junit.mts';
import { renderHtml, renderMarkdown } from '../scripts/test-report/render.mts';
import { buildReport } from '../scripts/test-report/report.mts';

// cargo test の出力の見本。1つ目の実行（単体テスト）に、成功・失敗・飛ばしがあり、2つ目は Doc-tests。
// テンプレート文字列（`...`）は、複数行を書ける。中の \` は ` そのもの。
const CARGO = `   Compiling paint-domain v0.1.0
     Running unittests src/lib.rs (target/debug/deps/paint_domain-a685cb53680b5892)

running 3 tests
test color::tests::黒と白は線形でも0と1 ... ok
test color::tests::割れる ... FAILED
test color::tests::後で直す ... ignored, 理由あり

failures:

---- color::tests::割れる stdout ----

thread 'color::tests::割れる' panicked at src/color.rs:9:5:
assertion \`left == right\` failed

failures:
    color::tests::割れる

test result: FAILED. 1 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s

   Doc-tests paint_domain

running 1 test
test src/lib.rs - (line 3) ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
`;

// 成功のテスト 1 件の見本。ほかの見本は、{ ...CASE, 項目: 値 } のように、これの一部だけ替えて作る。
const CASE: TestCase = { suite: 's', name: 'a', status: 'passed', seconds: 0, message: '' };

describe('cargo test の文字出力を読む', () => {
    // describe の中の const は、中の test 全部から使える。
    const cases = parseCargo(CARGO);

    test('テスト1つが1件になり、成功・失敗・飛ばしを見分ける', () => {
        // toEqual は、中身が同じかを深く比べる。toBe は、同じ値か。toContain は、含むか。cases[0]?.name の ?. は、無ければ undefined。
        expect(cases.map((item) => item.status)).toEqual(['passed', 'failed', 'skipped', 'passed']);
        expect(cases[0]?.name).toBe('color::tests::黒と白は線形でも0と1');
    });

    test('実行の見出しから、バイナリの名前と Doc-tests を組の名前にする', () => {
        expect(cases.map((item) => item.suite)).toEqual([
            'paint_domain',
            'paint_domain',
            'paint_domain',
            'paint_domain (doc)',
        ]);
    });

    test('失敗したテストには、失敗の説明がつく', () => {
        expect(cases[1]?.message).toContain('panicked at src/color.rs:9:5');
        expect(cases[0]?.message).toBe('');
    });

    test('色の記号（ANSI）が混じっていても読める', () => {
        // \u001b は、ESC という文字。色の記号（ANSI）を、わざと混ぜる。
        const colored = CARGO.replace('... ok', '... \u001b[32mok\u001b[0m');
        expect(stripAnsi('\u001b[1m\u001b[32mok\u001b[0m')).toBe('ok');
        expect(parseCargo(colored)[0]?.status).toBe('passed');
    });

    test('テストが1つも無い出力は空の並びになる', () => {
        expect(parseCargo('running 0 tests\n')).toEqual([]);
    });
});

describe('cargo test の出力が読めたかを確かめる', () => {
    test('「test result:」の数と、数えた件数が合えば、問題なし（null）', () => {
        expect(cargoProblem(CARGO, parseCargo(CARGO))).toBeNull();
    });

    test('「test result:」の行が1つも無ければ（途中で切れた出力）、理由を返す', () => {
        const cut = CARGO.slice(0, CARGO.indexOf('test result:'));
        expect(cargoProblem(cut, parseCargo(cut))).toContain('test result:');
        expect(cargoProblem('', [])).toContain('test result:');
    });

    test('成功・失敗・飛ばしの合計と、数えた件数が合わなければ、両方の数を含む理由を返す', () => {
        const fewer = parseCargo(CARGO).slice(1);
        const reason = cargoProblem(CARGO, fewer);
        expect(reason).toContain('4');
        expect(reason).toContain('3');
    });
});

describe('JUnit の XML を書いて、読み戻す', () => {
    const tricky: TestCase = { suite: 'a&b', name: '<と>と"と\'と&', status: 'failed', seconds: 1.5, message: '<x>&' };

    test('書いたものを読むと、同じ並びに戻る', () => {
        const cases: TestCase[] = [tricky, { ...CASE, status: 'skipped' }, CASE];
        expect(parseJunit(toJunit(cases))).toEqual(cases);
    });

    test('Vitest の形（失敗は failure、飛ばしは skipped、中身が空のテストも自己終了の形）を読める', () => {
        // XML の &gt; は > の書き方。自己終了（<skipped/>）の形も混ぜる。
        const xml = `<testsuites><testsuite name="t.ts">
<testcase classname="t.ts" name="外 &gt; 内" time="0.5"></testcase>
<testcase classname="t.ts" name="落ちる" time="0.1"><failure message="差が出た" type="AssertionError">詳しい説明</failure></testcase>
<testcase classname="t.ts" name="飛ばす" time="0"><skipped/></testcase>
<testcase classname="t.ts" name="自己終了" time="0.2"/>
</testsuite></testsuites>`;
        const cases = parseJunit(xml);
        expect(cases.map((item) => [item.name, item.status])).toEqual([
            ['外 > 内', 'passed'],
            ['落ちる', 'failed'],
            ['飛ばす', 'skipped'],
            ['自己終了', 'passed'],
        ]);
        expect(cases[1]?.message).toContain('差が出た');
        expect(cases[3]?.seconds).toBe(0.2);
    });

    test('testcase が無い XML は空の並び', () => {
        expect(parseJunit('<testsuites/>')).toEqual([]);
    });
});

describe('Markdown と HTML のまとめ', () => {
    const groups = [
        // as const は、'failed' を、ただの文字でなく、その文字そのものの型として扱う印。
        { title: 'cargo test', cases: [CASE, { ...CASE, name: 'b|c', status: 'failed' as const, message: '壊れた' }] },
        { title: 'vitest', cases: [{ ...CASE, status: 'skipped' as const }] },
    ];

    test('Markdown は、種類ごとの成功・失敗・飛ばしの表と、失敗の一覧を出す', () => {
        const text = renderMarkdown(groups);
        expect(text).toContain('| cargo test | 1 | 1 | 0 |');
        expect(text).toContain('| vitest | 0 | 0 | 1 |');
        expect(text).toContain('b\\|c');
        expect(text).toContain('壊れた');
    });

    test('失敗が無ければ、失敗の一覧の見出しを出さない', () => {
        expect(renderMarkdown([groups[1] ?? { title: '', cases: [] }])).not.toContain('失敗したテスト');
    });

    test('説明に ``` があっても、枠（コードブロック）は、それより長い ```` で囲み、崩れない', () => {
        const message = '前\n```\nrm -rf\n```\n後';
        const text = renderMarkdown([{ title: 'cargo test', cases: [{ ...CASE, status: 'failed', message }] }]);

        expect(text).toContain('  ````\n');
        // 枠の行（4 つの `）は、はじめと終わりの 2 行だけ。中の ``` は枠にならない。
        expect(text.split('\n').filter((line) => line.trim() === '````')).toHaveLength(2);
    });

    test('テスト名に ` があっても、名前を囲む記号は、中の ` より長くする', () => {
        const text = renderMarkdown([{ title: 'cargo test', cases: [{ ...CASE, name: 'a`b', status: 'failed' }] }]);
        expect(text).toContain('``a`b``');
    });

    test('読めなかった種類は、「結果を読めませんでした」と理由を、Markdown と HTML に出す', () => {
        const groups2 = [{ title: 'cargo test', cases: [], problem: '<理由>' }];
        expect(renderMarkdown(groups2)).toContain('結果を読めませんでした');
        expect(renderMarkdown(groups2)).toContain('<理由>');
        expect(renderHtml(groups2)).toContain('&lt;理由&gt;');
    });

    test('HTML は、題名や説明の中の記号をそのまま文字にして、スクリプトを持たない', () => {
        const html = renderHtml([{ title: '<b>', cases: [{ ...CASE, name: '<script>x</script>', status: 'failed' }] }]);
        expect(html).toContain('&lt;script&gt;x&lt;/script&gt;');
        expect(html).not.toContain('<script');
    });
});

describe('フォルダから1ページを作る', () => {
    // made は、作った一時フォルダの場所を覚えておく（string[] は文字の並びの型）。
    const made: string[] = [];

    afterEach(() => {
        // splice(0) は、並びを空にして、取り出した中身を返す。自分で作ったフォルダだけを消す。
        made.splice(0).forEach((dir) => rmSync(dir, { force: true, recursive: true }));
    });

    test('cargo-test.txt と vitest.xml から、cargo.xml・index.html・summary.md を書き、まとめを返す', () => {
        const dir = mkdtempSync(join(tmpdir(), 'paint-report-'));
        made.push(dir);
        writeFileSync(join(dir, 'cargo-test.txt'), CARGO);
        writeFileSync(join(dir, 'vitest.xml'), toJunit([CASE]));

        const summary = buildReport(dir);

        expect(summary).toContain('| cargo test | 2 | 1 | 1 |');
        expect(summary).toContain('| vitest | 1 | 0 | 0 |');
        expect(readFileSync(join(dir, 'summary.md'), 'utf8')).toBe(summary);
        expect(readFileSync(join(dir, 'index.html'), 'utf8')).toContain('<table');
        expect(parseJunit(readFileSync(join(dir, 'cargo.xml'), 'utf8'))).toHaveLength(4);
    });

    test('cargo-test.txt が途中で切れていたら、サマリに「結果を読めませんでした」を出す（成功と見せない）', () => {
        const dir = mkdtempSync(join(tmpdir(), 'paint-report-'));
        made.push(dir);
        writeFileSync(join(dir, 'cargo-test.txt'), CARGO.slice(0, CARGO.indexOf('test result:')));

        const summary = buildReport(dir);

        expect(summary).toContain('結果を読めませんでした');
        expect(readFileSync(join(dir, 'index.html'), 'utf8')).toContain('結果を読めませんでした');
    });

    test('フォルダそのものが無くても（検査が早く落ちたとき）、失敗にせず、結果が無いことを書いたまとめを返す', () => {
        const dir = join(tmpdir(), `paint-report-none-${process.pid}`);
        expect(buildReport(dir)).toContain('テスト結果のファイルがありません');
    });

    test('何も無いフォルダでも、結果が無いことを書いたまとめを返す', () => {
        const dir = mkdtempSync(join(tmpdir(), 'paint-report-'));
        made.push(dir);
        expect(buildReport(dir)).toContain('テスト結果のファイルがありません');
    });
});

describe('cargo test が2回分続く cargo-test.txt（本体の段と、最後の見本の絵の段）', () => {
    const made: string[] = [];

    afterEach(() => {
        made.splice(0).forEach((dir) => rmSync(dir, { force: true, recursive: true }));
    });

    test('cargo-test.txt に cargo test が2回分（本体と最後の見本の絵の段）続いても、2回目のテストも読み、読み落としにしない', () => {
        const dir = mkdtempSync(join(tmpdir(), 'paint-report-'));
        made.push(dir);
        // 最後の段（ゴールデン画像）が足す分の見本。cargo test の出力の見本（CARGO）の続きに、そのまま続ける。
        const golden = `     Running tests/golden.rs (target/debug/deps/golden-0123456789abcdef)

running 1 test
test 見本の絵は今の出力と各チャンネル1以内で一致する ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.10s
`;
        // `${CARGO}${golden}` は、2つの文を続けた1つの文（check.sh の tee -a が、末尾に足した形）。
        writeFileSync(join(dir, 'cargo-test.txt'), `${CARGO}${golden}`);

        const summary = buildReport(dir);

        expect(summary).not.toContain('結果を読めませんでした');
        // map((item) => item.name) は、テストの並びから、名前だけの並びを作る。toContain は、並びに含むか。
        expect(parseJunit(readFileSync(join(dir, 'cargo.xml'), 'utf8')).map((item) => item.name)).toContain(
            '見本の絵は今の出力と各チャンネル1以内で一致する',
        );
    });
});
