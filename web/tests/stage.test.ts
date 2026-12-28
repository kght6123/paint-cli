import { describe, expect, test } from 'vitest';
import { fitStyle } from '../src/hooks/stage.ts';

// toEqual で、style の項目（aspectRatio と width）の文字が、そのとおりか確かめる。
describe('fitStyle（絵の縦横比を保って、舞台に収める大きさ）', () => {
    test('縦横比と、舞台の幅・高さに収まる幅を返す', () => {
        expect(fitStyle(320, 200)).toEqual({ aspectRatio: '320 / 200', width: 'min(100cqw, 1.600000 * 100cqh)' });
    });
});
