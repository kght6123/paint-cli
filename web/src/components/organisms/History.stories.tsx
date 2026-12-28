import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, within } from 'storybook/test';
import { CURRENT } from '../../hooks/viewer.ts';
import { SAMPLE_CHECKPOINTS } from '../../samples/sample.ts';
import { History } from './History.tsx';

const meta = {
    title: 'organisms/History',
    component: History,
    args: { checkpoints: SAMPLE_CHECKPOINTS, selected: CURRENT, onSelect: fn() },
} satisfies Meta<typeof History>;

export default meta;

type Story = StoryObj<typeof meta>;

export const Default: Story = {
    name: '現在が先頭で、そのあとに新しい順で並び、選んでいるのは現在',
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);
        const titles = canvas.getAllByRole('button').map((button) => button.textContent ?? '');

        await expect(titles).toHaveLength(4);
        await expect(titles[0]).toContain('現在');
        await expect(titles[1]).toContain('cp-0003');
        await expect(titles[3]).toContain('下描き');
        await expect(canvas.getByRole('button', { name: /現在/ })).toHaveAttribute('aria-pressed', 'true');
    },
};

export const Select: Story = {
    name: '履歴を選ぶと、そのチェックポイントの id で onSelect が呼ばれる',
    play: async ({ args, canvasElement }) => {
        const canvas = within(canvasElement);

        await userEvent.click(canvas.getByRole('button', { name: /色を足した/ }));
        await expect(args.onSelect).toHaveBeenLastCalledWith('cp-0002');
        await userEvent.click(canvas.getByRole('button', { name: /現在/ }));
        await expect(args.onSelect).toHaveBeenLastCalledWith(CURRENT);
    },
};

export const Restored: Story = {
    name: '戻して作った履歴には、戻した元を出す',
    args: { selected: 'cp-0003' },
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);

        await expect(canvas.getByRole('button', { name: /cp-0001 に戻した/ })).toHaveAttribute('aria-pressed', 'true');
    },
};
