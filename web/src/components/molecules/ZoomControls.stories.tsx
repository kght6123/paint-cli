import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, within } from 'storybook/test';
import { ZoomControls } from './ZoomControls.tsx';

const meta = {
    title: 'molecules/ZoomControls',
    component: ZoomControls,
    args: { label: '画面に合わせる', onZoomIn: fn(), onZoomOut: fn(), onActual: fn(), onFit: fn() },
} satisfies Meta<typeof ZoomControls>;

export default meta;

type Story = StoryObj<typeof meta>;

export const Default: Story = {
    name: '倍率を出し、拡大・縮小・等倍・画面に合わせるを押すと、それぞれの操作を渡す',
    play: async ({ args, canvasElement }) => {
        const canvas = within(canvasElement);

        await expect(canvas.getByText('画面に合わせる', { selector: 'p' })).toBeVisible();
        await userEvent.click(canvas.getByRole('button', { name: '拡大' }));
        await userEvent.click(canvas.getByRole('button', { name: '縮小' }));
        await userEvent.click(canvas.getByRole('button', { name: '等倍' }));
        await userEvent.click(canvas.getByRole('button', { name: '画面に合わせる' }));

        await expect(
            [args.onZoomIn, args.onZoomOut, args.onActual, args.onFit].map((spy) => spy.mock.calls.length),
        ).toEqual([1, 1, 1, 1]);
    },
};
