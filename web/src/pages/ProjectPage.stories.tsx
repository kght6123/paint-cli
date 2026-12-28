import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, userEvent, waitFor, within } from 'storybook/test';
import { createDiffLoader } from '../hooks/diffLoader.ts';
// DiffInfo は、比べた結果の型。createDiffLoader は、比べた結果の入れ物を作る関数（偽の取得を渡す）。
import type { DiffInfo } from '../hooks/diff.ts';
import { createProjectLoader } from '../hooks/projectLoader.ts';
import type { LoaderOptions } from '../hooks/projectLoader.ts';
import { createEventSourceStore } from '../hooks/useEventSource.ts';
import type { EventHandlers } from '../hooks/useEventSource.ts';
import { CURRENT } from '../hooks/viewer.ts';
import type { ProjectInfo } from '../hooks/viewer.ts';
import { SAMPLE_CHECKPOINTS, sampleImage } from '../samples/sample.ts';
import { ProjectPage } from './ProjectPage.tsx';

// 見本の色の表。見本の絵は、テスト用に作ったグラデーション（sampleImage）で、実在の絵ではない。
const COLORS = ['#3b6fd8', '#e0a23a', '#2f9e6f', '#c2487a', '#7a5ad8'];

// 本物の /api/image の代わりに、選んだ絵と版から、見分けられる見本の絵の道を作る。selected.slice(-2) は、id（cp-0002）の最後の 2 文字、Number(...) は数にする。COLORS[seed % COLORS.length] ?? '#888888' の % は余り（色の数で回す）、?? は、無ければ代わりの色。
function resolveImage(selected: string, revision: number): string {
    const seed = selected === CURRENT ? revision : Number(selected.slice(-2));

    return sampleImage(COLORS[seed % COLORS.length] ?? '#888888', '#101216');
}

// 見本のプロジェクト（版を指定）。extra = [] は、渡されなければ空の配列の既定値。ProjectInfo['checkpoints'] は、型の中の項目の型を取り出す書き方。[...a, ...b] は、2 つの配列をつなぐ。
function projectAt(revision: number, extra: ProjectInfo['checkpoints'] = []): ProjectInfo {
    return { width: 320, height: 200, project_revision: revision, checkpoints: [...SAMPLE_CHECKPOINTS, ...extra] };
}

// 見本の比べた結果。80,50 から 160×100 の範囲が変わった（320×200 の絵の、左から 25%・上から 25%・幅と高さが 50%）。
// 見本の比べた結果。
const CHANGED: DiffInfo = {
    changed_pixels: 1200,
    bbox: { x: 80, y: 50, w: 160, h: 100 },
    size_changed: false,
    canvas: { width: 320, height: 200 },
    regions: { added: [], changed: ['r1'], removed: [] },
};

// 偽の SSE の入れ物と、偽の読み込みをまとめた見本の道具。接続を開く関数を差し替えて、handlers を覚え、テストの側から open・notify で出来事を流す（EventLog.stories.tsx と同じ作り）。server.project を書き換えてから notify すると、次の読み込みは新しいプロジェクトを返す。
function createFixture(load: () => Promise<ProjectInfo>, options: LoaderOptions = {}) {
    const connection: { handlers: EventHandlers | undefined } = { handlers: undefined };
    const store = createEventSourceStore('/api/events', (_url, handlers) => {
        connection.handlers = handlers;

        return () => {
            connection.handlers = undefined;
        };
    });

    const server = { project: projectAt(5), diff: CHANGED };

    return {
        store,
        loader: createProjectLoader(load, options),
        diffs: createDiffLoader(async () => server.diff),
        server,
        open: () => connection.handlers?.onOpen(),
        notify: (revision: number) => connection.handlers?.onItem({ id: '', data: `{"project_revision":${revision}}` }),
    };
}

// ReturnType<typeof 関数> は、その関数が返す値の型。
type Fixture = ReturnType<typeof createFixture>;

// 読み込みがすぐ終わる道具。const fixture: Fixture = createFixture(async () => fixture.server.project) は、自分自身の中身を、あとで呼ばれるときに読む（その場では呼ばない）。
function readyFixture(): Fixture {
    const fixture: Fixture = createFixture(async () => fixture.server.project);

    return fixture;
}

// あとから増える、新しいチェックポイントの見本。
const NEWEST = {
    id: 'cp-0004',
    name: '仕上げ',
    seq: 4,
    project_revision: 9,
    restored_from: null,
    width: 320,
    height: 200,
};

// loaders は、ストーリーごとに、描く前に道具を作る。render は、loaded（loaders の結果）から ProjectPage を描く。loaded as Fixture は、型を言い換える書き方。
const meta = {
    title: 'pages/ProjectPage',
    loaders: [() => readyFixture()],
    render: (_args, { loaded }) => {
        const fixture = loaded as Fixture;

        return (
            <ProjectPage
                store={fixture.store}
                loader={fixture.loader}
                diffs={fixture.diffs}
                resolveImage={resolveImage}
            />
        );
    },
} satisfies Meta;

export default meta;

type Story = StoryObj<typeof meta>;

// userEvent.click は、人と同じ操作。findByRole は、現れるまで待つ（get は、すぐ探す）。waitFor は、条件が真になるまで待つ。toHaveAttribute('src', ...) は、絵の道が、期待した見本か。
export const Select: Story = {
    name: '履歴を選ぶと、その時点の絵に替わり、現在を選ぶと現在の絵に戻る',
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        fixture.open();
        fixture.notify(5);
        const current = await canvas.findByRole('img', { name: '現在の絵' });
        await expect(current).toHaveAttribute('src', resolveImage(CURRENT, 5));

        await userEvent.click(canvas.getByRole('button', { name: /色を足した/ }));
        const older = await canvas.findByRole('img', { name: '色を足した の絵' });
        await expect(older).toHaveAttribute('src', resolveImage('cp-0002', 5));

        await userEvent.click(canvas.getByRole('button', { name: /現在/ }));
        await expect(await canvas.findByRole('img', { name: '現在の絵' })).toHaveAttribute(
            'src',
            resolveImage(CURRENT, 5),
        );
    },
};

// server.project を新しい版に替えて notify(9) すると、SSE の知らせとして届く。画面は、履歴に新しい行が増え、現在の絵の道が版 9 のものに替わる。queryByRole は、無ければ null（get と違い、無くても失敗しない）。
export const Updated: Story = {
    name: 'project.json の変更を受けたら、履歴と現在の絵を更新する',
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        fixture.open();
        fixture.notify(5);
        await canvas.findByRole('img', { name: '現在の絵' });
        await expect(canvas.queryByRole('button', { name: /仕上げ/ })).toBeNull();

        fixture.server.project = projectAt(9, [NEWEST]);
        fixture.notify(9);

        await canvas.findByRole('button', { name: /仕上げ/ });
        await waitFor(() =>
            expect(canvas.getByRole('img', { name: '現在の絵' })).toHaveAttribute('src', resolveImage(CURRENT, 9)),
        );
        await expect(canvas.getByRole('status')).toHaveTextContent('接続済み');
    },
};

// 履歴の絵を見ている間に、新しい版の知らせが来ても、見ている絵（下描き）は替わらない。履歴の一覧だけ更新される。
export const Pinned: Story = {
    name: '履歴の絵を見ている間に変更が来ても、見ている絵は替わらない',
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        fixture.open();
        fixture.notify(5);
        await userEvent.click(await canvas.findByRole('button', { name: /下描き/ }));
        await canvas.findByRole('img', { name: '下描き の絵' });

        fixture.server.project = projectAt(9, [NEWEST]);
        fixture.notify(9);

        await canvas.findByRole('button', { name: /仕上げ/ });
        await expect(canvas.getByRole('img', { name: '下描き の絵' })).toHaveAttribute(
            'src',
            resolveImage('cp-0001', 9),
        );
    },
};

// new Promise(() => {}) は、いつまでも終わらない約束。読み込み中の表示を確かめる。
export const Loading: Story = {
    name: '読み込み中は、そのことを出す',
    loaders: [() => createFixture(() => new Promise(() => {}))],
    play: async ({ canvasElement }) => {
        await expect(await within(canvasElement).findByText('読み込み中')).toBeVisible();
    },
};

// async の中で throw すると、失敗する約束になる。loader は、これを error の結果にして、画面に理由を出す。次の版が届くと読み直して、絵が出る。
export const Failed: Story = {
    name: '読み込みに失敗したら、理由を出して、次の更新で読み直す',
    loaders: [
        () => {
            const fixture: Fixture = createFixture(async () => {
                if (fixture.server.project.project_revision < 9) throw new Error('書き込み中です');

                return fixture.server.project;
            });

            return fixture;
        },
    ],
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        fixture.open();
        fixture.notify(5);
        await expect(await canvas.findByText(/書き込み中です/)).toBeVisible();

        fixture.server.project = projectAt(9, [NEWEST]);
        fixture.notify(9);

        await canvas.findByRole('img', { name: '現在の絵' });
    },
};

// 失敗は、決めた時間だけ覚えて、そのあと捨てて読み直す。新しい知らせ（SSE）が来なくても、画面が自分で読み直して絵を出す。retryMs を短くして待ち時間を減らす。
export const Retried: Story = {
    name: '読み込みに失敗しても、少し待てば自分で読み直して絵を出す',
    loaders: [
        () => {
            const log = { calls: 0 };
            const fixture: Fixture = createFixture(
                async () => {
                    log.calls += 1;
                    if (log.calls === 1) throw new Error('書き込み中です');

                    return fixture.server.project;
                },
                { intervalMs: 0, retryMs: 50 },
            );

            return fixture;
        },
    ],
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        fixture.open();
        await expect(await canvas.findByText(/書き込み中です/)).toBeVisible();

        await expect(await canvas.findByRole('img', { name: '現在の絵' })).toBeVisible();
    },
};

// 連続の知らせの間は、少しずつ間をあけて流す。取得の回数を数えて、知らせの数より少ないことを確かめる。
export const Throttled: Story = {
    name: '知らせが続いても、読み込みはまとめて、最後の版の絵を出す',
    loaders: [
        () => {
            const log = { calls: 0 };
            const fixture: Fixture = createFixture(
                async () => {
                    log.calls += 1;

                    return fixture.server.project;
                },
                { intervalMs: 200 },
            );

            return Object.assign(fixture, { log });
        },
    ],
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture & { log: { calls: number } };

        fixture.open();
        fixture.notify(5);
        await canvas.findByRole('img', { name: '現在の絵' });
        const before = fixture.log.calls;

        for (const revision of [6, 7, 8, 9, 10]) {
            fixture.server.project = projectAt(revision);
            fixture.notify(revision);
            await new Promise((resolve) => setTimeout(resolve, 10));
        }
        await waitFor(() =>
            expect(canvas.getByRole('img', { name: '現在の絵' })).toHaveAttribute('src', resolveImage(CURRENT, 10)),
        );

        await expect(fixture.log.calls - before).toBeLessThan(5);
    },
};

// findByRole は、現れるまで待つ。selectOptions で前を選び直すと、前の絵の道が替わる。もう一度ボタンを押すと、ワイプが閉じて「現在の絵」に戻る。
export const Wipe: Story = {
    name: 'ワイプで比べるを押すと前と後ろを重ねて見せ、選び直すと絵が替わり、もう一度押すと戻る',
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        fixture.open();
        fixture.notify(5);
        await userEvent.click(await canvas.findByRole('button', { name: 'ワイプで比べる' }));
        await expect(await canvas.findByRole('img', { name: '前: cp-0003' })).toHaveAttribute(
            'src',
            resolveImage('cp-0003', 5),
        );
        await expect(canvas.getByRole('img', { name: '後: 現在' })).toHaveAttribute('src', resolveImage(CURRENT, 5));

        await userEvent.selectOptions(canvas.getByRole('combobox', { name: '前' }), 'cp-0001');
        await expect(await canvas.findByRole('img', { name: '前: 下描き' })).toHaveAttribute(
            'src',
            resolveImage('cp-0001', 5),
        );
        await userEvent.selectOptions(canvas.getByRole('combobox', { name: '後ろ' }), 'cp-0002');
        await expect(await canvas.findByRole('img', { name: '後: 色を足した' })).toHaveAttribute(
            'src',
            resolveImage('cp-0002', 5),
        );

        await userEvent.click(canvas.getByRole('button', { name: 'ワイプで比べる' }));
        await expect(await canvas.findByRole('img', { name: '現在の絵' })).toBeVisible();
    },
};

// fixture.server.project を、チェックポイントが空のプロジェクトに替えてから開く。toBeDisabled は、押せない状態か。
export const WipeUnavailable: Story = {
    name: 'チェックポイントが無いときは、ワイプで比べるを押せない',
    loaders: [
        () => {
            const fixture: Fixture = createFixture(async () => fixture.server.project);
            fixture.server.project = { width: 320, height: 200, project_revision: 1, checkpoints: [] };

            return fixture;
        },
    ],
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        fixture.open();
        fixture.notify(1);
        await canvas.findByRole('img', { name: '現在の絵' });

        await expect(canvas.getByRole('button', { name: 'ワイプで比べる' })).toBeDisabled();
    },
};

// 前と後ろにチェックポイントを選ぶと、/api/diff の bbox が、絵の上に枠で出る（80/320 = 25%）。前の絵（cp-0001）は半分の大きさ（160×100）にして、大きさが違う 2 枚でも、枠が台紙（大きいほう = 後ろの絵 320×200）に対する割合の位置に出ることを確かめる（getBoundingClientRect は、画面上の位置と大きさ）。差が無ければ「変更なし」。現在との比較は、下の WithCurrent と WithCurrentUpdated で確かめる。
// toEqual([...]) は、配列の中身が等しいか。frame.style.left は、要素に直接書かれた style の値（% のまま）。userEvent.selectOptions で後ろを選ぶと、前（既定は最新のチェックポイント）との比較が始まる。
export const Bbox: Story = {
    name: '2 つのチェックポイントを比べると、変更範囲を枠で重ね、変更の数を出す',
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        const small = { ...SAMPLE_CHECKPOINTS[0], width: 160, height: 100 };

        fixture.server.project = { ...projectAt(5), checkpoints: [small, ...SAMPLE_CHECKPOINTS.slice(1)] };
        fixture.open();
        fixture.notify(5);
        await userEvent.click(await canvas.findByRole('button', { name: 'ワイプで比べる' }));
        await userEvent.selectOptions(canvas.getByRole('combobox', { name: '前' }), 'cp-0001');
        await userEvent.selectOptions(canvas.getByRole('combobox', { name: '後ろ' }), 'cp-0002');

        const frame = await canvas.findByRole('img', { name: '変更範囲' });
        const stage = canvas.getByRole('img', { name: '後: 色を足した' }).getBoundingClientRect();
        await expect([frame.style.left, frame.style.top, frame.style.width, frame.style.height]).toEqual([
            '25%',
            '25%',
            '50%',
            '50%',
        ]);
        await expect(frame.getBoundingClientRect().left - stage.left).toBeCloseTo(stage.width / 4, 0);
        await expect(canvas.getByText(/変更 1200 画素/)).toBeVisible();
    },
};

// fixture.server.diff を、差が無い結果（bbox が null）に替えてから開く。findByText('変更なし', {}, { timeout: 4000 }) は、4 秒まで待つ（第 2 引数は設定なし、第 3 引数が待ち時間）。queryByRole は、無ければ null。
export const NoChange: Story = {
    name: '差が無いときは、枠を出さず、変更なしと出す',
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        fixture.server.diff = { ...CHANGED, changed_pixels: 0, bbox: null };
        fixture.open();
        fixture.notify(5);
        await userEvent.click(await canvas.findByRole('button', { name: 'ワイプで比べる' }));
        await userEvent.selectOptions(canvas.getByRole('combobox', { name: '後ろ' }), 'cp-0002');

        await expect(await canvas.findByText('変更なし', {}, { timeout: 4000 })).toBeVisible();
        await expect(canvas.queryByRole('img', { name: '変更範囲' })).toBeNull();
    },
};

// ワイプの既定は、前が最新のチェックポイント、後ろが現在。現在との比較でも、枠と数が出る（「出せません」の文は出ない）。
export const WithCurrent: Story = {
    name: '現在との比較でも、変更範囲を枠で重ね、変更の数を出す',
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        fixture.open();
        fixture.notify(5);
        await userEvent.click(await canvas.findByRole('button', { name: 'ワイプで比べる' }));

        const frame = await canvas.findByRole('img', { name: '変更範囲' });
        await expect([frame.style.left, frame.style.width]).toEqual(['25%', '50%']);
        await expect(await canvas.findByText(/変更 1200 画素/)).toBeVisible();
        await expect(canvas.queryByText(/現在との比較では/)).toBeNull();
    },
};

// 現在との比較を開いたまま、絵が変わった（SSE の project 通知で版が 5 から 9 に進んだ）。サーバー側の比べた結果を替えて notify(9) すると、枠と数が新しい結果になる。
// projectAt(9) は、版 9 の見本のプロジェクト。{ ...CHANGED, changed_pixels: 320, bbox: {...} } は、CHANGED の項目を写して、2 つだけ替える。10% は、幅 32 ÷ 絵の幅 320。canvas.findByText(/正規表現/) は、文字が現れるまで待つ。
export const WithCurrentUpdated: Story = {
    name: '現在との比較を開いたまま絵が変わると、枠と数が新しくなる',
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        fixture.open();
        fixture.notify(5);
        await userEvent.click(await canvas.findByRole('button', { name: 'ワイプで比べる' }));
        await canvas.findByText(/変更 1200 画素/);

        fixture.server.project = projectAt(9);
        fixture.server.diff = { ...CHANGED, changed_pixels: 320, bbox: { x: 0, y: 0, w: 32, h: 20 } };
        fixture.notify(9);

        await canvas.findByText(/変更 320 画素/);
        const frame = canvas.getByRole('img', { name: '変更範囲' });
        await expect([frame.style.left, frame.style.width]).toEqual(['0%', '10%']);
    },
};

// 等倍のボタンを押すと、倍率が 100% になる。ワイプで比べる画面に替えても、同じ 100% が出る（拡大の状態は ProjectBody が持つ）。
export const Zoom: Story = {
    name: '等倍にすると倍率を出し、ワイプで比べても拡大が保たれる',
    play: async ({ canvasElement, loaded }) => {
        const canvas = within(canvasElement);
        const fixture = loaded as Fixture;

        fixture.open();
        fixture.notify(5);
        await userEvent.click(await canvas.findByRole('button', { name: '等倍' }));
        await expect(canvas.getByText('100%')).toBeVisible();

        await userEvent.click(canvas.getByRole('button', { name: 'ワイプで比べる' }));
        await expect(await canvas.findByRole('img', { name: '後: 現在' })).toBeVisible();
        await expect(canvas.getByText('100%')).toBeVisible();
    },
};
