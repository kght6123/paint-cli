// use は、Promise を読むフック（届くまで Suspense の fallback が出る。EventLog.tsx で説明済み）。useDeferredValue は、値が変わったあとも、新しい値の用意（読み込み）ができるまで、古い値を使い続けるフック。useReducer は EventLog.tsx で説明済み。
import { Suspense, use, useDeferredValue, useReducer, useSyncExternalStore } from 'react';
// Dispatch<操作の型> は、useReducer が返す dispatch 関数の型。
import type { Dispatch } from 'react';
// pages は、下の段（organisms・templates）を全部読める。
// BboxFrame は atom（変更範囲の枠）。describeDiff は、比べた結果の説明の文字（hooks/diff.ts）。useDiff は、比べた結果を読むフック（hooks/diffLoader.ts）。
import { BboxFrame } from '../components/atoms/BboxFrame.tsx';
import { Button } from '../components/atoms/Button.tsx';
import { Canvas } from '../components/organisms/Canvas.tsx';
import { ComparePanel } from '../components/organisms/ComparePanel.tsx';
import { History } from '../components/organisms/History.tsx';
import { ViewerLayout } from '../components/templates/ViewerLayout.tsx';
import { describeDiff } from '../hooks/diff.ts';
import { useDiff } from '../hooks/diffLoader.ts';
import type { DiffLoader } from '../hooks/diffLoader.ts';
import type { EventStatus } from '../hooks/eventLog.ts';
import type { ProjectLoader } from '../hooks/projectLoader.ts';
import { useEventSource } from '../hooks/useEventSource.ts';
import type { EventSourceStore } from '../hooks/useEventSource.ts';
import { CURRENT, imageUrl, latestRevision, viewerReducer } from '../hooks/viewer.ts';
import type { ProjectInfo, ViewerAction, ViewerState } from '../hooks/viewer.ts';
import { INITIAL_WIPE, compareOptions, wipeReducer } from '../hooks/wipe.ts';
// FIT は画面に合わせた状態、zoomReducer は拡大の reducer。ZoomAction と ZoomState は、その操作と状態の型（hooks/zoom.ts）。
import { FIT, zoomReducer } from '../hooks/zoom.ts';
import type { ZoomAction, ZoomState } from '../hooks/zoom.ts';
import type { WipeAction, WipeState } from '../hooks/wipe.ts';

// 接続の状態の名前を、画面に出す文字に直す表（EventLog.tsx と同じ形。Record<キー, 値> は、キーごとの値のオブジェクト）。
const STATUS_LABELS: Record<EventStatus, string> = { connecting: '接続中', open: '接続済み', closed: '切断' };

// store は SSE の入れ物、loader は版ごとの読み込み（どちらも main.tsx で作る）。resolveImage? の ? は、書かなくてもよい。絵の道を作る関数で、書かなければ本物の道（imageUrl）。ストーリーでは、見本の絵を返す関数を渡す。
type Props = {
    store: EventSourceStore;
    loader: ProjectLoader;
    // diffs は、比べた結果の入れ物（main.tsx で作る）。
    diffs: DiffLoader;
    resolveImage?: (selected: string, revision: number) => string;
};

// Zooming は、拡大の状態（zoom）と、操作を渡す関数（onZoom）をまとめた型。ProjectBody が持ち、Canvas と ComparePanel に {...zooming} と、項目ごとに props として渡す。絵の見かたを替えても、拡大は保たれる。
type Zooming = { zoom: ZoomState; onZoom: Dispatch<ZoomAction> };

// 下の WipeView が受け取る値。ProjectBody が持つ状態（wipe）と dispatch を、子の部品へ props で渡す。
type WipeViewProps = {
    project: ProjectInfo;
    wipe: WipeState;
    dispatch: Dispatch<WipeAction>;
    diffs: DiffLoader;
    zooming: Zooming;
    resolveImage: (selected: string, revision: number) => string;
};

// 枠・説明の部品が受け取る値。from と to は、比べる 2 つのチェックポイントの id。
type DiffProps = { diffs: DiffLoader; from: string; to: string };

// 説明の文字のクラス。text-center は中央揃え、text-sm は小さめの文字、text-mute は控えめな色。
const NOTE = 'text-center text-sm text-mute';

// 比べた結果の枠。届くまで・差が無い（bbox が null）とき・読み込みに失敗したときは、何も出さない。
// result?.kind は、result が undefined（まだ届いていない）なら undefined、あれば kind（?. は viewer.ts で説明済み）。条件 ? <A /> : null は、条件が真なら A、偽なら何も出さない（null）。
function DiffFrame({ diffs, from, to }: DiffProps) {
    const result = useDiff(diffs, from, to);

    return result?.kind === 'ok' && result.diff.bbox !== null ? (
        <BboxFrame bbox={result.diff.bbox} canvas={result.diff.canvas} />
    ) : null;
}

// 比べた結果の説明（変更なし、変更の数など）。届くまでは「比べています」、失敗したときは、その理由。
// 入れ子の 条件 ? A : 条件 ? B : C は、上から順に調べる。届いていなければ「比べています」、成功なら describeDiff の文字、失敗ならその理由。
function DiffNote({ diffs, from, to }: DiffProps) {
    const result = useDiff(diffs, from, to);
    const text =
        result === undefined ? '比べています' : result.kind === 'ok' ? describeDiff(result.diff) : result.message;

    return <p className={NOTE}>{text}</p>;
}

// 枠と説明を作る。/api/diff はチェックポイントの id だけを受けるので、現在との比較では、読まずに、そのことを伝える。
// 早めの return で、現在との比較のときを先に返す。返すのは { overlay, note } のオブジェクトで、WipeView が {...diffParts(...)} と、ComparePanel の props に広げて渡す。<DiffFrame diffs={diffs} from={from} to={to} /> は、部品を置く。
function diffParts({ diffs, from, to }: DiffProps) {
    if (from === CURRENT || to === CURRENT) {
        return { overlay: null, note: <p className={NOTE}>現在との比較では、変更範囲を出せません</p> };
    }

    return {
        overlay: <DiffFrame diffs={diffs} from={from} to={to} />,
        note: <DiffNote diffs={diffs} from={from} to={to} />,
    };
}

// ワイプで比べる画面。前を選んでいなければ、いちばん新しいチェックポイント（無ければ現在）。選んだ id から、絵の道・名前・大きさを作って ComparePanel に渡す。
function WipeView({ project, wipe, dispatch, diffs, zooming, resolveImage }: WipeViewProps) {
    // a ?? b ?? c は、a が無ければ b、b も無ければ c。前を選んでいなければ、最後（いちばん新しい）のチェックポイントの id（at(-1) は最後の要素、?. は、無ければ undefined）。
    const before = wipe.before ?? project.checkpoints.at(-1)?.id ?? CURRENT;
    const options = compareOptions(project.checkpoints);
    // 後ろの絵の大きさ。find で見つけたチェックポイントか、無ければ（現在なら）project。どちらも width と height を持つ。title は、id から画面に出す名前を引く小さな関数（find で探し、?. で無ければ undefined、?? id で見つからなければ id）。
    const size = project.checkpoints.find((entry) => entry.id === wipe.after) ?? project;
    const title = (id: string) => options.find((option) => option.id === id)?.title ?? id;

    return (
        <ComparePanel
            options={options}
            before={before}
            after={wipe.after}
            beforeSrc={resolveImage(before, project.project_revision)}
            afterSrc={resolveImage(wipe.after, project.project_revision)}
            beforeLabel={`前: ${title(before)}`}
            afterLabel={`後: ${title(wipe.after)}`}
            width={size.width}
            height={size.height}
            ratio={wipe.ratio}
            {...zooming}
            // {...式} は、オブジェクトの項目（overlay と note）を、props として全部渡す。
            {...diffParts({ diffs, from: before, to: wipe.after })}
            // onBefore などの () => dispatch(...) は、選んだ・動かしたとき、reducer に操作を送る、その場で書いた関数。
            onBefore={(id) => dispatch({ type: 'before', id })}
            onAfter={(id) => dispatch({ type: 'after', id })}
            onRatio={(ratio) => dispatch({ type: 'ratio', ratio })}
        />
    );
}

// { store, loader, resolveImage = imageUrl } は、props を名前に分けて受ける。= imageUrl は、渡されなかったときの既定値。部品の中は、フック → 計算した値 → イベントの関数 → JSX の順。
function ProjectBody({ store, loader, diffs, resolveImage = imageUrl }: Props) {
    // useEventSource は、SSE の最新の状態を読む（useSyncExternalStore。hooks/useEventSource.ts）。
    const live = useEventSource(store);
    // useReducer(reducer, 最初の状態) は [状態, dispatch] の組。dispatch({ type: 'select', id }) で、見る絵を替える。最初はいまの絵（CURRENT）。
    const [view, dispatch] = useReducer(viewerReducer, { selected: CURRENT });
    const [wipe, wipeDispatch] = useReducer(wipeReducer, INITIAL_WIPE);
    // 拡大の状態も useReducer で持つ（見る絵や、ワイプの開閉をまたいで、倍率と位置を覚えておく）。
    const [zoom, zoomDispatch] = useReducer(zoomReducer, FIT);
    // latestRevision(live.items) は、SSE で届いた、いちばん新しい版（まだ無ければ undefined）。useDeferredValue で包むと、新しい版が届いても、読み込みが終わるまで古い画面が残り、読み込み中の表示に戻らない。
    const revision = useDeferredValue(latestRevision(live.items));
    // useSyncExternalStore(subscribe, getSnapshot) は、外の値を読む（EventLog.tsx で説明済み）。ここでは、loader が失敗を捨てて「読み直してよい」と知らせたとき、この部品を描き直すために使う（useEffect は使えない）。返す値（版の番号）は使わない。呼ぶのは、描き直しのきっかけを受け取るためだけで、読み直すかどうかは、次の描き直しで loader.load が決める（捨てた失敗は、新しい Promise で読み直す）。
    useSyncExternalStore(loader.subscribe, loader.getVersion);
    // use(loader.load(revision)) は、その版のプロジェクトが届くまで待つ（最初は、Suspense の fallback が出る）。同じ版なら同じ Promise なので、描き直しても読み込み直さない。版が変わると、新しい読み込みが始まる（現在の絵を更新する仕組み）。
    const result = use(loader.load(revision));
    const status = STATUS_LABELS[live.status];

    // result.kind を調べると、この中では result.message が使え、外では result.project が使える（判別つきユニオン。projectLoader.ts で説明済み）。早めに return して、失敗のときの画面を返す。history={null} は、履歴の場所を空にする。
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

    return (
        <ProjectView
            project={result.project}
            status={status}
            view={view}
            dispatch={dispatch}
            wipe={wipe}
            wipeDispatch={wipeDispatch}
            diffs={diffs}
            zooming={{ zoom, onZoom: zoomDispatch }}
            resolveImage={resolveImage}
        />
    );
}

type ViewProps = {
    project: ProjectInfo;
    status: string;
    view: ViewerState;
    dispatch: Dispatch<ViewerAction>;
    wipe: WipeState;
    wipeDispatch: Dispatch<WipeAction>;
    diffs: DiffLoader;
    zooming: Zooming;
    resolveImage: (selected: string, revision: number) => string;
};

// 読み込めたプロジェクトの画面。見る絵と、ワイプの状態は、読み込みの失敗をまたいで覚えておくため、ProjectBody が持ち、ここへ渡す。
function ProjectView({ project, status, view, dispatch, wipe, wipeDispatch, diffs, zooming, resolveImage }: ViewProps) {
    // find((entry) => 条件) は、条件に合う最初のチェックポイント（無ければ undefined）。undefined なら、いまの絵を見ている。
    const checkpoint = project.checkpoints.find((entry) => entry.id === view.selected);
    // `${a || b}...` の || は、a が空の文字なら b。名前が空なら id を出す。
    const label = checkpoint === undefined ? '現在の絵' : `${checkpoint.name || checkpoint.id} の絵`;
    // <Button> は atom（Button.tsx）。aria-pressed は押された状態、disabled は、押せない（チェックポイントが 1 つも無いとき）。onClick で、開閉の操作を reducer に送る。variant は、開いているとき目立つ色。
    const toggle = (
        <Button
            variant={wipe.open ? 'primary' : 'secondary'}
            aria-pressed={wipe.open}
            disabled={project.checkpoints.length === 0}
            onClick={() => wipeDispatch({ type: 'toggle' })}
        >
            ワイプで比べる
        </Button>
    );
    // 開いているときは、絵の代わりにワイプの画面を canvas の場所に置く（下の canvas={wipe.open ? wipeView : canvas}）。actions={toggle} は、上の帯にボタンを置く。
    const wipeView = (
        <WipeView
            project={project}
            wipe={wipe}
            dispatch={wipeDispatch}
            diffs={diffs}
            zooming={zooming}
            resolveImage={resolveImage}
        />
    );
    // JSX は変数に入れて、あとで渡せる。checkpoint?.width ?? project.width は、「チェックポイントがあればその幅、無ければ（いまの絵なら）プロジェクトの幅」（?. は、無ければ undefined、?? は、undefined のときの代わり）。絵の道は resolveImage(見る絵, 版) で作る。
    const canvas = (
        <Canvas
            src={resolveImage(view.selected, project.project_revision)}
            width={checkpoint?.width ?? project.width}
            height={checkpoint?.height ?? project.height}
            label={label}
            {...zooming}
        />
    );
    // onSelect={(id) => dispatch({ type: 'select', id })} は、履歴の行を選んだとき、見る絵を替える操作を reducer に送る、その場で書いた関数。
    const history = (
        <History
            checkpoints={project.checkpoints}
            selected={view.selected}
            onSelect={(id) => dispatch({ type: 'select', id })}
        />
    );

    return (
        <ViewerLayout
            title="Paint"
            status={status}
            actions={toggle}
            canvas={wipe.open ? wipeView : canvas}
            history={history}
        />
    );
}

/** プロジェクトを読んで絵と履歴を出す。project.json が変わった知らせ（SSE）が来たら、読み直して現在の絵を更新する */
// <Suspense fallback={...}> は、中の部品が待っている間、fallback を出す。{...props} は、受け取った props を全部、中の ProjectBody に渡す。className の h-screen は高さを画面いっぱい、bg-stage は暗い背景、p-6 は余白、text-mute は控えめな文字色。
export function ProjectPage(props: Props) {
    return (
        <Suspense fallback={<p className="h-screen bg-stage p-6 text-mute">読み込み中</p>}>
            <ProjectBody {...props} />
        </Suspense>
    );
}
