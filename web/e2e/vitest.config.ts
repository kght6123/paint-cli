// E2E 専用の Vitest 設定（npm run e2e が --config で読む）。web/vite.config.ts の test は、.test.ts を探すので、E2E のファイルの名前は .e2e.ts にして、ふだんの vp test run（check.sh）には入れない。defineConfig は、設定に型の補完を効かせる関数（vite.config.ts で説明済み）。
import { defineConfig } from 'vitest/config';

// name は結果の表示に出る名前。include は、探すファイルの形（** は何階層下でも、* は何でも）。testTimeout と hookTimeout は、1 つのテストと、準備・後片付けの待ち時間の上限（ミリ秒）。30_000 の _ は、数を読みやすくする区切り（30000 と同じ）。
export default defineConfig({
    test: { name: 'e2e', include: ['e2e/**/*.e2e.ts'], testTimeout: 30_000, hookTimeout: 60_000 },
});
