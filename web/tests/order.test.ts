// 部品の関数の中身の順番（フック → 計算した値 → イベントの関数 → JSX）と、`let x;` の禁止の検査のテスト。
import { describe, expect, test } from 'vitest';
import { checkComponentOrder } from '../checks/component-order.mts';
import { makeTree } from './tree.ts';

// 順番が正しい部品。ほかの見本は、この中身の一部を入れ替えて作る。
// '...\n' の \n は改行。テストで書くコードの、1行ぶんの見本。
const HOOK = '    const [state, dispatch] = useReducer(reducer, 0);\n';
const VALUE = '    const double = state * 2;\n';
const EVENT = '    const onClick = () => dispatch(double);\n';
const RETURN = '    return <button onClick={onClick}>{double}</button>;\n';

// `...lines: string[]` は、残りの引数を全部、並びとして受け取る（可変長引数）。
function component(...lines: string[]): string {
    return `export function Counter() {\n${lines.join('')}}\n`;
}

// path = '...' は、引数の既定値。
function found(source: string, path = 'web/src/components/atoms/Counter.tsx'): string[] {
    return checkComponentOrder(makeTree({ [path]: source }));
}

describe('部品の中の順番が崩れていたら赤', () => {
    test('フック → 値 → イベントの関数 → JSX の順なら通る', () => {
        expect(found(component(HOOK, VALUE, EVENT, RETURN))).toEqual([]);
    });

    test('値のあとにフックがあると赤', () => {
        const result = found(component(VALUE.replace('state * 2', '2'), HOOK, RETURN));
        expect(result).toHaveLength(1);
        expect(result[0]).toContain('フック');
    });

    test('イベントの関数のあとに値があると赤', () => {
        const result = found(component(HOOK, EVENT, VALUE, RETURN));
        expect(result).toHaveLength(1);
        expect(result[0]).toContain('計算した値');
    });

    test('function 宣言のイベントの関数のあとに値があっても赤', () => {
        const handler = '    function onClick() {\n        dispatch(1);\n    }\n';
        expect(found(component(HOOK, handler, VALUE, RETURN))).toHaveLength(1);
    });

    test('return の JSX より後ろに宣言があると赤', () => {
        const result = found(component(HOOK, RETURN, VALUE));
        expect(result).toHaveLength(1);
        expect(result[0]).toContain('return');
    });

    test('アロー関数で書いた部品も見る', () => {
        const source = `export const Counter = () => {\n${VALUE}${HOOK}${RETURN}};\n`;
        expect(found(source)).toHaveLength(1);
    });

    test('JSX を返さない関数と、小文字で始まる関数は見ない', () => {
        const plain = `export function build() {\n${VALUE}${HOOK}    return state;\n}\n`;
        expect(found(plain)).toEqual([]);
    });

    test('tests/ の中は見ない', () => {
        expect(found(component(VALUE, HOOK, RETURN), 'web/tests/violations/ok/A.tsx')).toEqual([]);
    });
});

describe('`let x;` は赤', () => {
    test('値を入れずに名前だけ先に並べる書き方を、部品の外の関数でも見つける', () => {
        const result = found(
            'export function pick() {\n    let x: number;\n    x = 1;\n    return x;\n}\n',
            'web/src/a.ts',
        );
        expect(result).toHaveLength(1);
        expect(result[0]).toContain('web/src/a.ts:2');
    });

    test('値を入れた let と、for の let は通る', () => {
        const source =
            'export function sum(xs: number[]) {\n    let s = 0;\n    for (let i = 0; i < 3; i++) s += i;\n    for (let x of xs) s += x;\n    return s;\n}\n';
        expect(found(source, 'web/src/a.ts')).toEqual([]);
    });
});
