import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, within } from 'storybook/test';
import { FIT } from '../../hooks/zoom.ts';
import { sampleImage } from '../../samples/sample.ts';
import { Canvas } from './Canvas.tsx';

// meta と satisfies と args は、HistoryItem.stories.tsx で説明済み。sampleImage('#3b6fd8', '#e0a23a') は、青から橙に移るグラデーションの見本（実在の絵ではない）。
// decorators は、ストーリーを包む外側。(Story) => (<div ...><Story /></div>) は、見本を描く Story を受け取り、高さ 24rem の暗い箱に入れる。h-96 は高さ 24rem、bg-stage は暗い舞台の背景色（styles.css の @theme）。
const meta = {
    title: 'organisms/Canvas',
    component: Canvas,
    args: {
        src: sampleImage('#3b6fd8', '#e0a23a'),
        width: 320,
        height: 200,
        label: '現在の絵',
        // zoom: FIT は、画面に合わせた状態。onZoom: fn() は、拡大の操作を覚えるスパイ。
        zoom: FIT,
        onZoom: fn(),
    },
    decorators: [
        (Story) => (
            <div className="h-96 bg-stage">
                <Story />
            </div>
        ),
    ],
} satisfies Meta<typeof Canvas>;

export default meta;

type Story = StoryObj<typeof meta>;

// getByRole('img', { name: '現在の絵' }) は、画像（img）で、名前（alt）が一致する要素。toHaveAttribute('src', args.src) は、読み込む道が渡した値か。getByText(/320×200/) は、その文字を含む要素。toBeVisible は、見えているか。
export const Default: Story = {
    name: '絵を、説明と大きさつきで表示する',
    play: async ({ args, canvasElement }) => {
        const canvas = within(canvasElement);
        const image = canvas.getByRole('img', { name: '現在の絵' });

        await expect(image).toHaveAttribute('src', args.src);
        await expect(canvas.getByText(/320×200/)).toBeVisible();
    },
};

// getBoundingClientRect() は、画面上の位置と大きさ。画像の高さが、舞台（canvasElement）の高さ以下に収まっている（はみ出さない）ことを、toBeLessThanOrEqual（以下）で確かめる。
export const Square: Story = {
    name: '単色の正方形の絵も、はみ出さずに表示する',
    args: { src: sampleImage('#2f9e6f', '#2f9e6f'), width: 64, height: 64, label: 'cp-0001 の絵' },
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);
        const image = canvas.getByRole('img', { name: 'cp-0001 の絵' });
        const stage = canvasElement.getBoundingClientRect();

        await expect(image.getBoundingClientRect().height).toBeLessThanOrEqual(stage.height);
    },
};
