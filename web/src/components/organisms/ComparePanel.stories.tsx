import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, within } from 'storybook/test';
import { BboxFrame } from '../atoms/BboxFrame.tsx';
// FIT は、画面に合わせた状態（hooks/zoom.ts）。
import { FIT } from '../../hooks/zoom.ts';
import { compareOptions } from '../../hooks/wipe.ts';
import { SAMPLE_CHECKPOINTS, sampleImage } from '../../samples/sample.ts';
import { ComparePanel } from './ComparePanel.tsx';

// args は、props の初期値。compareOptions(SAMPLE_CHECKPOINTS) は、見本の履歴から選択肢を作る。h-[28rem] は高さ 28rem。そのほかは Canvas.stories.tsx と HistoryItem.stories.tsx で説明済み。
const meta = {
    title: 'organisms/ComparePanel',
    component: ComparePanel,
    args: {
        options: compareOptions(SAMPLE_CHECKPOINTS),
        before: 'cp-0001',
        after: 'current',
        beforeSrc: sampleImage('#3b6fd8', '#101216'),
        afterSrc: sampleImage('#e0a23a', '#101216'),
        beforeLabel: '前: 下描き',
        afterLabel: '後: 現在',
        width: 320,
        height: 200,
        ratio: 0.5,
        onBefore: fn(),
        onAfter: fn(),
        onRatio: fn(),
        zoom: FIT,
        onZoom: fn(),
    },
    decorators: [
        (Story) => (
            <div className="h-[28rem] bg-stage">
                <Story />
            </div>
        ),
    ],
} satisfies Meta<typeof ComparePanel>;

export default meta;

type Story = StoryObj<typeof meta>;

// toHaveValue('current') は、後ろの欄が「現在」を選んでいること。getByText(/320×200/) は、その文字を含む要素。
export const Default: Story = {
    name: '前と後ろを選ぶ欄と、重ねた絵と、大きさを出す',
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);

        await expect(canvas.getByRole('combobox', { name: '前' })).toHaveValue('cp-0001');
        await expect(canvas.getByRole('combobox', { name: '後ろ' })).toHaveValue('current');
        await expect(canvas.getByRole('slider', { name: '前後の境目' })).toBeVisible();
        await expect(canvas.getByText(/320×200/)).toBeVisible();
    },
};

export const Pick: Story = {
    name: '選び直すと、前と後ろの id を渡す',
    play: async ({ args, canvasElement }) => {
        const canvas = within(canvasElement);

        await userEvent.selectOptions(canvas.getByRole('combobox', { name: '前' }), 'cp-0002');
        await expect(args.onBefore).toHaveBeenCalledWith('cp-0002');

        await userEvent.selectOptions(canvas.getByRole('combobox', { name: '後ろ' }), 'cp-0003');
        await expect(args.onAfter).toHaveBeenCalledWith('cp-0003');
    },
};

// args の overlay と note に、見本の枠と説明を渡す。<BboxFrame bbox={{ x: 8, ... }} /> の {{ }} は、外が「式」、内が「オブジェクト」。getByText('変更 10 画素') は、その文字の要素。
export const WithDiff: Story = {
    name: '枠と説明を渡すと、重ねた絵の上と下に出す',
    args: {
        overlay: <BboxFrame bbox={{ x: 8, y: 10, w: 32, h: 20 }} canvas={{ width: 320, height: 200 }} />,
        note: <p>変更 10 画素</p>,
    },
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);

        await expect(canvas.getByRole('img', { name: '変更範囲' })).toBeVisible();
        await expect(canvas.getByText('変更 10 画素')).toBeVisible();
    },
};
