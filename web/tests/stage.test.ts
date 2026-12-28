import { describe, expect, test } from 'vitest';
import { fitStyle, stageStyle } from '../src/hooks/stage.ts';
import { FIT } from '../src/hooks/zoom.ts';

// toEqual で、style の項目（aspectRatio と width）の文字が、そのとおりか確かめる。
describe('fitStyle（絵の縦横比を保って、舞台に収める大きさ）', () => {
    test('縦横比と、舞台の幅・高さに収まる幅を返す', () => {
        expect(fitStyle(320, 200)).toEqual({ aspectRatio: '320 / 200', width: 'min(100cqw, 1.600000 * 100cqh)' });
    });
});

// FIT は、画面に合わせた状態（zoom.ts）。拡大しているときは、width と height が数（px）で、transform が文字。
describe('stageStyle（拡大に合わせた舞台の大きさと位置）', () => {
    test('画面に合わせた状態は、fitStyle と同じ', () => {
        expect(stageStyle(320, 200, FIT)).toEqual(fitStyle(320, 200));
    });

    test('拡大しているときは、絵の大きさ × 倍率で、移動した分だけずらす', () => {
        expect(stageStyle(320, 200, { fit: false, scale: 2, x: 10, y: -5 })).toEqual({
            width: 640,
            height: 400,
            transform: 'translate(calc(-50% + 10px), calc(-50% + -5px))',
        });
    });
});
