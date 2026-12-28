import type { Preview } from '@storybook/react-vite';
// アプリと同じ Tailwind と @theme を読み込む。
import '../src/styles.css';

// 全てのストーリーに、部品の周りの余白を付ける。
const preview: Preview = {
    decorators: [
        (Story) => (
            <div style={{ padding: 16 }}>
                <Story />
            </div>
        ),
    ],
    parameters: {
        layout: 'fullscreen',
        controls: { matchers: { color: /(background|color)$/i, date: /Date$/i } },
    },
};

export default preview;
