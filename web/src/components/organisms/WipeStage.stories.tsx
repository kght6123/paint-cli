import type { Meta, StoryObj } from '@storybook/react-vite';
import { useReducer } from 'react';
import { expect, userEvent, within } from 'storybook/test';
import { INITIAL_WIPE, wipeReducer } from '../../hooks/wipe.ts';
import { sampleImage } from '../../samples/sample.ts';
import { WipeStage } from './WipeStage.tsx';

function Demo() {
    const [wipe, dispatch] = useReducer(wipeReducer, INITIAL_WIPE);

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
            />
        </div>
    );
}

const meta = { title: 'organisms/WipeStage', component: Demo } satisfies Meta<typeof Demo>;

export default meta;

type Story = StoryObj<typeof meta>;

export const Default: Story = {
    name: '前の絵と後ろの絵を重ね、境目は真ん中から始まる',
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);

        await expect(canvas.getByRole('img', { name: '前: 下描き' })).toBeVisible();
        await expect(canvas.getByRole('img', { name: '後: 現在' })).toBeVisible();
        await expect(canvas.getByRole('slider', { name: '前後の境目' })).toHaveAttribute('aria-valuenow', '50');
    },
};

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
