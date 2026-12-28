// import 名前 from '...' は、そのファイルが「代表」として外に出しているものを読む（vite.config.ts で説明済み）。
import babel from '@rolldown/plugin-babel';
import tailwindcss from '@tailwindcss/vite';
import react, { reactCompilerPreset } from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

// Storybook 専用の Vite 設定。web/vite.config.ts と同じ Tailwind・React・React Compiler だけを入れる。
// plugins は「ファイルを読み込むときに加工する部品」の一覧。defineConfig は設定に型の補完を効かせる関数。
export default defineConfig({
    plugins: [tailwindcss(), react(), babel({ presets: [reactCompilerPreset()] })],
});
