import { storybookTest } from '@storybook/addon-vitest/vitest-plugin';
import { playwright } from '@vitest/browser-playwright';
import { fileURLToPath } from 'node:url';
import { defineConfig, mergeConfig } from 'vitest/config';
import storybookViteConfig from './vite.config.ts';

// 全てのストーリーの play 関数を、本物のブラウザ（Chromium）で動かす Vitest 設定（npm run test-storybook）。
export default mergeConfig(
    storybookViteConfig,
    defineConfig({
        plugins: [storybookTest({ configDir: fileURLToPath(new URL('.', import.meta.url)) })],
        test: {
            name: 'storybook',
            browser: { enabled: true, headless: true, provider: playwright({}), instances: [{ browser: 'chromium' }] },
        },
    }),
);
