import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, userEvent, waitFor, within } from 'storybook/test';
import { createProjectLoader } from '../hooks/projectLoader.ts';
import { createEventSourceStore } from '../hooks/useEventSource.ts';
import type { EventHandlers } from '../hooks/useEventSource.ts';
import { CURRENT } from '../hooks/viewer.ts';
import type { ProjectInfo } from '../hooks/viewer.ts';
import { SAMPLE_CHECKPOINTS, sampleImage } from '../samples/sample.ts';
import { ProjectPage } from './ProjectPage.tsx';

const COLORS = ['#3b6fd8', '#e0a23a', '#2f9e6f', '#c2487a', '#7a5ad8'];

// 選んだ絵と版から、見分けられる見本の絵を作る（本物の /api/image の代わり）。
function resolveImage(selected: string, revision: number): string {
    const seed = selected === CURRENT ? revision : Number(selected.slice(-2));

    return sampleImage(COLORS[seed % COLORS.length] ?? '#888888', '#101216');
}

function projectAt(revision: number, extra: ProjectInfo['checkpoints'] = []): ProjectInfo {
    return { width: 320, height: 200, project_revision: revision, checkpoints: [...SAMPLE_CHECKPOINTS, ...extra] };
}

function createFixture(load: () => Promise<ProjectInfo>) {
    const connection: { handlers: EventHandlers | undefined } = { handlers: undefined };
    const store = createEventSourceStore('/api/events', (_url, handlers) => {
        connection.handlers = handlers;

        return () => {
            connection.handlers = undefined;
        };
    });

    return {
        store,
        loader: createProjectLoader(load),
        server: { project: projectAt(5) },
        open: () => connection.handlers?.onOpen(),
        notify: (revision: number) => connection.handlers?.onItem({ id: '', data: `{"project_revision":${revision}}` }),
    };
}

type Fixture = ReturnType<typeof createFixture>;

function readyFixture(): Fixture {
    const fixture: Fixture = createFixture(async () => fixture.server.project);

    return fixture;
}

const NEWEST = {
    id: 'cp-0004',
    name: '仕上げ',
    seq: 4,
    project_revision: 9,
    restored_from: null,
    width: 320,
    height: 200,
};

const meta = {
    title: 'pages/ProjectPage',
    loaders: [() => readyFixture()],
    render: (_args, { loaded }) => {
        const fixture = loaded as Fixture;

        return <ProjectPage store={fixture.store} loader={fixture.loader} resolveImage={resolveImage} />;
    },
} satisfies Meta;

export default meta;

type Story = StoryObj<typeof meta>;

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

export const Loading: Story = {
    name: '読み込み中は、そのことを出す',
    loaders: [() => createFixture(() => new Promise(() => {}))],
    play: async ({ canvasElement }) => {
        await expect(await within(canvasElement).findByText('読み込み中')).toBeVisible();
    },
};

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
