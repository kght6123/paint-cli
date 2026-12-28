import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, within } from 'storybook/test';
import { ViewerLayout } from './ViewerLayout.tsx';

// meta・satisfies・args は、HistoryItem.stories.tsx で説明済み。canvas と history には、見本の JSX（<p>...</p>）をそのまま渡す。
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

// getByRole('heading', { name: 'Paint' }) は見出し（h1）、getByRole('status') は role="status" の要素、'main' は <main>、'complementary' は <aside>。within(要素) で、その中だけを探す。toHaveTextContent は、文字を含むか。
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

// args: { actions: ... } は、meta の args のうち actions だけを足す。
export const Actions: Story = {
    name: '上の帯に、操作のボタンを置ける',
    args: { actions: <button type="button">比べる</button> },
    play: async ({ canvasElement }) => {
        await expect(within(canvasElement).getByRole('button', { name: '比べる' })).toBeVisible();
    },
};
