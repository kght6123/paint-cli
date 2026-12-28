import { useRef } from 'react';
import type { PointerEvent, WheelEvent } from 'react';
import { fitScale, wheelFactor } from './zoom.ts';
import type { ZoomAction } from './zoom.ts';

const BUTTON_STEP = 1.5;

/** 絵の表示領域の操作（ホイールで拡大・縮小、ドラッグで移動）と、拡大・縮小ボタンの動き。ドラッグの前回の位置は、画面に出ない値なので useRef に覚える */
export function useZoomGestures(width: number, height: number, onZoom: (action: ZoomAction) => void) {
    const view = useRef<HTMLDivElement>(null);
    const last = useRef<{ x: number; y: number } | undefined>(undefined);

    function zoomAt(factor: number, clientX: number | undefined, clientY: number | undefined) {
        const box = view.current?.getBoundingClientRect();
        if (box === undefined) return;
        const px = (clientX ?? box.left + box.width / 2) - (box.left + box.width / 2);
        const py = (clientY ?? box.top + box.height / 2) - (box.top + box.height / 2);
        onZoom({ type: 'zoomBy', factor, px, py, fit: fitScale(box.width, box.height, width, height) });
    }

    function wheel(event: WheelEvent<HTMLDivElement>) {
        zoomAt(wheelFactor(event.deltaY), event.clientX, event.clientY);
    }

    function begin(event: PointerEvent<HTMLDivElement>) {
        last.current = { x: event.clientX, y: event.clientY };
        event.currentTarget.setPointerCapture(event.pointerId);
    }

    function move(event: PointerEvent<HTMLDivElement>) {
        if (last.current === undefined) return;
        onZoom({ type: 'pan', dx: event.clientX - last.current.x, dy: event.clientY - last.current.y });
        last.current = { x: event.clientX, y: event.clientY };
    }

    function end() {
        last.current = undefined;
    }

    return {
        view,
        handlers: { onWheel: wheel, onPointerDown: begin, onPointerMove: move, onPointerUp: end, onPointerCancel: end },
        zoomIn: () => zoomAt(BUTTON_STEP, undefined, undefined),
        zoomOut: () => zoomAt(1 / BUTTON_STEP, undefined, undefined),
    };
}
