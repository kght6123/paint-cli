import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, within } from 'storybook/test';
import { Stage } from './Stage.tsx';

const meta = {
    title: 'molecules/Stage',
    component: Stage,
    args: { width: 320, height: 200, children: <p className="h-full w-full bg-accent/40">中身</p> },
    decorators: [
        (Story) => (
            <div className="flex h-72 w-[40rem] flex-col bg-stage">
                <Story />
            </div>
        ),
    ],
} satisfies Meta<typeof Stage>;

export default meta;

type Story = StoryObj<typeof meta>;

export const Default: Story = {
    name: '縦横比を保って、置き場所に収まる',
    play: async ({ canvasElement }) => {
        const box = within(canvasElement).getByText('中身').getBoundingClientRect();

        await expect(box.width / box.height).toBeCloseTo(1.6, 1);
        await expect(box.height).toBeLessThanOrEqual(288);
    },
};
