// ../hooks/viewer.ts の 型 CheckpointInfo を読む。../ は 1 つ上のフォルダ。見本の履歴の型に使う。
import type { CheckpointInfo } from '../hooks/viewer.ts';

/** ストーリーとテスト用の見本。縦に色が移るグラデーションの絵（SVG の data URL）。実在の絵は使わない */
// 色の名前（'#3b6fd8' のような文字）を 2 つ受け取り、SVG の画像を data URL（画像そのものを文字にした道）にして返す。ストーリーとテスト用で、本物の API は呼ばない。
export function sampleImage(top: string, bottom: string): string {
    // [ ... ].join('') は、文字の配列を、区切りなしで 1 つの文字につなぐ。SVG は、図形を書く XML。linearGradient は、色が移る面（x1,y1 から x2,y2 の向き。0→1 で上から下）。stop は、その位置の色。rect は四角で、fill="url(#g)" でグラデーションを塗る。
    const svg = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="320" height="200">',
        `<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${top}"/>`,
        `<stop offset="1" stop-color="${bottom}"/></linearGradient></defs>`,
        '<rect width="320" height="200" fill="url(#g)"/></svg>',
    ].join('');

    // encodeURIComponent は、記号を %XX の形にして、URL に入れても壊れない文字にする。data:image/svg+xml,... が、画像の data URL。
    return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** 見本の履歴（古い順）。2 つめは、1 つめに戻したもの */
// 見本の履歴（古い順）。2 つめの型 readonly CheckpointInfo[] は、CheckpointInfo の配列。3 つめは、name が空で、cp-0001 に戻して作ったもの（restored_from に元の id）。
export const SAMPLE_CHECKPOINTS: readonly CheckpointInfo[] = [
    { id: 'cp-0001', name: '下描き', seq: 1, project_revision: 2, restored_from: null, width: 320, height: 200 },
    { id: 'cp-0002', name: '色を足した', seq: 2, project_revision: 5, restored_from: null, width: 320, height: 200 },
    { id: 'cp-0003', name: '', seq: 3, project_revision: 8, restored_from: 'cp-0001', width: 320, height: 200 },
];
