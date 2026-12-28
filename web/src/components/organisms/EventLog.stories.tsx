import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, userEvent, waitFor, within } from 'storybook/test';
import { createEventSourceStore } from '../../hooks/useEventSource.ts';
import type { EventHandlers } from '../../hooks/useEventSource.ts';
import type { EventItem } from '../../hooks/eventLog.ts';
import { EventLog } from './EventLog.tsx';

// 本物の SSE の代わりに、play 関数から好きなときに出来事を流せる偽物を作る。ストーリーを描くたびに作り直す。
function createFixture(initial: Promise<readonly EventItem[]>) {
    const connection: { handlers: EventHandlers | undefined } = { handlers: undefined };
    const store = createEventSourceStore('/events', (_url, handlers) => {
        connection.handlers = handlers;

        return () => {
            connection.handlers = undefined;
        };
    });

    return {
        store,
        initial,
        open: () => connection.handlers?.onOpen(),
        send: (item: EventItem) => connection.handlers?.onItem(item),
    };
}

type Fixture = ReturnType<typeof createFixture>;

const HISTORY: readonly EventItem[] = [{ id: 'old-1', data: '最初の履歴' }];

const meta = {
    title: 'organisms/EventLog',
    // component は書かない。部品に渡す store と Promise は、描くたびに作り直すので、args ではなく loaders から渡す。
    // loaders は、ストーリーを描く前に毎回動く。loaded に入れた値を render と play で使う。
    loaders: [() => createFixture(Promise.resolve(HISTORY))],
    render: (_args, { loaded }) => <EventLog store={(loaded as Fixture).store} initial={(loaded as Fixture).initial} />,
} satisfies Meta;

export default meta;

type Story = StoryObj<typeof meta>;

export const Default: Story = {
    name: '履歴と新着が並び、一時停止中は新着が増えない',
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        await canvas.findByText('最初の履歴');
        await expect(canvas.getByText('接続中')).toBeVisible();
        fixture.open();
        await canvas.findByText('接続済み');
        fixture.send({ id: 'live-1', data: '線を描いた' });
        await canvas.findByText('線を描いた');

        await userEvent.click(canvas.getByRole('button', { name: '一時停止' }));
        fixture.send({ id: 'live-2', data: '塗りつぶした' });
        await new Promise((resolve) => setTimeout(resolve, 50));
        await expect(canvas.queryByText('塗りつぶした')).toBeNull();

        await userEvent.click(canvas.getByRole('button', { name: '再開' }));
        await waitFor(() => expect(canvas.getByText('塗りつぶした')).toBeVisible());
    },
};

export const Loading: Story = {
    name: '履歴が届くまでは、読み込み中を出す',
    loaders: [() => createFixture(new Promise(() => {}))],
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);

        await expect(await canvas.findByText('読み込み中')).toBeVisible();
    },
};
