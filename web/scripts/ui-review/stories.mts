// Storybook のビルドの index.json を読んで、見本（story）の一覧を作る部品。
// pr-ui-review スキルの capture.mjs の loadStories を、型を付けて .mts にしたもの。

import { readFile } from 'node:fs/promises';
import { join } from 'node:path';

// index.json の見本 1 件のうち、使う項目だけ。type は story（見本）か docs（説明のページ）など。
export type StoryMeta = { id: string; type: string; title: string; name: string };

// index.json を読み、type が 'story' の見本だけを id → 見本 の Map（辞書）にして返す。
export async function loadStories(dir: string): Promise<Map<string, StoryMeta>> {
    try {
        const json = JSON.parse(await readFile(join(dir, 'index.json'), 'utf8')) as {
            entries?: Record<string, StoryMeta>;
        };
        // Object.values は、オブジェクトの値だけを配列にする。
        // new Map(配列) は [キー, 値] の組の配列から辞書を作る。
        return new Map(
            Object.values(json.entries ?? {})
                .filter((e) => e.type === 'story')
                .map((e): [string, StoryMeta] => [e.id, e]),
        );
    } catch {
        // base のビルドが失敗したときなど。空の辞書を返し、全部「追加」扱いにする。
        return new Map();
    }
}
