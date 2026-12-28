// Preview は「この preview ファイルに書ける項目」の型。
import type { Preview } from '@storybook/react-vite';
// アプリと同じ Tailwind と @theme を読み込む。
// 名前を付けずに書くと「読み込んで効かせるだけ」になる。
import '../src/styles.css';

// preview.tsx は、全てのストーリーの描き方の共通設定。ブラウザ側（画面を描く側）で動く。
// .tsx なのは、下で JSX を使うから。
// 全てのストーリーに、部品の周りの余白を付ける。
const preview: Preview = {
    // decorators は「全てのストーリーを包む外側」の一覧。
    // (Story) => (...) は、Story（描きたい見本そのもの）を受け取り、包んだ JSX を返すアロー関数。
    decorators: [
        // style={{ padding: 16 }} の外側の { } は「JavaScript を書く」印、内側の { } は「オブジェクト」。数だけ書くと px になる。
        // <Story /> の位置に、それぞれの見本が入る。
        (Story) => (
            <div style={{ padding: 16 }}>
                <Story />
            </div>
        ),
    ],
    // parameters は、各ストーリーの動かし方への設定。
    parameters: {
        // layout: 'fullscreen' は、Storybook 側の余白なし（余白は上の decorator が付ける）。
        layout: 'fullscreen',
        // controls は画面下の「操作」パネル。matchers は、名前から色や日付の入力欄を自動で選ぶ設定。
        // /(background|color)$/i は正規表現。「background か color で終わる名前」（i は大文字小文字を区別しない）。
        controls: { matchers: { color: /(background|color)$/i, date: /Date$/i } },
    },
};

export default preview;
