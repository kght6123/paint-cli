// storybookTest は Storybook 公式の Vitest 用プラグイン。集めたストーリーを 1 つずつテストに変える。
// ストーリーに play 関数があれば、描いたあとにそれも動かし、中の expect が外れたらテストを失敗にする。
// '.../vitest-plugin' のように、パッケージ名のあとに / で続けると「そのパッケージの中の、決められた入口」を読む。
import { storybookTest } from '@storybook/addon-vitest/vitest-plugin';
// playwright は、Vitest がブラウザを動かすときの「動かし役」（provider）を作る関数。
import { playwright } from '@vitest/browser-playwright';
// fileURLToPath は、URL の形の場所を、ふつうのファイルの道順（パス）に直す Node.js の関数。
import { fileURLToPath } from 'node:url';
// mergeConfig(土台, 上に重ねるもの) は、2 つの設定を 1 つに重ねる。配列（plugins など）は足し合わせ、オブジェクトは中まで重ねる。
import { defineConfig, mergeConfig } from 'vitest/config';
// ./vite.config.ts は、同じ .storybook フォルダの Storybook 専用の Vite 設定（Tailwind と React のプラグイン）。
import storybookViteConfig from './vite.config.ts';

// 全てのストーリーの play 関数を、本物のブラウザ（Chromium）で動かす Vitest 設定（npm run test-storybook）。
// npm run test-storybook が、このファイルを読む。
// export default で、この設定を外に出す。Vitest は --config で指したこのファイルだけを読む。
export default mergeConfig(
    storybookViteConfig,
    defineConfig({
        // new URL('.', import.meta.url) は「このファイルがあるフォルダ」の URL。fileURLToPath でパスに直して configDir に渡す。
        // configDir は、Storybook の設定フォルダ（main.ts と preview.tsx がある所）。絶対パスにして、どこから動かしても同じにする。
        // preview.tsx の decorators は、このプラグインが自動で読み込む。
        plugins: [storybookTest({ configDir: fileURLToPath(new URL('.', import.meta.url)) })],
        // test は Vitest だけが読む設定。name は、結果の表示で各テストの前に付くプロジェクト名。
        test: {
            name: 'storybook',
            // browser は「テストを Node.js の中ではなく、本物のブラウザの中で動かす」設定（ブラウザモード）。
            // headless: true は画面（ウィンドウ）を出さずに動かす。instances は、動かすブラウザの一覧（[{ ... }] は要素 1 つの配列）。
            // playwright({}) の {} は「Playwright への追加の指定は無し」。chromium は Chrome の元になっているブラウザ。
            browser: { enabled: true, headless: true, provider: playwright({}), instances: [{ browser: 'chromium' }] },
        },
    }),
);
