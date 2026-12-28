// pages は、API を呼んでよい唯一の段（atoms〜templates は fetch も API のファイルの読み込みも禁止）。parseProject は、答えの形を確かめる関数（hooks/viewer.ts）。
// parseDiff は、API の答えの形を確かめる関数（hooks/diff.ts）。DiffInfo は、その型。
import { parseDiff } from '../hooks/diff.ts';
import type { DiffInfo } from '../hooks/diff.ts';
import { httpError } from '../hooks/diffLoader.ts';
import { parseProject } from '../hooks/viewer.ts';
import type { ProjectInfo } from '../hooks/viewer.ts';

// async function は、中で await が使える関数で、戻り値は Promise（あとで届く値）。Promise<ProjectInfo> は、あとで ProjectInfo が届く約束。
/** GET /api/project を読む。失敗や形の違いは、メッセージつきの例外にする（ローダーが error の結果にする） */
export async function fetchProject(): Promise<ProjectInfo> {
    // fetch(道) は、ブラウザの通信。await は、答えが届くまで待つ。同じ道（/api/project）への通信なので、paint serve の画面から外のサイトには出ない。
    const response = await fetch('/api/project');
    // response.ok は、状態が 200 台か。! は「でない」。throw new Error(...) は、エラーを投げて、この関数を終える（呼ぶ側のローダーが、error の結果にする）。`...${response.status}...` は、状態の番号を埋め込んだテンプレート文字列。
    if (!response.ok) throw new Error(`プロジェクトを読み込めませんでした（${response.status}）`);
    // response.json() は、答えの本文を JSON として読む（これも Promise なので await）。形が合わなければ undefined になる。
    const project = parseProject(await response.json());
    if (project === undefined) throw new Error('プロジェクトの形が想定と違います');

    return project;
}

// fetch(`...${式}...`) は、テンプレート文字列で道を作る。encodeURIComponent は、記号を %XX にして、URL に入れても壊れない文字にする。ほかは fetchProject と同じ形（response.ok、throw new Error、await response.json()）。
/** GET /api/diff?from=&to= を読む。2 つのチェックポイントを比べた結果（変更範囲 bbox など）。失敗や形の違いは、メッセージつきの例外にする */
export async function fetchDiff(from: string, to: string): Promise<DiffInfo> {
    const response = await fetch(`/api/diff?from=${encodeURIComponent(from)}&to=${encodeURIComponent(to)}`);
    if (!response.ok) throw httpError(`変更範囲を読み込めませんでした（${response.status}）`, response.status);
    const diff = parseDiff(await response.json());
    if (diff === undefined) throw httpError('変更範囲の形が想定と違います', response.status);

    return diff;
}
