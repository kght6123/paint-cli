// Storybook のビルドの index.json を読んで、見本（story）の一覧を作る部品。
// pr-ui-review スキルの capture.mjs の loadStories を、型を付けて .mts にしたもの。

import { readFile } from 'node:fs/promises';
import { join } from 'node:path';

// index.json の見本 1 件のうち、使う項目だけ。type は story（見本）か docs（説明のページ）など。
// type 名前 = 型 は、型に名前を付ける。{ 項目: 型 } は、決まった項目を持つ値の形。
export type StoryMeta = { id: string; type: string; title: string; name: string };

// index.json を読み、type が 'story' の見本だけを id → 見本 の Map（辞書）にして返す。
// Map<string, StoryMeta> は、「文字 → StoryMeta」の辞書の型。
export async function loadStories(dir: string): Promise<Map<string, StoryMeta>> {
    try {
        // as { entries?: ... } は、JSON を読んだ結果を「この形として扱う」という約束（実行時には確かめない）。entries? は、あってもなくてもよい項目。
        const json = JSON.parse(await readFile(join(dir, 'index.json'), 'utf8')) as {
            entries?: Record<string, StoryMeta>;
        };
        // Object.values は、オブジェクトの値だけを配列にする。
        // new Map(配列) は [キー, 値] の組の配列から辞書を作る。
        return new Map(
            Object.values(json.entries ?? {})
                .filter((e) => e.type === 'story')
                // (e): [string, StoryMeta] => は、戻り値の型を「文字と StoryMeta の組（タプル）」と書いた形。new Map に渡す組の型を決めるため。
                .map((e): [string, StoryMeta] => [e.id, e]),
        );
    } catch {
        // base のビルドが失敗したときなど。空の辞書を返し、全部「追加」扱いにする。
        return new Map();
    }
}
