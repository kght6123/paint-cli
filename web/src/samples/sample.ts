import type { CheckpointInfo } from '../hooks/viewer.ts';

/** ストーリーとテスト用の見本。縦に色が移るグラデーションの絵（SVG の data URL）。実在の絵は使わない */
export function sampleImage(top: string, bottom: string): string {
    const svg = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="320" height="200">',
        `<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${top}"/>`,
        `<stop offset="1" stop-color="${bottom}"/></linearGradient></defs>`,
        '<rect width="320" height="200" fill="url(#g)"/></svg>',
    ].join('');

    return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** 見本の履歴（古い順）。2 つめは、1 つめに戻したもの */
export const SAMPLE_CHECKPOINTS: readonly CheckpointInfo[] = [
    { id: 'cp-0001', name: '下描き', seq: 1, project_revision: 2, restored_from: null, width: 320, height: 200 },
    { id: 'cp-0002', name: '色を足した', seq: 2, project_revision: 5, restored_from: null, width: 320, height: 200 },
    { id: 'cp-0003', name: '', seq: 3, project_revision: 8, restored_from: 'cp-0001', width: 320, height: 200 },
];
