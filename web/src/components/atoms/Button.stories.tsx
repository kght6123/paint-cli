import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, within } from 'storybook/test';
import { Button } from './Button.tsx';

const meta = {
    title: 'atoms/Button',
    component: Button,
    args: { children: '保存', onClick: fn() },
} satisfies Meta<typeof Button>;

export default meta;

type Story = StoryObj<typeof meta>;

export const Primary: Story = {
    name: '主なボタンを押すと onClick が 1 回呼ばれる',
    args: { variant: 'primary' },
    play: async ({ args, canvasElement }) => {
        const canvas = within(canvasElement);
        const button = canvas.getByRole('button', { name: '保存' });

        await userEvent.click(button);
        await expect(args.onClick).toHaveBeenCalledTimes(1);
    },
};

export const Disabled: Story = {
    name: '押せないボタンは onClick を呼ばない',
    args: { disabled: true },
    play: async ({ args, canvasElement }) => {
        const canvas = within(canvasElement);
        const button = canvas.getByRole('button', { name: '保存' });

        await expect(button).toBeDisabled();
        await userEvent.click(button);
        await expect(args.onClick).not.toHaveBeenCalled();
    },
};
