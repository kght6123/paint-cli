import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, within } from 'storybook/test';
import { Stage } from './Stage.tsx';

// meta・satisfies・args・decorators は、Canvas.stories.tsx で説明済み。args の children は、舞台の中身（見本の <p>）。w-[40rem] は、幅を 40rem にする書き方（[ ] の中が値）、h-72 は高さ 18rem。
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

// 中身の大きさ（getBoundingClientRect）で、幅 ÷ 高さが 1.6（320 ÷ 200）に近い（toBeCloseTo(値, 桁)）ことと、高さが置き場所（18rem = 288px）以下なことを確かめる。
export const Default: Story = {
    name: '縦横比を保って、置き場所に収まる',
    play: async ({ canvasElement }) => {
        const box = within(canvasElement).getByText('中身').getBoundingClientRect();

        await expect(box.width / box.height).toBeCloseTo(1.6, 1);
        await expect(box.height).toBeLessThanOrEqual(288);
    },
};
