// フォルダの中の cargo-test.txt（cargo test の出力）と *.xml（JUnit。Vitest が書く）を読み、cargo.xml・index.html・summary.md を書く。
// node:fs と node:path は、Node に付いてくる部品（ファイルの読み書きと、場所のつなぎ）。名前をそろえて { } で読み込む。
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { cargoProblem, parseCargo, parseJunit, toJunit } from './junit.mts';
import type { TestCase } from './junit.mts';
import { renderHtml, renderMarkdown } from './render.mts';
import type { Group } from './render.mts';

// 読み書きするファイルの名前と、結果が無いときの文。
const CARGO_TEXT = 'cargo-test.txt';
const CARGO_XML = 'cargo.xml';
const NO_RESULT = '## テスト結果\n\nテスト結果のファイルがありません。\n';

// 種類の表示名。ファイルの名前（拡張子なし）から決める。知らない名前は、そのまま出す。
const TITLES: Record<string, string> = { cargo: 'cargo test', vitest: 'vitest' };

// JUnit の XML ファイル 1 つを、テストの並びにして返す。readFileSync(場所, 'utf8') は、ファイルを文字として読む。
function read(dir: string, file: string): TestCase[] {
    return parseJunit(readFileSync(join(dir, file), 'utf8'));
}

// 戻り値は、サマリ（Markdown）。ジョブのサマリに追記するため、そのまま標準出力に出す。
export function buildReport(dir: string): string {
    // 検査が早く落ちたときは、フォルダそのものが無い。失敗にせず、無いことだけを書く。existsSync は、あるかどうか。
    if (!existsSync(dir)) return NO_RESULT;
    // cargo test の出力があれば、JUnit の XML にして書き出す（Vitest と同じ形にそろえるため）。
    // 読めたかも確かめる（途中で切れた出力を、テストが 0 件の成功と見せないため）。理由は problem に持たせる。
    let cargoReason: string | null = null;
    if (existsSync(join(dir, CARGO_TEXT))) {
        const raw = readFileSync(join(dir, CARGO_TEXT), 'utf8');
        const parsed = parseCargo(raw);
        cargoReason = cargoProblem(raw, parsed);
        writeFileSync(join(dir, CARGO_XML), toJunit(parsed));
    }
    // readdirSync は、フォルダの中の名前の並び。endsWith は、文の終わりが合うか。sort() で名前順に並べる。
    const files = readdirSync(dir)
        .filter((file) => file.endsWith('.xml'))
        .sort();
    // 型 Group[] を書いて、map の結果の形を確かめる。file.replace(/\.xml$/, '') は、終わりの .xml を消す。
    const groups: Group[] = files.map((file) => {
        const name = file.replace(/\.xml$/, '');
        const group: Group = { title: TITLES[name] ?? name, cases: read(dir, file) };
        // cargo.xml の組にだけ、cargo の出力を確かめた理由を付ける。
        return name === 'cargo' && cargoReason ? { ...group, problem: cargoReason } : group;
    });
    const summary = groups.length === 0 ? NO_RESULT : renderMarkdown(groups);

    // writeFileSync(場所, 文) は、文をファイルに書く。
    writeFileSync(join(dir, 'index.html'), renderHtml(groups));
    writeFileSync(join(dir, 'summary.md'), summary);
    return summary;
}
