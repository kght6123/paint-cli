// useRef は、画面に出ない値を覚える入れ物を作るフック。.current に値を入れ、書き換えても描き直しは起きない。
import { useRef } from 'react';
// KeyboardEvent と PointerEvent は、キーとポインター（マウスや指）の操作の型。<HTMLDivElement> は、その操作が起きた要素が <div> であること。
import type { KeyboardEvent, PointerEvent } from 'react';
import { keyRatio, pointerRatio } from './wipe.ts';

// 使うのは部品（WipeStage）で、名前が use で始まる関数はフック（中で useRef などを呼べる）。ratio はいまの境目、onRatio は、境目を動かしたいとき呼ぶ関数。
/** 境目のつまみの操作（ドラッグと矢印キー）。つかんだ位置のずれは、画面に出ない値なので useRef に覚える */
export function useWipeDrag(ratio: number, onRatio: (ratio: number) => void) {
    // useRef<number | undefined>(undefined) は、「数か undefined」を入れる入れ物（最初は undefined = つかんでいない）。ドラッグを始めたときの、つまみの中心とポインターのずれ（px）を覚える。画面には出さないので、useReducer ではなく useRef。
    const grab = useRef<number | undefined>(undefined);

    // 押したとき。主ボタン（button が 0。左ボタン、ペン、タッチ）でなければ、何もしない（右・中ボタンでは動かさない）。event.currentTarget は、操作を受けた要素（つまみ）。getBoundingClientRect() は、画面上の位置と大きさ（left は左端、width は幅）。ずれ = ポインターの位置 - つまみの中心。
    // setPointerCapture(id) は、ポインターがつまみの外へ出ても、動きをつまみが受け続けるようにする。
    function begin(event: PointerEvent<HTMLDivElement>) {
        // event.button は、押したボタンの番号（0 が主ボタン、1 が中、2 が右）。if (...) return; は、条件が真なら、ここで関数を終える（早期 return。useZoomGestures.ts で説明済み）。ここで返せば、stopPropagation も呼ばないので、右・中ボタンの操作は外の箱にも伝わる。
        if (event.button !== 0) return;
        // stopPropagation() は、この操作を外の箱（Stage のドラッグで移動）に伝えない。つまみをつかんだとき、絵まで動かないようにする。
        event.stopPropagation();
        const box = event.currentTarget.getBoundingClientRect();
        grab.current = event.clientX - (box.left + box.width / 2);
        event.currentTarget.setPointerCapture(event.pointerId);
    }

    // 動いたとき。parentElement は親の要素（絵の舞台）で、?. は、無ければ undefined。つかんでいない（grab.current が undefined）か、親が無ければ、何もせず return する。つかんでいれば、ずれを引いた位置を割合にして、onRatio に渡す。
    function move(event: PointerEvent<HTMLDivElement>) {
        const box = event.currentTarget.parentElement?.getBoundingClientRect();
        if (grab.current === undefined || box === undefined) return;
        onRatio(pointerRatio(event.clientX - grab.current, box.left, box.width));
    }

    // 離したとき（と、操作が取り消されたとき）。つかんでいない状態に戻す。
    function end() {
        grab.current = undefined;
    }

    // キーを押したとき。keyRatio が undefined（動かさないキー）なら何もしない。preventDefault() は、ブラウザの決まった動き（矢印でページを動かすなど）をやめさせる。
    function press(event: KeyboardEvent<HTMLDivElement>) {
        const next = keyRatio(event.key, ratio);
        if (next === undefined) return;
        event.preventDefault();
        onRatio(next);
    }

    // { onPointerDown: begin, ... } は、項目名: 値 のオブジェクト。部品は、これを <div {...drag}> のように、まとめて属性として渡す。
    return { onPointerDown: begin, onPointerMove: move, onPointerUp: end, onPointerCancel: end, onKeyDown: press };
}
