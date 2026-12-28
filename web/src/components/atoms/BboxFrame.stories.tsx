import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, within } from 'storybook/test';
import { BboxFrame } from './BboxFrame.tsx';

// meta・satisfies・args・decorators は、Canvas.stories.tsx で説明済み。relative h-40 w-64 は、枠の置き場所（高さ 10rem = 160px、幅 16rem = 256px）。
const meta = {
    title: 'atoms/BboxFrame',
    component: BboxFrame,
    args: { bbox: { x: 8, y: 10, w: 32, h: 20 }, canvas: { width: 64, height: 40 } },
    decorators: [
        (Story) => (
            <div className="relative h-40 w-64 bg-stage">
                <Story />
            </div>
        ),
    ],
} satisfies Meta<typeof BboxFrame>;

export default meta;

type Story = StoryObj<typeof meta>;

// 枠の線は、箱の外側に描く（border でなく outline）。border だと内側に描かれ、小さい変更範囲では中の絵を隠す。getComputedStyle は、描かれた結果の CSS。toHaveStyle も、描かれた結果の CSS（計算された値）を確かめる。% の位置は、256px × 12.5% = 32px、160px × 25% = 40px、幅 256px × 50% = 128px、高さ 160px × 50% = 80px。
export const Default: Story = {
    name: '変更範囲を、置き場所（256×160）に対する割合の位置と大きさの枠で重ねる',
    play: async ({ canvasElement }) => {
        const frame = within(canvasElement).getByRole('img', { name: '変更範囲' });
        const style = getComputedStyle(frame);

        await expect(frame).toHaveStyle({ left: '32px', top: '40px', width: '128px', height: '80px' });
        await expect(frame).toBeVisible();
        await expect([style.borderTopWidth, style.outlineStyle, style.outlineWidth]).toEqual(['0px', 'dashed', '2px']);
    },
};
