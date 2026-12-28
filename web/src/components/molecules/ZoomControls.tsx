// Button は atom（Button.tsx）。molecules は、下の段の atoms を読める。
import { Button } from '../atoms/Button.tsx';

// label は、いまの倍率の文字。onZoomIn・onZoomOut・onActual・onFit は、押したとき呼ぶ関数（() => void は、引数なしで何も返さない関数の型）。
type Props = { label: string; onZoomIn: () => void; onZoomOut: () => void; onActual: () => void; onFit: () => void };

/** 拡大率の操作。縮小・拡大・等倍・画面に合わせるのボタンと、いまの倍率 */
// aria-label は、読み上げソフトとテストが使うボタンの名前（見た目の文字が記号の ＋ と － のため）。onClick は、押したとき。
// Tailwind: flex は横並び、items-center は縦の中央、gap-1 は子の隙間、rounded は角丸、border と border-edge は枠、bg-panel/90 は面の色を 90% の濃さで、p-1 は余白、px-2 は左右の余白、text-xs は小さい文字、text-mute は控えめな色。
export function ZoomControls({ label, onZoomIn, onZoomOut, onActual, onFit }: Props) {
    return (
        <div className="flex items-center gap-1 rounded border border-edge bg-panel/90 p-1">
            <Button aria-label="縮小" onClick={onZoomOut}>
                －
            </Button>
            <Button aria-label="拡大" onClick={onZoomIn}>
                ＋
            </Button>
            <Button onClick={onActual}>等倍</Button>
            <Button onClick={onFit}>画面に合わせる</Button>
            <p className="px-2 text-xs text-mute">{label}</p>
        </div>
    );
}
