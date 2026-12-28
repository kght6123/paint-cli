// StrictMode は、開発中に書き方の誤りを見つけやすくする React の部品。{ } は、名前を指定した読み込み。
import { StrictMode } from 'react';
// createRoot は、HTML の箱に React の画面をつなぐ関数（昔の ReactDOM.render の代わり）。
import { createRoot } from 'react-dom/client';
// 名前を付けずに './styles.css' だけ読み込む。CSS は、読み込むだけで効く。
import './styles.css';

// document.getElementById は、HTML の中から id が一致する要素を探す。見つからなければ null。
const container = document.getElementById('root');

// function 名前() は関数の部品。React では、名前が大文字で始まり JSX を返す関数が「部品」になる。
function App() {
    // return ( ... ) の中が JSX。HTML に似た書き方で、画面の形を書く。
    return (
        // className は、HTML の class と同じ（JS の class と区別するための名前）。値のクラスは Tailwind。
        // min-h-screen は、高さを画面いっぱい以上に。bg-paper は、背景色（styles.css の --color-paper）。
        // p-6 は、内側の余白（6 ×0.25rem）。text-ink は、文字の色。
        // 中の h1 は、text-2xl が大きめの文字、font-bold が太字、text-accent が強調色（JSX の中には // を書けないので、ここにまとめる）。
        <main className="min-h-screen bg-paper p-6 text-ink">
            <h1 className="text-2xl font-bold text-accent">Paint</h1>
        </main>
    );
}

// 箱が無ければ、ここで止める（throw は、エラーを投げて処理を中断する）。この後ろでは container が null ではない。
if (container === null) {
    throw new Error('index.html に #root がありません');
}

// createRoot(箱).render(画面) で、箱の中に画面を描く。<StrictMode>...</StrictMode> は、中を包む部品。
// <App /> は、上の App 部品を置く（中身の無い要素は `/>` で閉じる）。
createRoot(container).render(
    <StrictMode>
        <App />
    </StrictMode>,
);
