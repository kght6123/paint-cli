// StrictMode は、開発中に書き方の誤りを見つけやすくする React の部品。{ } は、名前を指定した読み込み。
import { StrictMode } from 'react';
// createRoot は、HTML の箱に React の画面をつなぐ関数（昔の ReactDOM.render の代わり）。
import { createRoot } from 'react-dom/client';
// 名前を付けずに './styles.css' だけ読み込む。CSS は、読み込むだけで効く。
import './styles.css';
import { createProjectLoader } from './hooks/projectLoader.ts';
import { createEventSourceStore } from './hooks/useEventSource.ts';
import { fetchProject } from './pages/api.ts';
import { ProjectPage } from './pages/ProjectPage.tsx';

// document.getElementById は、HTML の中から id が一致する要素を探す。見つからなければ null。
const container = document.getElementById('root');

// store は SSE（/api/events）の入れ物、loader は版ごとのプロジェクトの読み込み。画面の外で 1 回だけ作る。
const store = createEventSourceStore('/api/events');
const loader = createProjectLoader(fetchProject);

// 箱が無ければ、ここで止める（throw は、エラーを投げて処理を中断する）。この後ろでは container が null ではない。
if (container === null) {
    throw new Error('index.html に #root がありません');
}

// createRoot(箱).render(画面) で、箱の中に画面を描く。<StrictMode>...</StrictMode> は、中を包む部品。
// <App /> は、上の App 部品を置く（中身の無い要素は `/>` で閉じる）。
createRoot(container).render(
    <StrictMode>
        <ProjectPage store={store} loader={loader} />
    </StrictMode>,
);
