import type { StorybookConfig } from '@storybook/react-vite';

// ストーリーは web/src の部品のすぐ隣の *.stories.tsx から集める。
const config: StorybookConfig = {
    stories: ['../src/**/*.stories.@(ts|tsx)'],
    // 操作テスト（play 関数）を Vitest で動かす公式の拡張。設定は .storybook/vitest.config.ts。
    addons: ['@storybook/addon-vitest'],
    framework: {
        name: '@storybook/react-vite',
        // web/vite.config.ts は vp 専用の項目（lint・fmt）を含むので、Storybook 専用の設定を読ませる。
        options: { builder: { viteConfigPath: '.storybook/vite.config.ts' } },
    },
};

export default config;
