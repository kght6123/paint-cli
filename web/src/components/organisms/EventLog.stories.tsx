// Meta・StoryObj は Button.stories.tsx で説明済み。waitFor は「中の確かめが通るまで、少しずつ待ち直す」道具。
import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, userEvent, waitFor, within } from 'storybook/test';
import { createEventSourceStore } from '../../hooks/useEventSource.ts';
import type { EventHandlers } from '../../hooks/useEventSource.ts';
import type { EventItem } from '../../hooks/eventLog.ts';
import { EventLog } from './EventLog.tsx';

// 本物の SSE の代わりに、play 関数から好きなときに出来事を流せる偽物を作る。ストーリーを描くたびに作り直す。
// 引数 initial: Promise<...> は「あとで届く履歴」。戻すオブジェクトが、ストーリーに渡す道具の一式（fixture）になる。
function createFixture(initial: Promise<readonly EventItem[]>) {
    // { handlers: A | undefined } は「handlers という項目を持つオブジェクト」の型。偽の接続が、渡された受け口をここに覚える。
    const connection: { handlers: EventHandlers | undefined } = { handlers: undefined };
    // (_url, handlers) => { ... } は、本物の代わりに渡す「接続を開く関数」。_ で始まる引数名は「受け取るが使わない」という目印。
    const store = createEventSourceStore('/events', (_url, handlers) => {
        // 受け口を覚える。play 関数が、これを通して好きなときに出来事を流す。
        connection.handlers = handlers;

        // 閉じる関数を返す。閉じたら受け口を忘れる。
        return () => {
            connection.handlers = undefined;
        };
    });

    return {
        store,
        initial,
        // ?.onOpen() は「受け口があれば呼び、無ければ何もしない」（オプショナルチェーン）。open は「接続できた」、send は「項目が届いた」を流す。
        open: () => connection.handlers?.onOpen(),
        send: (item: EventItem) => connection.handlers?.onItem(item),
        // onError(true) は「再接続を諦めた」。画面には「切断」と出る。
        close: () => connection.handlers?.onError(true),
    };
}

// ReturnType<typeof 関数> は「その関数が返す値の型」。createFixture の戻り値の型に Fixture という名前を付ける。
type Fixture = ReturnType<typeof createFixture>;

// 最初の履歴。readonly EventItem[] は、書き換えられない EventItem の配列。
const HISTORY: readonly EventItem[] = [{ id: 'old-1', data: '最初の履歴' }];

const meta = {
    title: 'organisms/EventLog',
    // component は書かない。部品に渡す store と Promise は、描くたびに作り直すので、args ではなく loaders から渡す。
    // loaders は、ストーリーを描く前に毎回動く。loaded に入れた値を render と play で使う。
    // Promise.resolve(値) は、すぐ届く約束を作る。
    loaders: [() => createFixture(Promise.resolve(HISTORY))],
    // render は、ストーリーの描き方を自分で決める関数。第 2 引数の { loaded } は、loaders が返した値。
    // loaded as Fixture は「この値を Fixture として扱う」という型の指定（loaded の型は広く、中身が分からないため）。
    render: (_args, { loaded }) => <EventLog store={(loaded as Fixture).store} initial={(loaded as Fixture).initial} />,
    // satisfies Meta は、meta が Meta の条件を満たすか確かめる（Button.stories.tsx で説明済み）。
} satisfies Meta;

export default meta;

type Story = StoryObj<typeof meta>;

// export const 名前: Story = { ... } が見本 1 つ（Button.stories.tsx で説明済み）。
export const Default: Story = {
    name: '履歴と新着が並び、一時停止中は新着が増えない',
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        // findByText(文) は「その文を持つ要素が現れるまで待って、見つける」。Suspense の待ちが終わって履歴が出るのを待つ。getByText は待たずにすぐ探す。
        await canvas.findByText('最初の履歴');
        await expect(canvas.getByText('接続中')).toBeVisible();
        // 偽の接続から「接続できた」を流す。
        fixture.open();
        await canvas.findByText('接続済み');
        fixture.send({ id: 'live-1', data: '線を描いた' });
        await canvas.findByText('線を描いた');

        await userEvent.click(canvas.getByRole('button', { name: '一時停止' }));
        fixture.send({ id: 'live-2', data: '塗りつぶした' });
        // 「切断」を流す。同じ入れ物に、前の項目のあとで届くので、「切断」が見えたときは、前の項目の描き直しも終わっている。これで、固定の待ち時間なしに「新着が出ていない」を確かめられる。
        fixture.close();
        await canvas.findByText('切断');
        // queryByText は、見つからなければ null を返す（getByText は失敗になる）。「画面に無い」ことの確かめに使う。
        await expect(canvas.queryByText('塗りつぶした')).toBeNull();

        await userEvent.click(canvas.getByRole('button', { name: '再開' }));
        // waitFor(関数) は、関数の中の確かめが通るまで繰り返す。toBeVisible() は「画面に見えている」。
        await waitFor(() => expect(canvas.getByText('塗りつぶした')).toBeVisible());
    },
};

export const Loading: Story = {
    name: '履歴が届くまでは、読み込み中を出す',
    // new Promise(() => {}) は、いつまでも届かない約束。履歴が届かない間の見た目を作る。ストーリーの loaders は meta の loaders を上書きする。
    loaders: [() => createFixture(new Promise(() => {}))],
    play: async ({ canvasElement }) => {
        const canvas = within(canvasElement);

        await expect(await canvas.findByText('読み込み中')).toBeVisible();
    },
};
