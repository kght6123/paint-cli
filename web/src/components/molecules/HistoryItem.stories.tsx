import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, within } from 'storybook/test';
import { HistoryItem } from './HistoryItem.tsx';

const meta = {
    title: 'molecules/HistoryItem',
    component: HistoryItem,
    args: { title: '下描き', detail: 'cp-0001 ・ 版 2', selected: false, onSelect: fn() },
} satisfies Meta<typeof HistoryItem>;

export default meta;

type Story = StoryObj<typeof meta>;

export const Default: Story = {
    name: '押すと onSelect が 1 回呼ばれ、選んでいない行は押された状態ではない',
    play: async ({ args, canvasElement }) => {
        const button = within(canvasElement).getByRole('button', { name: /下描き/ });

        await expect(button).toHaveAttribute('aria-pressed', 'false');
        await userEvent.click(button);
        await expect(args.onSelect).toHaveBeenCalledTimes(1);
    },
};

export const Selected: Story = {
    name: '選んでいる行は、押された状態で表示される',
    args: { selected: true },
    play: async ({ canvasElement }) => {
        const button = within(canvasElement).getByRole('button', { name: /下描き/ });

        await expect(button).toHaveAttribute('aria-pressed', 'true');
    },
};
