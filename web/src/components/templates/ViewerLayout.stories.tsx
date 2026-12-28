import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, within } from 'storybook/test';
import { ViewerLayout } from './ViewerLayout.tsx';

const meta = {
    title: 'templates/ViewerLayout',
    component: ViewerLayout,
    args: {
        title: 'Paint',
        status: '接続済み',
        canvas: <p>絵の場所</p>,
        history: <p>履歴の場所</p>,
    },
} satisfies Meta<typeof ViewerLayout>;

export default meta;

type Story = StoryObj<typeof meta>;

export const Default: Story = {
    name: '題と接続の様子を上に、絵を主役の場所に、履歴を横に置く',
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);

        await expect(canvas.getByRole('heading', { name: 'Paint' })).toBeVisible();
        await expect(canvas.getByRole('status')).toHaveTextContent('接続済み');
        await expect(within(canvas.getByRole('main')).getByText('絵の場所')).toBeVisible();
        await expect(within(canvas.getByRole('complementary')).getByText('履歴の場所')).toBeVisible();
    },
};
