// ReactNode は、JSX の中に置けるもの全部（要素・文字・null など）の型。型だけ読む（import type）ので、実行時には消える。
import type { ReactNode } from 'react';

// canvas と history は、はめ込む場所。ReactNode を受け取り、中に何を置くかは使う側（pages）が決める。
// actions? の ? は、書かなくてもよい（書かなければ null）。上の帯に置くボタンなどを、props で受ける。
type Props = { title: string; status: string; actions?: ReactNode; canvas: ReactNode; history: ReactNode };

// テンプレートは、段（atoms < molecules < organisms < templates < pages）の中で、配置だけを決める。データは取らない。
/** 閲覧画面の配置。上に題と接続の様子、左に絵（主役）、右に履歴 */
// 帯の右側は、操作（actions）と接続の様子を横に並べる <div>（flex と gap-3）。actions = null は、渡されなかったときの既定値。
export function ViewerLayout({ title, status, actions = null, canvas, history }: Props) {
    // 全体は縦に並べる箱。flex は並べる箱にする、h-screen は高さを画面いっぱい、flex-col は縦並び、bg-stage は暗い背景（styles.css の @theme）、text-fg は明るい文字色。
    // <header>（上の帯）: flex と justify-between で、題と接続の様子を左右の端に離して置く。border-b は下の線、border-edge は線の色、bg-panel は帯の面の色、px-4 py-2 は左右・上下の余白。
    // <h1> の text-sm は小さめの文字、font-semibold は少し太い字、tracking-wide は字の間を少し広く。
    // <p role="status"> は、接続の様子（読み上げソフトに「状態」と伝える）。text-xs は小さい文字、text-mute は控えめな色。
    // 下の段: flex min-h-0 flex-1 は、残りの高さを全部使い、中身が大きくても親の高さを広げない。
    // <main> の min-w-0 flex-1 は、残りの幅を使い、中身より狭くなってよい。<aside> の w-72 は幅 18rem、shrink-0 は縮めない、overflow-y-auto は、はみ出したら縦にスクロール、border-l は左の線、p-3 は四方の余白。
    return (
        <div className="flex h-screen flex-col overflow-hidden bg-stage text-fg">
            <header className="flex items-center justify-between border-b border-edge bg-panel px-4 py-2">
                <h1 className="text-sm font-semibold tracking-wide">{title}</h1>
                <div className="flex items-center gap-3">
                    {actions}
                    <p role="status" className="text-xs text-mute">
                        {status}
                    </p>
                </div>
            </header>
            <div className="flex min-h-0 flex-1">
                <main className="min-w-0 flex-1 overflow-hidden">{canvas}</main>
                <aside className="w-72 shrink-0 overflow-y-auto border-l border-edge bg-panel p-3">{history}</aside>
            </div>
        </div>
    );
}
