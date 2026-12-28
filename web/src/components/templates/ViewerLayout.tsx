import type { ReactNode } from 'react';

type Props = { title: string; status: string; canvas: ReactNode; history: ReactNode };

/** 閲覧画面の配置。上に題と接続の様子、左に絵（主役）、右に履歴 */
export function ViewerLayout({ title, status, canvas, history }: Props) {
    return (
        <div className="flex h-screen flex-col bg-stage text-fg">
            <header className="flex items-center justify-between border-b border-edge bg-panel px-4 py-2">
                <h1 className="text-sm font-semibold tracking-wide">{title}</h1>
                <p role="status" className="text-xs text-mute">
                    {status}
                </p>
            </header>
            <div className="flex min-h-0 flex-1">
                <main className="min-w-0 flex-1">{canvas}</main>
                <aside className="w-72 shrink-0 overflow-y-auto border-l border-edge bg-panel p-3">{history}</aside>
            </div>
        </div>
    );
}
