// StrictMode は、開発中に書き方の誤りを見つけやすくする React の部品。{ } は、名前を指定した読み込み。
import { StrictMode } from 'react';
// createRoot は、HTML の箱に React の画面をつなぐ関数（昔の ReactDOM.render の代わり）。
import { createRoot } from 'react-dom/client';
// 名前を付けずに './styles.css' だけ読み込む。CSS は、読み込むだけで効く。
import './styles.css';
// 画面の入口は、pages と hooks を読んで組み立てる場所（段の外なので、どれも読める）。createEventSourceStore は SSE の入れ物、createProjectLoader は版ごとの読み込み、fetchProject は本物の API の呼び出し、ProjectPage は画面。
import { createDiffLoader } from './hooks/diffLoader.ts';
import { createProjectLoader } from './hooks/projectLoader.ts';
import { createEventSourceStore } from './hooks/useEventSource.ts';
import { fetchDiff, fetchProject } from './pages/api.ts';
import { ProjectPage } from './pages/ProjectPage.tsx';

// document.getElementById は、HTML の中から id が一致する要素を探す。見つからなければ null。
const container = document.getElementById('root');

// store は SSE（/api/events）の入れ物、loader は版ごとのプロジェクトの読み込み。部品の外（モジュールの一番上）で 1 回だけ作る。部品の中で作ると、描き直すたびに作り直して、接続も読み込みもやり直しになる。'/api/events' は paint serve の SSE の道。
const store = createEventSourceStore('/api/events');
const loader = createProjectLoader(fetchProject);
// diffs は、比べた結果の入れ物。loader と同じく、部品の外で 1 回だけ作る。
const diffs = createDiffLoader(fetchDiff);

// 箱が無ければ、ここで止める（throw は、エラーを投げて処理を中断する）。この後ろでは container が null ではない。
if (container === null) {
    throw new Error('index.html に #root がありません');
}

// createRoot(箱).render(画面) で、箱の中に画面を描く。<StrictMode>...</StrictMode> は、中を包む部品。
// <ProjectPage store={store} loader={loader} diffs={diffs} /> は、画面の部品に、上で作った入れ物と読み込みを props で渡して置く（中身の無い要素は `/>` で閉じる）。
createRoot(container).render(
    <StrictMode>
        <ProjectPage store={store} loader={loader} diffs={diffs} />
    </StrictMode>,
);
