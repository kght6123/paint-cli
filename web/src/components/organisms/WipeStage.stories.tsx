import type { Meta, StoryObj } from '@storybook/react-vite';
import { useReducer } from 'react';
import { expect, userEvent, within } from 'storybook/test';
import { INITIAL_WIPE, wipeReducer } from '../../hooks/wipe.ts';
// FIT は画面に合わせた状態、zoomReducer は拡大の reducer（hooks/zoom.ts）。
import { FIT, zoomReducer } from '../../hooks/zoom.ts';
import { sampleImage } from '../../samples/sample.ts';
import { WipeStage } from './WipeStage.tsx';

// Demo は、境目の位置を useReducer で持つ見本の部品。WipeStage は、位置（ratio）と変える関数（onRatio）を props で受けるだけなので、状態を持つ見本の外側が要る。dispatch({ type: 'ratio', ratio }) で、reducer に境目の操作を送る。h-96 は高さ 24rem、flex-col は縦並び。
// sampleImage の 2 つの色は、上と下の色（グラデーションの見本。実在の絵ではない）。
function Demo() {
    const [wipe, dispatch] = useReducer(wipeReducer, INITIAL_WIPE);
    const [zoom, zoomDispatch] = useReducer(zoomReducer, FIT);

    return (
        <div className="flex h-96 flex-col bg-stage">
            <WipeStage
                beforeSrc={sampleImage('#3b6fd8', '#101216')}
                afterSrc={sampleImage('#e0a23a', '#101216')}
                beforeLabel="前: 下描き"
                afterLabel="後: 現在"
                width={320}
                height={200}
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
