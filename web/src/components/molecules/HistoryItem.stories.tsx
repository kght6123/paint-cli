import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, within } from 'storybook/test';
import { readabilityIn } from '../../samples/readability.ts';
import { HistoryItem } from './HistoryItem.tsx';

// meta は、この部品のストーリーの共通の設定。title は Storybook の左の一覧での場所、component は見せる部品、args は、部品に渡す props の初期値。fn() は、呼ばれた回数と引数を覚えるスパイ（見張り）の関数。
// satisfies Meta<typeof HistoryItem> は、meta が Meta の形を満たすかを確かめる（型は狭いまま）。
const meta = {
    title: 'molecules/HistoryItem',
    component: HistoryItem,
    args: { title: '下描き', detail: 'cp-0001 ・ 版 2', selected: false, onSelect: fn() },
} satisfies Meta<typeof HistoryItem>;

export default meta;

type Story = StoryObj<typeof meta>;

// ストーリーは、名前つきで export したオブジェクト。name は一覧に出る日本語の名前。play は、描いたあとに自動で動く操作テスト。
// async () => { await ... } は、待ちながら順に進む関数。within(canvasElement) は、描かれた範囲の中だけを探す道具。getByRole('button', { name: /下描き/ }) は、役割が button で、名前が正規表現 /下描き/ に合う要素。
// await expect(要素).toHaveAttribute('aria-pressed', 'false') は、属性の値を確かめる。userEvent.click は、人と同じようにクリックする。toHaveBeenCalledTimes(1) は、スパイが 1 回呼ばれたか。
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

// 履歴は、暗い面（bg-panel）の上に置く。マウスを載せた行（選んでいない行と、選んでいる行）の文字が、背景に対して、明るさの比 4.5 以上で読める。
// decorators は、見本を包む関数の並び。(Story) => (<div>...<Story /></div>) は、見本を、幅 18rem（w-72）・暗い面（bg-panel）・余白 0.75rem（p-3）の箱で包む。
export const HoverReadable: Story = {
    name: '履歴の行は、マウスを載せても、暗い面の上で文字が読める',
    decorators: [
        (Story) => (
            <div className="w-72 bg-panel p-3">
                <Story />
            </div>
        ),
    ],
    play: async ({ canvasElement }) => {
        const button = within(canvasElement).getByRole('button', { name: /下描き/ });

        // hover できる画面か（Button.stories.tsx で説明済み）。合わないブラウザでは、hover の規則が当たらず、空振りになる。
        await expect(
            window.matchMedia('(hover: hover)').matches,
            'テストのブラウザが (hover: hover) に合いません。Tailwind の hover: は、この media の中だけで効くので、測っても hover の規則が当たらず、空振りになります',
        ).toBe(true);
        await expect(readabilityIn(button, 'hover').ratio).toBeGreaterThanOrEqual(4.5);
    },
};

// HoverReadable.decorators と .play は、上の見本の設定を使い回す（同じ確かめを、選んでいる行でもする）。
export const SelectedHoverReadable: Story = {
    name: '選んでいる履歴の行も、マウスを載せて、暗い面の上で文字が読める',
    args: { selected: true },
    decorators: HoverReadable.decorators,
    play: HoverReadable.play,
};
