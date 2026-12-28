import { useRef } from 'react';
import type { KeyboardEvent, PointerEvent } from 'react';
import { keyRatio, pointerRatio } from './wipe.ts';

/** 境目のつまみの操作（ドラッグと矢印キー）。つかんだ位置のずれは、画面に出ない値なので useRef に覚える */
export function useWipeDrag(ratio: number, onRatio: (ratio: number) => void) {
    const grab = useRef<number | undefined>(undefined);

    function begin(event: PointerEvent<HTMLDivElement>) {
        const box = event.currentTarget.getBoundingClientRect();
        grab.current = event.clientX - (box.left + box.width / 2);
        event.currentTarget.setPointerCapture(event.pointerId);
    }

    function move(event: PointerEvent<HTMLDivElement>) {
        const box = event.currentTarget.parentElement?.getBoundingClientRect();
        if (grab.current === undefined || box === undefined) return;
        onRatio(pointerRatio(event.clientX - grab.current, box.left, box.width));
    }

    function end() {
        grab.current = undefined;
    }

    function press(event: KeyboardEvent<HTMLDivElement>) {
        const next = keyRatio(event.key, ratio);
        if (next === undefined) return;
        event.preventDefault();
        onRatio(next);
    }

    return { onPointerDown: begin, onPointerMove: move, onPointerUp: end, onPointerCancel: end, onKeyDown: press };
}
