// フォルダの中の cargo-test.txt（cargo test の出力）と *.xml（JUnit。Vitest が書く）を読み、cargo.xml・index.html・summary.md を書く。
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { parseCargo, parseJunit, toJunit } from './junit.mts';
import type { TestCase } from './junit.mts';
import { renderHtml, renderMarkdown } from './render.mts';
import type { Group } from './render.mts';

const CARGO_TEXT = 'cargo-test.txt';
const CARGO_XML = 'cargo.xml';
const NO_RESULT = '## テスト結果\n\nテスト結果のファイルがありません。\n';

// 種類の表示名。ファイルの名前（拡張子なし）から決める。知らない名前は、そのまま出す。
const TITLES: Record<string, string> = { cargo: 'cargo test', vitest: 'vitest' };

function read(dir: string, file: string): TestCase[] {
    return parseJunit(readFileSync(join(dir, file), 'utf8'));
}

// 戻り値は、サマリ（Markdown）。ジョブのサマリに追記するため、そのまま標準出力に出す。
export function buildReport(dir: string): string {
    // 検査が早く落ちたときは、フォルダそのものが無い。失敗にせず、無いことだけを書く。
    if (!existsSync(dir)) return NO_RESULT;
    if (existsSync(join(dir, CARGO_TEXT))) {
        writeFileSync(join(dir, CARGO_XML), toJunit(parseCargo(readFileSync(join(dir, CARGO_TEXT), 'utf8'))));
    }
    const files = readdirSync(dir)
        .filter((file) => file.endsWith('.xml'))
        .sort();
    const groups: Group[] = files.map((file) => {
        const name = file.replace(/\.xml$/, '');
        return { title: TITLES[name] ?? name, cases: read(dir, file) };
    });
    const summary = groups.length === 0 ? NO_RESULT : renderMarkdown(groups);

    writeFileSync(join(dir, 'index.html'), renderHtml(groups));
    writeFileSync(join(dir, 'summary.md'), summary);
    return summary;
}
