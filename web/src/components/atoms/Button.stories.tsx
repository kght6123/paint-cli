// import type { ... } は型だけを読む。Meta は「この部品の見本の共通設定」の型、StoryObj は「見本 1 つ」の型。
import type { Meta, StoryObj } from '@storybook/react-vite';
// storybook/test は Storybook 本体に入っているテストの道具（パッケージを足さなくてよい）。
//   expect(値).toBe...(...) は「値がこうなっているはず」と確かめる。違えばテストが失敗する。
//   fn() は「呼ばれ方を覚える関数（スパイ）」を作る。何回・どんな引数で呼ばれたかを、あとで確かめられる。
//   userEvent は、人がマウスやキーボードで操作するのと同じ順番でイベントを起こす（クリック・入力など）。
//   within(要素) は、その要素の中だけを探す道具の組を返す。
import { expect, fn, userEvent, within } from 'storybook/test';
// './Button.tsx' は、このファイルと同じフォルダの Button.tsx。ファイル名は拡張子まで書く（tsconfig の allowImportingTsExtensions）。
import { readability, readabilityIn } from '../../samples/readability.ts';
import { Button } from './Button.tsx';

// *.stories.tsx は「Storybook に見せる見本（ストーリー）」を書くファイル。部品のすぐ隣に置く。
// meta は、このファイルの全ストーリーに共通する設定。
const meta = {
    // title は左のサイドバーでの置き場所。/ で階層になる（atoms の中の Button）。
    title: 'atoms/Button',
    // component は見本にする部品。操作パネルがここから作られる。
    component: Button,
    // args は部品に渡す props の既定値。children は <Button>ここ</Button> の中身。onClick には fn() のスパイを渡す。
    args: { children: '保存', onClick: fn() },
    // satisfies は「左の値が、右の型の条件を満たすか確かめる。値そのものの型は狭いまま保つ」書き方。
    // typeof Button は「Button という値の型」。Meta<...> の <...> は型の引数。
} satisfies Meta<typeof Button>;

// export default は、このファイルの代表を 1 つだけ外に出す。Storybook がこれを読んで、部品とストーリーを結び付ける。
export default meta;

// StoryObj<typeof meta> は「meta の設定を踏まえた、見本 1 つの型」。meta で渡した args は、各ストーリーで書かなくてよい扱いになる。
type Story = StoryObj<typeof meta>;

// export const 名前: Story = { ... } が見本 1 つ。: Story は「この値の型は Story」。
export const Primary: Story = {
    // name はサイドバーとテスト結果に出る名前。このプロジェクトのテスト名は日本語にする。
    name: '主なボタンを押すと onClick が 1 回呼ばれる',
    // args に、meta の args へ足す・上書きする props を書く。
    args: { variant: 'primary' },
    // play は「見本を描いたあとに自動で動く操作のテスト」。test-storybook は、これを Chromium で動かして結果を数える。
    // async は「中で await（終わるまで待つ）を使う関数」の印。クリックには時間がかかるので、1 手ずつ待って進める。
    // ({ args, canvasElement }) は、渡された情報から 2 つを取り出す分割代入。
    // args はこの見本に渡した props（onClick のスパイもある）。canvasElement は見本が描かれた枠の DOM 要素。
    play: async ({ args, canvasElement }) => {
        // within(canvasElement) で「枠の中だけ」を探す道具を作る。canvas と呼ぶのが Storybook の慣習。
        const canvas = within(canvasElement);
        // getByRole('button', { name: '保存' }) は「役割がボタンで、読み上げの名前が『保存』の要素」を 1 つ探す。無ければ失敗する。
        const button = canvas.getByRole('button', { name: '保存' });

        // await は「この操作が終わるまで待ってから次の行へ進む」。userEvent.click(要素) は、その要素をクリックする。
        await userEvent.click(button);
        // toHaveBeenCalledTimes(回数) は「スパイがちょうどこの回数だけ呼ばれた」ことを確かめる。
        await expect(args.onClick).toHaveBeenCalledTimes(1);
    },
};

export const Disabled: Story = {
    name: '押せないボタンは onClick を呼ばない',
    // disabled: true は、押せない状態。
    args: { disabled: true },
    play: async ({ args, canvasElement }) => {
        const canvas = within(canvasElement);
        const button = canvas.getByRole('button', { name: '保存' });

        // toBeDisabled() は「押せない状態であること」を確かめる。
        await expect(button).toBeDisabled();
        await userEvent.click(button);
        // not は「〜ではない」と逆にする。.not.toHaveBeenCalled() は「1 回も呼ばれていない」。
        await expect(args.onClick).not.toHaveBeenCalled();
    },
};

// 暗い舞台（bg-stage）の上に、全部の種類のボタンを並べる。マウスを載せたとき（hover）とキーボードで選んだとき（focus-visible）は、文字と背景の明るさの比が 4.5 以上（WCAG の AA）。
// 押せないボタンは、意図して薄くしている（opacity-50）。WCAG は押せない部品に比を求めないので、消えてしまわない下限として 2 を確かめる。
// decorators ではなく render で 4 つ並べる。for (const x of [...] as const) の as const は、並びの中身を、決まった文字の組として扱う（型が 'hover' | 'focus-visible' になる）。expect(値, 説明) の 2 つ目は、失敗したときに出す文。
export const Readable: Story = {
    name: '全部の種類のボタンは、hover と focus-visible で、暗い舞台の上でも文字が読める',
    render: () => (
        <div className="flex gap-2 bg-stage p-4">
            <Button variant="primary">主</Button>
            <Button variant="secondary">副</Button>
            <Button variant="primary" disabled>
                主（押せない）
            </Button>
            <Button variant="secondary" disabled>
                副（押せない）
            </Button>
        </div>
    ),
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);

        // window.matchMedia('(hover: hover)').matches は、いまのブラウザが hover できる画面か（Tailwind v4 の hover: は、この media の中だけで効く）。expect(値, 説明) の 2 つ目は、失敗したとき出す文。
        await expect(
            window.matchMedia('(hover: hover)').matches,
            'テストのブラウザが (hover: hover) に合いません。Tailwind の hover: は、この media の中だけで効くので、測っても hover の規則が当たらず、空振りになります',
        ).toBe(true);
        for (const name of ['主', '副']) {
            const button = canvas.getByRole('button', { name });
            for (const state of ['hover', 'focus-visible'] as const) {
                await expect(readabilityIn(button, state).ratio, `${name} ${state}`).toBeGreaterThanOrEqual(4.5);
            }
        }
        for (const name of ['主（押せない）', '副（押せない）']) {
            await expect(readability(canvas.getByRole('button', { name })).ratio, name).toBeGreaterThanOrEqual(2);
        }
    },
};

// 測っている途中で例外が出ても、一時的に足した目印のクラスと <style> が残らない（あとの見本の見た目を壊さない）。
// expect(() => 式).toThrow('文') は、関数を動かして、例外が出て、メッセージがその文を含むことを確かめる。() => { throw new Error(...) } は、呼ぶと必ず例外を投げる関数。querySelectorAll('style').length は、<style> 要素の数。
export const Cleanup: Story = {
    name: '測る途中で例外が出ても、目印のクラスと一時的な style が残らない',
    play: async ({ canvasElement }) => {
        const button = within(canvasElement).getByRole('button', { name: '保存' });
        const styles = document.head.querySelectorAll('style').length;
        const classes = button.className;

        await expect(() =>
            readabilityIn(button, 'hover', () => {
                throw new Error('測る途中の失敗');
            }),
        ).toThrow('測る途中の失敗');

        await expect(button.className).toBe(classes);
        await expect(document.head.querySelectorAll('style').length).toBe(styles);
    },
};
