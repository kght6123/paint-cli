// GitHub の API を呼ぶ小さな部品（scripts/ui-review/github.mts）のテスト。ネットには出ず、fetch を偽物に差し替える。
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import {
    ApiError,
    findChecklistComment,
    getPermission,
    MARKER,
    publishArtifact,
    repo,
    request,
    setStatus,
    upsertComment,
} from '../scripts/ui-review/github.mts';

// 渡した順に、返事を返す偽の fetch を入れる。body が無い返事は、本文なし。
// ...replies: { ... }[] は、残りの引数を全部、並びとして受け取る（可変長引数）。vi.fn<typeof fetch>() は、fetch と同じ型の偽の関数（呼ばれた記録を持つ）。
function replyWith(...replies: { status?: number; body?: unknown }[]) {
    const fake = vi.fn<typeof fetch>();
    replies.forEach((reply) => {
        const text = reply.body === undefined ? null : JSON.stringify(reply.body);
        fake.mockResolvedValueOnce(new Response(text, { status: reply.status ?? 200 }));
    });
    vi.stubGlobal('fetch', fake);
    return fake;
}

// n 番目の呼び出しの、URL・メソッド・本文・見出しを読み出す。
// ReturnType<typeof 関数> は、その関数が返す値の型。as Record<string, string> は、「この型として扱う」という約束。
function callAt(fake: ReturnType<typeof replyWith>, index: number) {
    const [url, init] = fake.mock.calls[index] ?? [];
    return {
        url: typeof url === 'string' ? url : '',
        method: init?.method,
        body: typeof init?.body === 'string' ? JSON.parse(init.body) : undefined,
        headers: (init?.headers ?? {}) as Record<string, string>,
    };
}

const botComment = (id: number, body: string) => ({
    id,
    body,
    html_url: `u${id}`,
    user: { login: 'github-actions[bot]' },
});

// beforeEach は各テストの前、afterEach は各テストのあとに動く。vi.stubEnv / stubGlobal は、環境変数や global の値を一時的に差し替え、unstub... で戻す。
beforeEach(() => {
    vi.stubEnv('GITHUB_REPOSITORY', 'o/r');
    vi.stubEnv('GITHUB_TOKEN', 'tok');
});

afterEach(() => {
    vi.unstubAllGlobals();
    vi.unstubAllEnvs();
});

describe('request（API を 1 回呼ぶ）', () => {
    test('GITHUB_REPOSITORY が無ければ、説明つきで止まる', () => {
        vi.stubEnv('GITHUB_REPOSITORY', '');

        expect(() => repo()).toThrow('GITHUB_REPOSITORY が設定されていません');
    });

    test('GITHUB_TOKEN が無ければ、通信する前に止まる', async () => {
        const fake = replyWith({});
        vi.stubEnv('GITHUB_TOKEN', '');

        await expect(request('GET', '/x')).rejects.toThrow('GITHUB_TOKEN が設定されていません');
        expect(fake).not.toHaveBeenCalled();
    });

    test('認証の見出しを付け、本文があるときだけ JSON として送る', async () => {
        const fake = replyWith({ body: { ok: 1 } }, { body: {} });

        await request('GET', '/a');
        await request('POST', '/b', { k: 'v' });

        expect(callAt(fake, 0).url).toBe('https://api.github.com/a');
        expect(callAt(fake, 0).headers.Authorization).toBe('Bearer tok');
        expect(callAt(fake, 0).headers['Content-Type']).toBeUndefined();
        expect(callAt(fake, 1).headers['Content-Type']).toBe('application/json');
        expect(callAt(fake, 1).body).toEqual({ k: 'v' });
    });

    test('204（本文なし）は null を返す', async () => {
        replyWith({ status: 204 });

        expect(await request('DELETE', '/x')).toBeNull();
    });

    test('失敗の応答は、状態コードと本文を持つエラーになる', async () => {
        replyWith({ status: 404, body: { message: 'Not Found' } });

        // .catch((caught: unknown) => caught) は、失敗（reject）を、そのまま値として受け取る。unknown は「何か分からない値」。as ApiError で、ApiError として読む。
        const error = await request('GET', '/x').catch((caught: unknown) => caught);

        expect(error).toBeInstanceOf(ApiError);
        expect((error as ApiError).status).toBe(404);
        expect((error as ApiError).text).toContain('Not Found');
    });
});

describe('コメント・状態・権限・Artifacts', () => {
    test('チェックリストのコメントは、ボットが書いて目印を含むものだけを、次のページまで探す', async () => {
        // Array.from({ length: 100 }, 関数) は、100 個の要素を、関数で作る。_ は、使わない引数の名前。
        const noise = Array.from({ length: 100 }, (_, index) => botComment(index, 'ほかのコメント'));
        const fake = replyWith({ body: noise }, { body: [botComment(500, `x ${MARKER}`)] });

        const found = await findChecklistComment(7);

        expect(found?.id).toBe(500);
        expect(callAt(fake, 1).url).toContain('/repos/o/r/issues/7/comments?per_page=100&page=2');
    });

    test('見つからなければ null', async () => {
        replyWith({ body: [{ ...botComment(1, MARKER), user: { login: 'someone' } }] });

        expect(await findChecklistComment(7)).toBeNull();
    });

    test('コメントは、あれば PATCH で書き換え、無ければ探して POST で作る', async () => {
        const fake = replyWith({ body: botComment(9, 'a') }, { body: [] }, { body: botComment(10, 'b') });

        await upsertComment(7, 'new', botComment(9, 'old'));
        await upsertComment(7, 'new');

        expect(callAt(fake, 0).method).toBe('PATCH');
        expect(callAt(fake, 0).url).toContain('/issues/comments/9');
        expect(callAt(fake, 2).method).toBe('POST');
        expect(callAt(fake, 2).url).toContain('/issues/7/comments');
    });

    test('状態は「UI Review」の名前で付け、説明は 140 文字までに切る', async () => {
        const fake = replyWith({ body: {} });

        await setStatus('abc', 'pending', 'あ'.repeat(200), 'http://t');

        expect(callAt(fake, 0).url).toContain('/statuses/abc');
        expect(callAt(fake, 0).body).toMatchObject({ context: 'UI Review', state: 'pending', target_url: 'http://t' });
        expect(callAt(fake, 0).body.description).toHaveLength(140);
    });

    test('権限は、細かい役割（role_name）があればそれを返す', async () => {
        replyWith({ body: { role_name: 'maintain', permission: 'write' } }, { body: { permission: 'read' } });

        expect(await getPermission('someone')).toBe('maintain');
        expect(await getPermission('someone')).toBe('read');
    });

    test('Artifact は、名前を URL に入れられる形にして PUT する', async () => {
        const fake = replyWith({ body: {} });

        await publishArtifact({ pr: 3, name: 'UI Diff', type: 'embedded_html', sha: 'abc', body: '<p>x</p>' });

        expect(callAt(fake, 0).method).toBe('PUT');
        expect(callAt(fake, 0).url).toContain('/pulls/3/artifacts/UI%20Diff');
        expect(callAt(fake, 0).body).toEqual({ type: 'embedded_html', commit_oid: 'abc', body: '<p>x</p>' });
    });
});
