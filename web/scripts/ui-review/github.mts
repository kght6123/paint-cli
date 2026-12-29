// GitHub の REST API を呼ぶための小さな道具をまとめたファイル。
// 追加のライブラリは使わず、Node.js に最初から入っている fetch（ネットの通信をする関数）だけで書く。
// pr-ui-review スキルの github.mjs を、型を付けて .mts にしたもの。

// const は「あとで中身を入れ替えない変数」を作るキーワード。
// API の住所（ベース URL）。全ての呼び出しはこの後ろにパスを付けて送る。
const API = 'https://api.github.com';

// 承認チェックリストのコメントを見分けるための目印。HTML コメント <!-- --> は GitHub の画面には出ない。
// export を付けると、ほかのファイルから import（取り込み）して使える。
export const MARKER = '<!-- ui-review:checklist -->';

// コミットの状態表示（commit status）の名前。PR の下のチェック一覧にこの名前で出る。
export const STATUS_CONTEXT = 'UI Review';

// 使う項目だけを書いた、API の答えの型。
// type 名前 = 型 は、型に名前を付ける（実行するときは消える）。{ 項目: 型 } は、決まった項目を持つ値の形。
// string | null は「文字か null」（| は「または」）。user: {...} | null も同じで、項目が無い場合を null で表す。
export type Comment = { id: number; body: string | null; html_url: string; user: { login: string } | null };
export type Pull = { head: { sha: string }; html_url: string };
// 'a' | 'b' のように文字そのものを | でつなぐと、「この中のどれか」だけを許す型になる（ユニオン型）。
export type StatusState = 'pending' | 'success' | 'failure' | 'error';

// API が 200 番台以外を返したときのエラー。状態コードと本文を持つ。
// class は、値の入れ物と、それに付く処理をまとめる書き方。extends Error は、標準の Error の機能を引き継ぐ。
// status: number; は、項目の宣言（型だけで、値はまだ無い）。
export class ApiError extends Error {
    status: number;
    text: string;

    // constructor は、new ApiError(...) で作るときに動く処理。super(message) は、引き継ぎ元（Error）に message を渡す。this は、作っている値自身。
    constructor(message: string, status: number, text: string) {
        super(message);
        this.status = status;
        this.text = text;
    }
}

// repo() は「owner/リポジトリ名」を返す。GITHUB_REPOSITORY は Actions が自動で入れてくれる環境変数。
// (): string は、引数が無く、戻り値が文字、という型の書き方。
export function repo(): string {
    // process.env は環境変数の入れ物。process.env.名前 で値を読む。
    const name = process.env.GITHUB_REPOSITORY;
    // if (!name) は「name が空（undefined や ''）なら」。throw new Error(...) は「エラーを投げて処理を止める」。
    if (!name) throw new Error('GITHUB_REPOSITORY が設定されていません');
    return name;
}

// API を 1 回呼ぶ共通の関数。method は 'GET' や 'PUT'、path は '/repos/...' のような道、body は送る中身。
// <T> は、答えの型を呼ぶ側が決める印（ジェネリクス）。Promise<T> は「あとで T が届く約束」。
// <T = unknown> は、型の引数（ジェネリクス）。呼ぶ側が request<Comment>(...) のように決める。決めなければ unknown（何か分からない値）。body?: は、あってもなくてもよい引数。
export async function request<T = unknown>(method: string, path: string, body?: unknown): Promise<T> {
    const token = process.env.GITHUB_TOKEN;
    if (!token) throw new Error('GITHUB_TOKEN が設定されていません');
    // await fetch(...) は「通信が終わるまで待ち、応答（res）を受け取る」。
    const res = await fetch(`${API}${path}`, {
        method,
        headers: {
            Accept: 'application/vnd.github+json',
            Authorization: `Bearer ${token}`,
            'X-GitHub-Api-Version': '2022-11-28',
            'User-Agent': 'ui-review-script',
            // body があるときだけ Content-Type を足す。...（スプレッド）は、オブジェクトの中身をここに広げて混ぜる。
            ...(body ? { 'Content-Type': 'application/json' } : {}),
        },
        body: body ? JSON.stringify(body) : undefined,
    });
    if (!res.ok) {
        const text = await res.text();
        throw new ApiError(`GitHub API ${method} ${path} -> ${res.status}: ${text}`, res.status, text);
    }
    // 204 は「成功したが本文なし」。その時は null（何もない）を返す。
    if (res.status === 204) return null as T;
    // res.json() は本文を JSON として読む。as T は、「この型として扱う」という約束（実行時の確認はしない）。
    return (await res.json()) as T;
}

// PR の Artifacts タブに文書を載せる（同じ名前なら新しい版で置き換わる）。
// options: { ... } は、引数のオブジェクトの形をその場で書いた型。
export async function publishArtifact(options: {
    pr: number;
    name: string;
    type: string;
    sha: string;
    body: string;
}): Promise<unknown> {
    // { pr, name, ... } = options は、オブジェクトから、同じ名前の項目を取り出して変数にする書き方（分割代入）。
    const { pr, name, type, sha, body } = options;
    // encodeURIComponent は、空白などを URL で使える形（%20 など）に変える。
    return request('PUT', `/repos/${repo()}/pulls/${pr}/artifacts/${encodeURIComponent(name)}`, {
        type,
        commit_oid: sha,
        body,
    });
}

// PR のコメントの中から、ボットが書いたチェックリストを探す。見つからなければ null を返す。
// Promise<Comment | null> は、「あとで Comment か null が届く約束」。async の関数は、必ず Promise を返す。
export async function findChecklistComment(pr: number): Promise<Comment | null> {
    // for (let page = 1; ; page++) は、条件を書かない繰り返し。中の return で抜ける。
    for (let page = 1; ; page++) {
        // per_page=100 で 1 回に 100 件ずつ取る（ページ送り）。
        const list = await request<Comment[]>(
            'GET',
            `/repos/${repo()}/issues/${pr}/comments?per_page=100&page=${page}`,
        );
        // 配列.find(関数) は、条件に合う最初の要素を返す。user?.login の ?. は「user が無ければエラーにせず undefined」。
        const hit = list.find((c) => c.user?.login === 'github-actions[bot]' && (c.body ?? '').includes(MARKER));
        if (hit) return hit;
        // 100 件より少なければ最後のページなので、終わりにする。
        if (list.length < 100) return null;
    }
}

// コメントを新しく書くか、すでにあれば書き換える（upsert = update か insert）。
// existing は、すでに探してあるコメント（無ければ省略してよい）。
export async function upsertComment(pr: number, body: string, existing?: Comment | null): Promise<Comment> {
    // ?? は「左が null か undefined のときだけ右を使う」。渡されていなければここで探す。
    const target = existing ?? (await findChecklistComment(pr));
    if (target) {
        // PATCH は「一部を書き換える」。issues/comments/{id} はコメント 1 件の住所。
        return request<Comment>('PATCH', `/repos/${repo()}/issues/comments/${target.id}`, { body });
    }
    // POST は「新しく作る」。PR のコメントは Issue の API で書く。
    return request<Comment>('POST', `/repos/${repo()}/issues/${pr}/comments`, { body });
}

// コミットに状態（success / pending など）を付ける。targetUrl は「詳細」リンクの行き先。
// 引数を 1 行ずつ縦に並べるのは、書式（フォーマッター）が長い宣言を折り返した形。意味は同じ。targetUrl?: は、省いてよい引数。
export async function setStatus(
    sha: string,
    state: StatusState,
    description: string,
    targetUrl?: string,
): Promise<unknown> {
    return request('POST', `/repos/${repo()}/statuses/${sha}`, {
        state,
        // GitHub は description を 140 文字までしか受け付けないので、slice(0, 140) で先頭 140 文字に切る。
        description: description.slice(0, 140),
        context: STATUS_CONTEXT,
        // target_url が undefined のときは送らない（JSON.stringify は undefined のキーを省く）。
        target_url: targetUrl,
    });
}

// そのユーザーがリポジトリに持つ権限（admin / maintain / write / triage / read / none）を返す。
export async function getPermission(user: string): Promise<string> {
    // request<{ ... }> の { role_name?: string; ... } は、答えの形をその場で書いた型。role_name? は、無いこともある項目。
    const data = await request<{ role_name?: string; permission: string }>(
        'GET',
        `/repos/${repo()}/collaborators/${encodeURIComponent(user)}/permission`,
    );
    // role_name は細かい役割（maintain など）、permission は大まかな権限。role_name を優先する。
    return data.role_name ?? data.permission;
}

// PR の情報（今の head の SHA など）を取る。
export async function getPull(pr: number): Promise<Pull> {
    return request<Pull>('GET', `/repos/${repo()}/pulls/${pr}`);
}
