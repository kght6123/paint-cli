import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, within } from 'storybook/test';
import { sampleImage } from '../../samples/sample.ts';
import { Canvas } from './Canvas.tsx';

const meta = {
    title: 'organisms/Canvas',
    component: Canvas,
    args: { src: sampleImage('#3b6fd8', '#e0a23a'), width: 320, height: 200, label: '現在の絵' },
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

export const Default: Story = {
    name: '絵を、説明と大きさつきで表示する',
    play: async ({ args, canvasElement }) => {
        const canvas = within(canvasElement);
        const image = canvas.getByRole('img', { name: '現在の絵' });

        await expect(image).toHaveAttribute('src', args.src);
        await expect(canvas.getByText(/320×200/)).toBeVisible();
    },
};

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
