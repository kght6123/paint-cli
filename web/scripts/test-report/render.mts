// テスト結果を、Markdown（ジョブのサマリ用）と、スクリプトを持たない1枚の HTML（Artifacts 用）にまとめる部品。
import { escapeXml } from './junit.mts';
import type { TestCase } from './junit.mts';

export type Group = { title: string; cases: TestCase[] };

type Counts = { passed: number; failed: number; skipped: number };

// 失敗の説明の長さの上限。サマリは 1MiB までなので、長い説明は切る。
const MESSAGE_LIMIT = 600;
const FAILED_LIMIT = 50;

function count(cases: TestCase[]): Counts {
    return {
        passed: cases.filter((item) => item.status === 'passed').length,
        failed: cases.filter((item) => item.status === 'failed').length,
        skipped: cases.filter((item) => item.status === 'skipped').length,
    };
}

function cut(text: string): string {
    return text.length > MESSAGE_LIMIT ? `${text.slice(0, MESSAGE_LIMIT)}…` : text;
}

// 表の中の | と改行は、そのままだと表が崩れるので替える。
function cell(text: string): string {
    return text.replaceAll('|', '\\|').replaceAll('\n', ' ');
}

export function renderMarkdown(groups: Group[]): string {
    const rows = groups.map((group) => {
        const total = count(group.cases);
        return `| ${group.title} | ${total.passed} | ${total.failed} | ${total.skipped} |`;
    });
    const failed = groups.flatMap((group) =>
        group.cases.filter((item) => item.status === 'failed').map((item) => ({ group: group.title, item })),
    );
    const lines = ['## テスト結果', '', '| 種類 | 成功 | 失敗 | 飛ばし |', '| --- | ---: | ---: | ---: |', ...rows];
    if (failed.length > 0) {
        lines.push('', `### 失敗したテスト（${failed.length} 件）`, '');
        failed.slice(0, FAILED_LIMIT).forEach(({ group, item }) => {
            lines.push(
                `- ${group}: \`${cell(item.name)}\``,
                '',
                '  ```',
                `  ${cut(item.message).replaceAll('\n', '\n  ')}`,
                '  ```',
            );
        });
    }
    return `${lines.join('\n')}\n`;
}

const STYLE =
    'body{font:14px sans-serif;margin:1.5em}table{border-collapse:collapse}td,th{border:1px solid #ccc;padding:2px 8px}.failed{background:#fdd}.skipped{background:#eee}pre{white-space:pre-wrap}';

export function renderHtml(groups: Group[]): string {
    const summary = groups.map((group) => {
        const total = count(group.cases);
        return `<tr><td>${escapeXml(group.title)}</td><td>${total.passed}</td><td>${total.failed}</td><td>${total.skipped}</td></tr>`;
    });
    const details = groups.map((group) => {
        const rows = group.cases.map(
            (item) =>
                `<tr class="${item.status}"><td>${escapeXml(item.suite)}</td><td>${escapeXml(item.name)}</td><td>${item.status}</td><td><pre>${escapeXml(cut(item.message))}</pre></td></tr>`,
        );
        return `<details${group.cases.some((item) => item.status === 'failed') ? ' open' : ''}><summary>${escapeXml(group.title)}（${group.cases.length} 件）</summary><table>${rows.join('')}</table></details>`;
    });
    return `<!doctype html><html lang="ja"><meta charset="utf-8"><title>テスト結果</title><style>${STYLE}</style><h1>テスト結果</h1><table><tr><th>種類</th><th>成功</th><th>失敗</th><th>飛ばし</th></tr>${summary.join('')}</table>${details.join('')}</html>\n`;
}
