import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, within } from 'storybook/test';
import { CheckpointSelect } from './CheckpointSelect.tsx';

// meta・satisfies・args・fn() は、HistoryItem.stories.tsx で説明済み。
const meta = {
    title: 'molecules/CheckpointSelect',
    component: CheckpointSelect,
    args: {
        label: '前',
        value: 'cp-0001',
        options: [
            { id: 'current', title: '現在' },
            { id: 'cp-0002', title: '色を足した' },
            { id: 'cp-0001', title: '下描き' },
        ],
        onChange: fn(),
    },
} satisfies Meta<typeof CheckpointSelect>;

export default meta;

type Story = StoryObj<typeof meta>;

// getByRole('combobox', { name: '前' }) は、選ぶ欄（select）。toHaveValue は、選んでいる値か。userEvent.selectOptions(欄, 値) は、人と同じように選択肢を選ぶ。toHaveBeenCalledWith('cp-0002') は、スパイがその引数で呼ばれたか。
export const Default: Story = {
    name: '選んでいるチェックポイントを出し、選び直すと id を渡す',
    play: async ({ args, canvasElement }) => {
        const select = within(canvasElement).getByRole('combobox', { name: '前' });

        await expect(select).toHaveValue('cp-0001');
        await userEvent.selectOptions(select, 'cp-0002');
        await expect(args.onChange).toHaveBeenCalledWith('cp-0002');
    },
};
