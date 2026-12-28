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

// toHaveStyle は、描かれた結果の CSS（計算された値）を確かめる。% の位置は、256px × 12.5% = 32px、160px × 25% = 40px、幅 256px × 50% = 128px、高さ 160px × 50% = 80px。
export const Default: Story = {
    name: '変更範囲を、置き場所（256×160）に対する割合の位置と大きさの枠で重ねる',
    play: async ({ canvasElement }) => {
        const frame = within(canvasElement).getByRole('img', { name: '変更範囲' });

        await expect(frame).toHaveStyle({ left: '32px', top: '40px', width: '128px', height: '80px' });
        await expect(frame).toBeVisible();
    },
};

// bbox が小さい（1×1 画素 = 置き場所では 4×4px）とき、枠の線が箱の内側にあると、中の絵を隠す。枠は箱の外側に描く（border でなく outline）。getComputedStyle は、描かれた結果の CSS。
export const Small: Story = {
    name: '小さい変更範囲でも、枠の線は箱の外側に描き、中の絵を隠さない',
    args: { bbox: { x: 8, y: 8, w: 1, h: 1 } },
    play: async ({ canvasElement }) => {
        const frame = within(canvasElement).getByRole('img', { name: '変更範囲' });
        const style = getComputedStyle(frame);

        await expect(style.borderTopWidth).toBe('0px');
        await expect(style.outlineStyle).toBe('dashed');
        await expect(style.outlineWidth).toBe('2px');
    },
};
