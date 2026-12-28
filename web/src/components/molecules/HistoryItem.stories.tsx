import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, within } from 'storybook/test';
import { HistoryItem } from './HistoryItem.tsx';

// meta は、この部品のストーリーの共通の設定。title は Storybook の左の一覧での場所、component は見せる部品、args は、部品に渡す props の初期値。fn() は、呼ばれた回数と引数を覚えるスパイ（見張り）の関数。
// // satisfies Meta<typeof HistoryItem> は、meta が Meta の形を満たすかを確かめる（型は狭いまま）。
const meta = {
    title: 'molecules/HistoryItem',
    component: HistoryItem,
    args: { title: '下描き', detail: 'cp-0001 ・ 版 2', selected: false, onSelect: fn() },
} satisfies Meta<typeof HistoryItem>;

export default meta;

type Story = StoryObj<typeof meta>;

// ストーリーは、名前つきで export したオブジェクト。name は一覧に出る日本語の名前。play は、描いたあとに自動で動く操作テスト。
// // async () => { await ... } は、待ちながら順に進む関数。within(canvasElement) は、描かれた範囲の中だけを探す道具。getByRole('button', { name: /下描き/ }) は、役割が button で、名前が正規表現 /下描き/ に合う要素。
// // await expect(要素).toHaveAttribute('aria-pressed', 'false') は、属性の値を確かめる。userEvent.click は、人と同じようにクリックする。toHaveBeenCalledTimes(1) は、スパイが 1 回呼ばれたか。
export const Default: Story = {
    name: '押すと onSelect が 1 回呼ばれ、選んでいない行は押された状態ではない',
    play: async ({ args, canvasElement }) => {
        const button = within(canvasElement).getByRole('button', { name: /下描き/ });

        await expect(button).toHaveAttribute('aria-pressed', 'false');
        await userEvent.click(button);
        await expect(args.onSelect).toHaveBeenCalledTimes(1);
    },
};

// args: { selected: true } は、meta の args のうち selected だけを上書きする。
export const Selected: Story = {
    name: '選んでいる行は、押された状態で表示される',
    args: { selected: true },
    play: async ({ canvasElement }) => {
        const button = within(canvasElement).getByRole('button', { name: /下描き/ });

        await expect(button).toHaveAttribute('aria-pressed', 'true');
    },
};
