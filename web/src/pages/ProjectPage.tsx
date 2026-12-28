import { Suspense, use, useDeferredValue, useReducer } from 'react';
import { Canvas } from '../components/organisms/Canvas.tsx';
import { History } from '../components/organisms/History.tsx';
import { ViewerLayout } from '../components/templates/ViewerLayout.tsx';
import type { EventStatus } from '../hooks/eventLog.ts';
import type { ProjectLoader } from '../hooks/projectLoader.ts';
import { useEventSource } from '../hooks/useEventSource.ts';
import type { EventSourceStore } from '../hooks/useEventSource.ts';
import { CURRENT, imageUrl, latestRevision, viewerReducer } from '../hooks/viewer.ts';

const STATUS_LABELS: Record<EventStatus, string> = { connecting: '接続中', open: '接続済み', closed: '切断' };

type Props = {
    store: EventSourceStore;
    loader: ProjectLoader;
    resolveImage?: (selected: string, revision: number) => string;
};

function ProjectBody({ store, loader, resolveImage = imageUrl }: Props) {
    const live = useEventSource(store);
    const [view, dispatch] = useReducer(viewerReducer, { selected: CURRENT });
    const revision = useDeferredValue(latestRevision(live.items));
    const result = use(loader.load(revision));
    const status = STATUS_LABELS[live.status];

    if (result.kind === 'error') {
        const message = `${result.message}（次の更新で読み直します）`;

        return (
            <ViewerLayout
                title="Paint"
                status={status}
                canvas={<p className="p-6 text-mute">{message}</p>}
                history={null}
            />
        );
    }

    const project = result.project;
    const checkpoint = project.checkpoints.find((entry) => entry.id === view.selected);
    const label = checkpoint === undefined ? '現在の絵' : `${checkpoint.name || checkpoint.id} の絵`;
    const canvas = (
        <Canvas
            src={resolveImage(view.selected, project.project_revision)}
            width={checkpoint?.width ?? project.width}
            height={checkpoint?.height ?? project.height}
            label={label}
        />
    );
    const history = (
        <History
            checkpoints={project.checkpoints}
            selected={view.selected}
            onSelect={(id) => dispatch({ type: 'select', id })}
        />
    );

    return <ViewerLayout title="Paint" status={status} canvas={canvas} history={history} />;
}

/** プロジェクトを読んで絵と履歴を出す。project.json が変わった知らせ（SSE）が来たら、読み直して現在の絵を更新する */
export function ProjectPage(props: Props) {
    return (
        <Suspense fallback={<p className="h-screen bg-stage p-6 text-mute">読み込み中</p>}>
            <ProjectBody {...props} />
        </Suspense>
    );
}
