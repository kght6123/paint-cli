import type { Meta, StoryObj } from '@storybook/react-vite';
// useReducer は、画面に出る値を持つフック。fireEvent は、ホイールのような操作を、決めた値で起こす道具。fn() は、呼ばれた回数と引数を覚えるスパイの関数。
import { useReducer } from 'react';
import { expect, fireEvent, fn, userEvent, waitFor, within } from 'storybook/test';
import type { Size } from '../../hooks/stage.ts';
import { FIT, zoomReducer } from '../../hooks/zoom.ts';
import type { ZoomState } from '../../hooks/zoom.ts';
import { sampleImage } from '../../samples/sample.ts';
import { Stage } from './Stage.tsx';

// meta・satisfies・args・decorators は、Canvas.stories.tsx で説明済み。args の children は、舞台の中身（見本の <p>）。w-[40rem] は、幅を 40rem にする書き方（[ ] の中が値）、h-72 は高さ 18rem。
const meta = {
    title: 'molecules/Stage',
    component: Stage,
    args: {
        width: 320,
        height: 200,
        zoom: FIT,
        onZoom: fn(),
        children: <p className="h-full w-full bg-accent/40">中身</p>,
    },
    decorators: [
        (Story) => (
            <div className="flex h-72 w-[40rem] flex-col bg-stage">
                <Story />
            </div>
        ),
    ],
} satisfies Meta<typeof Stage>;

export default meta;

type Story = StoryObj<typeof meta>;

// 中身の大きさ（getBoundingClientRect）で、幅 ÷ 高さが 1.6（320 ÷ 200）に近い（toBeCloseTo(値, 桁)）ことと、高さが置き場所（18rem = 288px）以下なことを確かめる。
export const Default: Story = {
    name: '縦横比を保って、置き場所に収まる',
    play: async ({ canvasElement }) => {
        const box = within(canvasElement).getByText('中身').getBoundingClientRect();

        await expect(box.width / box.height).toBeCloseTo(1.6, 1);
        await expect(box.height).toBeLessThanOrEqual(288);
    },
};

// ZoomDemo は、拡大の状態を useReducer で持つ見本の部品（WipeStage.stories.tsx の Demo と同じ作り）。start は、最初の状態。<img> は、舞台いっぱいに置く見本の絵（absolute inset-0 h-full w-full）。
function ZoomDemo({ start, size = { width: 320, height: 200 } }: { start: ZoomState; size?: Size }) {
    const [zoom, dispatch] = useReducer(zoomReducer, start);

    return (
        <div className="flex h-72 w-[40rem] flex-col bg-stage">
            <Stage width={size.width} height={size.height} zoom={zoom} onZoom={dispatch}>
                <img alt="見本" src={sampleImage('#3b6fd8', '#e0a23a')} className="absolute inset-0 h-full w-full" />
            </Stage>
        </div>
    );
}

// fireEvent.wheel(要素, { deltaY: -1500 }) は、ホイールを上に大きく回す。getComputedStyle(要素).imageRendering は、描かれた結果の image-rendering。getByText(/%$/) は、% で終わる文字の要素。getByRole('group', { name: '絵の表示' }) は、表示領域。
export const Wheel: Story = {
    name: 'ホイールを上に回すと拡大し、4 倍を超えると画素が見える表示になる',
    render: () => <ZoomDemo start={FIT} />,
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);
        const image = canvas.getByRole('img', { name: '見本' });
        await expect(getComputedStyle(image).imageRendering).not.toBe('pixelated');

        await fireEvent.wheel(canvas.getByRole('group', { name: '絵の表示' }), { deltaY: -1500 });

        await expect(canvas.getByText(/%$/)).toBeVisible();
        await expect(getComputedStyle(image).imageRendering).toBe('pixelated');
    },
};

// 拡大している状態（scale 2）から始める。userEvent.pointer で、40px 右へドラッグすると、絵の左端が 40px 動く（toBeCloseTo(40, 0) は、40 に近いか）。
export const Drag: Story = {
    name: '拡大しているとき、ドラッグした分だけ絵が動く',
    render: () => <ZoomDemo start={{ fit: false, scale: 2, x: 0, y: 0 }} />,
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);
        const image = canvas.getByRole('img', { name: '見本' });
        const before = image.getBoundingClientRect().left;
        const view = canvas.getByRole('group', { name: '絵の表示' });

        await userEvent.pointer([
            { keys: '[MouseLeft>]', target: view, coords: { clientX: 200, clientY: 100 } },
            { coords: { clientX: 240, clientY: 100 } },
            { keys: '[/MouseLeft]' },
        ]);

        await expect(image.getBoundingClientRect().left - before).toBeCloseTo(40, 0);
    },
};

// '[MouseRight>]' は右ボタン、'[MouseMiddle>]' は中ボタンを押したまま。ドラッグで移動を始めるのは、主ボタン（左ボタン、ペン、タッチ。button が 0）だけ。右・中ボタンで動かしても、絵は動かない。
// `{ keys: ..., target, coords }` を並べた配列を、userEvent.pointer に渡す（Drag と同じ形）。別のボタンの押す・動かす・離すを順に続ける。toBeCloseTo(before, 0) は、動く前の位置とほぼ同じか。
export const DragOtherButtons: Story = {
    name: '右ボタンと中ボタンのドラッグでは、絵が動かない',
    render: () => <ZoomDemo start={{ fit: false, scale: 2, x: 0, y: 0 }} />,
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);
        const image = canvas.getByRole('img', { name: '見本' });
        const before = image.getBoundingClientRect().left;
        const view = canvas.getByRole('group', { name: '絵の表示' });

        await userEvent.pointer([
            { keys: '[MouseRight>]', target: view, coords: { clientX: 200, clientY: 100 } },
            { coords: { clientX: 240, clientY: 100 } },
            { keys: '[/MouseRight]' },
            { keys: '[MouseMiddle>]', target: view, coords: { clientX: 200, clientY: 100 } },
            { coords: { clientX: 240, clientY: 100 } },
            { keys: '[/MouseMiddle]' },
        ]);

        await expect(image.getBoundingClientRect().left).toBeCloseTo(before, 0);
    },
};

// 小さい絵（64×40）を画面に合わせると、置き場所（640×288）では 7.2 倍。画面に合わせた状態でも、実際の倍率が 4 倍以上なので、画素が見える表示になる（表示領域の大きさは、描いたあとに測るので、waitFor で待つ）。
export const SmallFit: Story = {
    name: '小さい絵は、画面に合わせた状態でも、4 倍以上に大きく見えるなら、画素が見える表示になる',
    render: () => <ZoomDemo start={FIT} size={{ width: 64, height: 40 }} />,
    play: async ({ canvasElement }) => {
        const image = within(canvasElement).getByRole('img', { name: '見本' });

        await waitFor(() => expect(getComputedStyle(image).imageRendering).toBe('pixelated'));
    },
};

// ResizeObserver を、作られた回数を数える物に差し替える（loaders は、描く前に動く。戻り値が loaded に入る）。拡大ボタンを 3 回押して描き直しても、絵の大きさ（width と height）が同じなら、作り直さない（描き直すたびに作り直すと、測り直しが無駄に走る）。class A extends B は、B を土台に、constructor の中で数を足す。最後に、元に戻す。
export const Observer: Story = {
    name: '描き直しても、絵の大きさが同じなら、表示領域を測る仕組みは作り直さない',
    render: () => <ZoomDemo start={FIT} />,
    loaders: [
        () => {
            const original = window.ResizeObserver;
            const counter = { created: 0, original };
            window.ResizeObserver = class extends original {
                constructor(callback: ResizeObserverCallback) {
                    super(callback);
                    counter.created += 1;
                }
            };

            return { counter };
        },
    ],
    play: async ({ canvasElement, loaded }) => {
        const { counter } = loaded as { counter: { created: number; original: typeof ResizeObserver } };
        const canvas = within(canvasElement);

        await userEvent.click(canvas.getByRole('button', { name: '拡大' }));
        await userEvent.click(canvas.getByRole('button', { name: '拡大' }));
        await userEvent.click(canvas.getByRole('button', { name: '拡大' }));
        window.ResizeObserver = counter.original;

        await expect(counter.created).toBe(1);
    },
};
