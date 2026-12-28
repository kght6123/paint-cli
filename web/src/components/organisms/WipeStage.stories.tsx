import type { Meta, StoryObj } from '@storybook/react-vite';
import { useReducer } from 'react';
import { expect, userEvent, within } from 'storybook/test';
import type { Size } from '../../hooks/stage.ts';
import { INITIAL_WIPE, wipeReducer } from '../../hooks/wipe.ts';
// FIT は画面に合わせた状態、zoomReducer は拡大の reducer（hooks/zoom.ts）。
import { FIT, zoomReducer } from '../../hooks/zoom.ts';
import { sampleImage } from '../../samples/sample.ts';
import { WipeStage } from './WipeStage.tsx';

// Demo は、境目の位置を useReducer で持つ見本の部品。WipeStage は、位置（ratio）と変える関数（onRatio）を props で受けるだけなので、状態を持つ見本の外側が要る。dispatch({ type: 'ratio', ratio }) で、reducer に境目の操作を送る。h-96 は高さ 24rem、flex-col は縦並び。
// sampleImage の 2 つの色は、上と下の色（グラデーションの見本。実在の絵ではない）。
function Demo({ beforeSize = { width: 320, height: 200 } }: { beforeSize?: Size }) {
    const [wipe, dispatch] = useReducer(wipeReducer, INITIAL_WIPE);
    const [zoom, zoomDispatch] = useReducer(zoomReducer, FIT);

    return (
        <div className="flex h-96 flex-col bg-stage">
            <WipeStage
                beforeSrc={sampleImage('#3b6fd8', '#101216')}
                afterSrc={sampleImage('#e0a23a', '#101216')}
                beforeLabel="前: 下描き"
                afterLabel="後: 現在"
                beforeSize={beforeSize}
                afterSize={{ width: 320, height: 200 }}
                ratio={wipe.ratio}
                onRatio={(ratio) => dispatch({ type: 'ratio', ratio })}
                zoom={zoom}
                onZoom={zoomDispatch}
            />
        </div>
    );
}

// component に Demo を渡す。Meta<typeof Demo> は、Demo の props の型。satisfies は、meta が Meta の形を満たすかを確かめる（HistoryItem.stories.tsx で説明済み）。
const meta = { title: 'organisms/WipeStage', component: Demo } satisfies Meta<typeof Demo>;

export default meta;

type Story = StoryObj<typeof meta>;

// getByRole('slider', { name: '前後の境目' }) は、役割が slider で名前が一致する要素。toHaveAttribute('aria-valuenow', '50') は、属性の値が '50'（真ん中）か。toBeVisible は、見えているか。
export const Default: Story = {
    name: '前の絵と後ろの絵を重ね、境目は真ん中から始まる',
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);

        await expect(canvas.getByRole('img', { name: '前: 下描き' })).toBeVisible();
        await expect(canvas.getByRole('img', { name: '後: 現在' })).toBeVisible();
        await expect(canvas.getByRole('slider', { name: '前後の境目' })).toHaveAttribute('aria-valuenow', '50');
    },
};

// getBoundingClientRect() は、画面上の位置と大きさ。userEvent.pointer([...]) は、マウスの操作を順に並べる。'[MouseLeft>]' は、左ボタンを押す（> は押したまま）、coords は位置、'[/MouseLeft]' は離す。舞台の左端から 25% の位置まで動かすと、境目が 25 になる。
export const Drag: Story = {
    name: '境目をドラッグすると、動いた位置に境目が移る',
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);
        const slider = canvas.getByRole('slider', { name: '前後の境目' });
        const stage = canvas.getByRole('img', { name: '後: 現在' }).getBoundingClientRect();
        const center = slider.getBoundingClientRect();
        const y = center.top + center.height / 2;

        await userEvent.pointer([
            { keys: '[MouseLeft>]', target: slider, coords: { clientX: center.left + center.width / 2, clientY: y } },
            { coords: { clientX: stage.left + stage.width * 0.25, clientY: y } },
            { keys: '[/MouseLeft]' },
        ]);

        await expect(slider).toHaveAttribute('aria-valuenow', '25');
    },
};

// 右ボタンと中ボタンでは、つまみを動かさない（主ボタンだけがドラッグを始める）。'[MouseRight>]' は右ボタンを押したまま、'[MouseMiddle>]' は中ボタンを押したまま。
// start と end は、位置（clientX と clientY）の組。同じ組を右・中ボタンの 2 回の操作で使い回す。つまみは動かないので、aria-valuenow は最初の '50' のまま。
export const DragOtherButtons: Story = {
    name: '右ボタンと中ボタンのドラッグでは、境目が動かない',
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);
        const slider = canvas.getByRole('slider', { name: '前後の境目' });
        const stage = canvas.getByRole('img', { name: '後: 現在' }).getBoundingClientRect();
        const center = slider.getBoundingClientRect();
        const y = center.top + center.height / 2;
        const start = { clientX: center.left + center.width / 2, clientY: y };
        const end = { clientX: stage.left + stage.width * 0.25, clientY: y };

        await userEvent.pointer([
            { keys: '[MouseRight>]', target: slider, coords: start },
            { coords: end },
            { keys: '[/MouseRight]' },
            { keys: '[MouseMiddle>]', target: slider, coords: start },
            { coords: end },
            { keys: '[/MouseMiddle]' },
        ]);

        await expect(slider).toHaveAttribute('aria-valuenow', '50');
    },
};

// slider.focus() は、つまみを選んだ状態にする。userEvent.keyboard('{ArrowRight}{ArrowRight}') は、右矢印を 2 回押す（5% × 2 で 60）。{Home} は左端（0）。
export const Keyboard: Story = {
    name: 'キーボードの矢印で、境目を 5% ずつ動かす',
    play: async ({ canvasElement }) => {
        const slider = within(canvasElement).getByRole('slider', { name: '前後の境目' });

        slider.focus();
        await userEvent.keyboard('{ArrowRight}{ArrowRight}');
        await expect(slider).toHaveAttribute('aria-valuenow', '60');

        await userEvent.keyboard('{Home}');
        await expect(slider).toHaveAttribute('aria-valuenow', '0');
    },
};

// PageUp は 10% 大きく動く。aria-valuetext は、読み上げる文（何が何%か）。toHaveAttribute で、その文を確かめる。
export const Page: Story = {
    name: 'PageUp と PageDown で 10% ずつ動き、読み上げる文に前後の割合が出る',
    play: async ({ canvasElement }) => {
        const slider = within(canvasElement).getByRole('slider', { name: '前後の境目' });

        slider.focus();
        await userEvent.keyboard('{PageUp}');
        await expect(slider).toHaveAttribute('aria-valuenow', '60');
        await expect(slider).toHaveAttribute('aria-valuetext', '前の絵 60%、後ろの絵 40%');

        await userEvent.keyboard('{PageDown}{PageDown}');
        await expect(slider).toHaveAttribute('aria-valuenow', '40');
    },
};

// args は、Demo に渡す props。前の絵を、後ろの半分の大きさ（160×100）にする。台紙は大きいほう（320×200）で、前の絵は引き伸ばさず左上に置く。img の style.width と style.height は、台紙に対する割合（50%）。
export const Sizes: Story = {
    name: '大きさが違う 2 枚は、引き伸ばさず左上を合わせ、台紙は大きいほうにする',
    args: { beforeSize: { width: 160, height: 100 } },
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);
        const before = canvas.getByRole('img', { name: '前: 下描き' });
        const after = canvas.getByRole('img', { name: '後: 現在' });

        await expect(before.style.width).toBe('50%');
        await expect(before.style.height).toBe('50%');
        await expect(after.style.width).toBe('100%');
        await expect(before.getBoundingClientRect().left).toBeCloseTo(after.getBoundingClientRect().left, 0);
        await expect(before.getBoundingClientRect().top).toBeCloseTo(after.getBoundingClientRect().top, 0);
    },
};
