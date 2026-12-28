import babel from '@rolldown/plugin-babel';
import tailwindcss from '@tailwindcss/vite';
import react, { reactCompilerPreset } from '@vitejs/plugin-react';
import { defineConfig, lazyPlugins } from 'vite-plus';
import { LINT_OVERRIDES, LINT_RULES } from './lint/rules.ts';

// tests/lint-violations.test.ts が、型の検査を切って tests/violations/ だけを検査するときに立てる
const onlyViolations = process.env.PAINT_LINT_VIOLATIONS === '1';

export default defineConfig({
    lint: {
        // tests/violations は、わざと違反したファイル。普段は検査せず、tests/lint-violations.test.ts だけが読む
        ignorePatterns: ['dist/**', 'node_modules/**', 'tests/violations/**'],
        jsPlugins: ['./lint/paint-plugin.ts'],
        plugins: ['typescript', 'react', 'vitest', 'oxc'],
        options: { denyWarnings: true, typeAware: !onlyViolations, typeCheck: !onlyViolations },
        rules: LINT_RULES,
        overrides: LINT_OVERRIDES,
    },
    fmt: {
        printWidth: 120,
        tabWidth: 4,
        singleQuote: true,
        ignorePatterns: ['dist/**', 'tests/violations/**'],
    },
    test: { exclude: ['node_modules/**', 'tests/violations/**'] },
    plugins: lazyPlugins(() => [tailwindcss(), react(), babel({ presets: [reactCompilerPreset()] })]),
});
