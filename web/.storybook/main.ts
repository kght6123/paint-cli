// import type { ... } は「型だけ」を読む。StorybookConfig は「この設定ファイルに書ける項目」の型で、書き間違いを編集中に教えてくれる。
import type { StorybookConfig } from '@storybook/react-vite';

// main.ts は Storybook 自身（Node.js 側）の設定。「どのファイルを集め、どう組み立てるか」を決める。
// ストーリーは web/src の部品のすぐ隣の *.stories.tsx から集める。
// const config: StorybookConfig は「config という入れ直さない名前で、型は StorybookConfig」。
const config: StorybookConfig = {
    // stories は、ストーリーを書いたファイルを探す場所の一覧。** は「何階層下でも」、* は「何でも」、
    // @(ts|tsx) は「ts か tsx のどちらか」。.. は 1 つ上のフォルダ（この main.ts は .storybook の中にある）。
    stories: ['../src/**/*.stories.@(ts|tsx)'],
    // 操作テスト（play 関数）を Vitest で動かす公式の拡張。設定は .storybook/vitest.config.ts。
    // addons は機能を足す拡張の一覧。'@storybook/addon-vitest' は、play 関数を Vitest のテストとして動かす公式の拡張。
    // 操作パネルなどは Storybook 11 の本体に入っているので、ここには書かない。
    // 操作テストそのものの設定は .storybook/vitest.config.ts。
    addons: ['@storybook/addon-vitest'],
    // framework は「どの部品の作り方（React）で、どのビルド道具（Vite）を使うか」。
    framework: {
        name: '@storybook/react-vite',
        // web/vite.config.ts は vp 専用の項目（lint・fmt）を含むので、Storybook 専用の設定を読ませる。
        // builder は Vite の動かし方。viteConfigPath で、読む Vite 設定ファイルを指す（web/ から数えた場所）。
        options: { builder: { viteConfigPath: '.storybook/vite.config.ts' } },
    },
};

// export default は「このファイルの代表」を 1 つだけ外に出す。Storybook がこの設定を読む。
export default config;
