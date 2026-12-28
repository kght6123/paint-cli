import type { Meta, StoryObj } from '@storybook/react-vite';
import { useReducer } from 'react';
import { expect, fireEvent, fn, userEvent, within } from 'storybook/test';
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

function ZoomDemo({ start }: { start: ZoomState }) {
    const [zoom, dispatch] = useReducer(zoomReducer, start);

    return (
        <div className="flex h-72 w-[40rem] flex-col bg-stage">
            <Stage width={320} height={200} zoom={zoom} onZoom={dispatch}>
                <img alt="見本" src={sampleImage('#3b6fd8', '#e0a23a')} className="absolute inset-0 h-full w-full" />
            </Stage>
        </div>
    );
}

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
