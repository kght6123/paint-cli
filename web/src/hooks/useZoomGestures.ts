import { useReducer, useRef } from 'react';
// WheelEvent は、ホイールの操作の型。PointerEvent と同じく、<HTMLDivElement> は、操作が起きた要素の型。
import type { PointerEvent, WheelEvent } from 'react';
import { fitScale, wheelFactor } from './zoom.ts';
import type { ZoomAction } from './zoom.ts';

// 拡大ボタン 1 回の倍率（1.5 倍）。縮小は、その逆数。
const BUTTON_STEP = 1.5;

/** 絵の表示領域の操作（ホイールで拡大・縮小、ドラッグで移動）と、拡大・縮小ボタンの動き。ドラッグの前回の位置は、画面に出ない値なので useRef に覚える */
// view は、表示領域の <div> に渡す ref の関数（ref callback）。描かれたとき node（要素）を受け取り、返す関数は、外れるとき呼ばれる。element は、その要素を覚える入れ物（useRef。画面に出ない）。
// fit は、画面に合わせたときの倍率。ResizeObserver は、要素の大きさが変わるたびに知らせる。測った値は、画面に出る（画素が見える表示にするか決める）ので useReducer で持つ。useReducer((_: number, next: number) => next, 1) は、操作で受けた値をそのまま次の状態にする reducer（最初は 1）。同じ値なら描き直さない。
// last は、ドラッグの前回のポインター位置（undefined は、つかんでいない）。width と height は絵の大きさ、onZoom は、拡大の操作を渡す関数。
export function useZoomGestures(width: number, height: number, onZoom: (action: ZoomAction) => void) {
    const element = useRef<HTMLDivElement | null>(null);
    const last = useRef<{ x: number; y: number } | undefined>(undefined);
    const [fit, measure] = useReducer((_: number, next: number) => next, 1);

    // view は、描くたびに新しい関数になるように見えるが、React Compiler（vite の設定で有効）が、使っている値（width と height）が変わったときだけ作り直すよう、覚えてくれる。useCallback は使えない。作り直すと、ref が付け直され、ResizeObserver が毎回作り直されるので、Stage.stories.tsx の Observer で、描き直しても 1 回しか作られないことを確かめている。
    function view(node: HTMLDivElement | null) {
        element.current = node;
        if (node === null) return undefined;
        const observer = new ResizeObserver(() =>
            measure(fitScale(node.clientWidth, node.clientHeight, width, height)),
        );
        observer.observe(node);

        return () => observer.disconnect();
    }

    // factor 倍にする操作を送る。位置が無ければ（ボタン）、表示領域の真ん中を中心にする（a ?? b は、a が無ければ b）。getBoundingClientRect() は、画面上の位置と大きさ。px と py は、真ん中から見たポインターの位置。
    function zoomAt(factor: number, clientX: number | undefined, clientY: number | undefined) {
        const box = element.current?.getBoundingClientRect();
        if (box === undefined) return;
        const px = (clientX ?? box.left + box.width / 2) - (box.left + box.width / 2);
        const py = (clientY ?? box.top + box.height / 2) - (box.top + box.height / 2);
        onZoom({ type: 'zoomBy', factor, px, py, fit: fitScale(box.width, box.height, width, height) });
    }

    // ホイールを回したとき。ポインターの位置を中心に、回した量（deltaMode が行やページのときは、画素に換算して）に応じて拡大・縮小する。
    // React の onWheel は passive（preventDefault を呼べない）ので、ページのスクロールは止められない。代わりに、外側（ViewerLayout）を画面いっぱいで、スクロールしない配置（overflow-hidden）にして、ホイールでページが動かないようにしている。
    function wheel(event: WheelEvent<HTMLDivElement>) {
        zoomAt(wheelFactor(event.deltaY, event.deltaMode), event.clientX, event.clientY);
    }

    // 押したとき。主ボタン（button が 0。左ボタン、ペン、タッチ）でなければ、何もしない（右・中ボタンでは動かさない）。event.button は、押したボタンの番号（0 が主ボタン、1 が中、2 が右）、!== は「等しくない」、if (...) return; は、条件が真なら、ここで関数を終える（早期 return）。位置を覚えて、ポインターが外へ出ても動きを受け続ける（setPointerCapture）。
    function begin(event: PointerEvent<HTMLDivElement>) {
        if (event.button !== 0) return;
        last.current = { x: event.clientX, y: event.clientY };
        event.currentTarget.setPointerCapture(event.pointerId);
    }

    // 動いたとき。つかんでいれば（last.current が undefined でなければ）、前回からの差（dx, dy）を、移動の操作として送り、位置を覚え直す。
    function move(event: PointerEvent<HTMLDivElement>) {
        if (last.current === undefined) return;
        onZoom({ type: 'pan', dx: event.clientX - last.current.x, dy: event.clientY - last.current.y });
        last.current = { x: event.clientX, y: event.clientY };
    }

    // 離したとき（と、取り消されたとき）。つかんでいない状態に戻す。
    function end() {
        last.current = undefined;
    }

    // 部品が使うものをまとめて返す。handlers は、{...gestures.handlers} で属性として渡す。zoomIn と zoomOut は、ボタンに渡す関数（() => ... は、その場で書いた関数）。
    return {
        view,
        fit,
        handlers: { onWheel: wheel, onPointerDown: begin, onPointerMove: move, onPointerUp: end, onPointerCancel: end },
        zoomIn: () => zoomAt(BUTTON_STEP, undefined, undefined),
        zoomOut: () => zoomAt(1 / BUTTON_STEP, undefined, undefined),
    };
}
