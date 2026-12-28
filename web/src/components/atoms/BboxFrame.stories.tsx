import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, within } from 'storybook/test';
import { BboxFrame } from './BboxFrame.tsx';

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

export const Default: Story = {
    name: '変更範囲を、置き場所（256×160）に対する割合の位置と大きさの枠で重ねる',
    play: async ({ canvasElement }) => {
        const frame = within(canvasElement).getByRole('img', { name: '変更範囲' });

        await expect(frame).toHaveStyle({ left: '32px', top: '40px', width: '128px', height: '80px' });
        await expect(frame).toBeVisible();
    },
};
