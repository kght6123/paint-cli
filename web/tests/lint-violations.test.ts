import { spawnSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import { join, relative } from 'node:path';
import { describe, expect, test } from 'vitest';

type Diagnostic = { code: string; filename: string; message: string; severity: string; help?: string };

const ROOT = join(import.meta.dirname, '..');
const VIOLATIONS = 'tests/violations';
const IMPORTS = 'eslint(no-restricted-imports)';
// 名前の決まりどおり（react/*.tsx と、段ごとの *.tsx）なら no-restricted-imports。それ以外の違反だけ、ここに書く。
const OTHER_CODES: Record<string, string> = {
    'react/context-provider.tsx': 'paint(no-context-element)',
    'react/context-consumer.tsx': 'paint(no-context-element)',
    'react/dangerously.tsx': 'react(no-danger)',
    'react/explicit-any.ts': 'typescript(no-explicit-any)',
    'react/ts-ignore.ts': 'typescript(ban-ts-comment)',
    'react/console-log.ts': 'eslint(no-console)',
    'react/long-function.ts': 'eslint(max-lines-per-function)',
    'react/test-only.test.ts': 'vitest(no-focused-tests)',
    'react/test-skip.test.ts': 'vitest(no-disabled-tests)',
    'react/test-english-title.test.ts': 'vitest(valid-title)',
    'components/atoms/calls-fetch.tsx': 'eslint(no-restricted-globals)',
    'components/templates/uses-event-source.tsx': 'eslint(no-restricted-globals)',
};

function listFiles(dir: string): string[] {
    const entries = readdirSync(join(ROOT, dir), { withFileTypes: true });
    return entries.flatMap((entry) =>
        entry.isDirectory() ? listFiles(join(dir, entry.name)) : [join(dir, entry.name)],
    );
}

function runLint(): Diagnostic[] {
    const bin = join(ROOT, 'node_modules/.bin/vp');
    const run = spawnSync(bin, ['lint', '--no-ignore=config', '--format', 'json', VIOLATIONS], {
        cwd: ROOT,
        encoding: 'utf8',
        env: { ...process.env, PAINT_LINT_VIOLATIONS: '1' },
        maxBuffer: 64 * 1024 * 1024,
    });
    return (JSON.parse(run.stdout) as { diagnostics: Diagnostic[] }).diagnostics;
}

const diagnostics = runLint();
const files = listFiles(VIOLATIONS).map((file) => relative(VIOLATIONS, file));
const okFiles = files.filter((file) => file.startsWith('ok/'));
const badFiles = files.filter((file) => !file.startsWith('ok/'));

function errorsOf(file: string): Diagnostic[] {
    return diagnostics.filter((d) => d.filename === join(VIOLATIONS, file) && d.severity === 'error');
}

describe('わざと違反したファイルは、全部赤になる', () => {
    test.each(badFiles)('%s は、決めた規則で止まる', (file) => {
        const expected = OTHER_CODES[file] ?? IMPORTS;
        const codes = errorsOf(file).map((d) => d.code);
        expect(codes).toContain(expected);
    });

    test('止めた import には、日本語で直し方が付く', () => {
        const helps = badFiles.filter((file) => OTHER_CODES[file] === undefined).flatMap((file) => errorsOf(file));
        const restricted = helps.filter((d) => d.code === IMPORTS);
        expect(restricted.every((d) => /[ぁ-ん]/.test(d.help ?? ''))).toBe(true);
    });

    test('react の複数行の import と、分けた import は、禁止の名前だけを止める', () => {
        const messages = (file: string) =>
            errorsOf(file)
                .map((d) => d.message)
                .join('\n');
        expect(errorsOf('react/multiline-import.tsx').length).toBe(1);
        expect(errorsOf('react/split-imports.tsx').length).toBe(1);
        expect(messages('react/split-imports.tsx')).toContain('useState');
    });
});

describe('通ってよい書き方は、止まらない', () => {
    test.each(okFiles)('%s は、何も指摘されない', (file) => {
        const found = diagnostics.filter((d) => d.filename === join(VIOLATIONS, file));
        expect(found).toEqual([]);
    });
});
