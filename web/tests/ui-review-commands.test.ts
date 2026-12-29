// 画面の差分のコマンド（scripts/ui-review/commands.mts の publish と approve、args.mts の引数）のテスト。GitHub の API は、道ごとに答える偽の fetch に差し替える。
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { parseArgs } from '../scripts/ui-review/args.mts';
import { approve, publish, publishCaptured } from '../scripts/ui-review/commands.mts';
import { buildChecklist } from '../scripts/ui-review/checklist.mts';
import type { Report } from '../scripts/ui-review/report.mts';
import { validateCapture } from '../scripts/ui-review/validate.mts';
import type * as Validate from '../scripts/ui-review/validate.mts';

// 検査（validateCapture）は、ふだんは本物を使い、あるテストだけ、返す値を差し替えられるようにする（vi.fn は、呼ばれた記録と、差し替えを持つ偽の関数）。vi.mock は、ファイルの先頭に巻き上げられて動く。
vi.mock('../scripts/ui-review/validate.mts', async (importActual) => {
    const actual = await importActual<typeof Validate>();
    return { ...actual, validateCapture: vi.fn<typeof Validate.validateCapture>(actual.validateCapture) };
});

// 偽の fetch が受けた呼び出し 1 回分の記録。Record<string, unknown> は「名前: 何か」の表の型。
type Call = { method: string; path: string; body: Record<string, unknown> | undefined };

const made: string[] = [];
const calls: Call[] = [];

// 偽の fetch。「メソッド 道」が replies のどれかで始まれば、その答えを返す。答えが 'fail' のときは 500。
// vi.fn<typeof fetch>(async (input, init) => ...) は、fetch と同じ型の偽の関数（呼ばれた記録を持つ）。as Record<string, unknown> は「この型として扱う」という約束。
function fakeGitHub(replies: Record<string, unknown>): void {
    const fake = vi.fn<typeof fetch>(async (input, init) => {
        const path = (typeof input === 'string' ? input : '').replace('https://api.github.com', '');
        const method = init?.method ?? 'GET';
        const body = typeof init?.body === 'string' ? (JSON.parse(init.body) as Record<string, unknown>) : undefined;
        calls.push({ method, path, body });
        const key = Object.keys(replies).find((name) => `${method} ${path}`.startsWith(name));
        const reply = key === undefined ? {} : replies[key];
        return reply === 'fail' ? new Response('boom', { status: 500 }) : new Response(JSON.stringify(reply));
    });
    vi.stubGlobal('fetch', fake);
}

function tempDir(): string {
    const dir = mkdtempSync(join(tmpdir(), 'paint-ui-cmd-'));
    made.push(dir);
    return dir;
}

// report.json を読んで、Report として返す（テストで publish に渡す用。本番では、検査を通した値を渡す）。
function loadReport(path: string): Report {
    return JSON.parse(readFileSync(path, 'utf8')) as Report;
}

// 変わった画面が 1 つの、画像の無い撮影結果を、report.json として書く。
function writeReport(dir: string): string {
    const report: Report = {
        baseSha: 'b',
        headSha: 'h',
        errors: [],
        stories: [
            {
                id: 'a--one',
                title: 'A',
                name: 'One',
                status: 'added',
                headHash: 'h1',
                diffPixels: null,
                diffRatio: null,
                unstable: false,
            },
        ],
    };
    const path = join(dir, 'report.json');
    writeFileSync(path, JSON.stringify(report));
    return path;
}

// issue_comment のイベント（GITHUB_EVENT_PATH のファイル）を書き、環境変数で指す。
function writeEvent(dir: string, event: unknown): void {
    const path = join(dir, 'event.json');
    writeFileSync(path, JSON.stringify(event));
    vi.stubEnv('GITHUB_EVENT_PATH', path);
}

const botComment = (body: string) => ({
    issue: { number: 7, pull_request: {} },
    comment: { body, user: { login: 'github-actions[bot]' } },
    sender: { login: 'alice' },
});

beforeEach(() => {
    vi.stubEnv('GITHUB_REPOSITORY', 'o/r');
    vi.stubEnv('GITHUB_TOKEN', 'tok');
    vi.spyOn(process.stdout, 'write').mockReturnValue(true);
});

afterEach(() => {
    calls.length = 0;
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    vi.unstubAllEnvs();
    made.splice(0).forEach((dir) => rmSync(dir, { force: true, recursive: true }));
});

describe('publish（撮影のあとの、コメント・HTML・Artifact・状態）', () => {
    const replies = {
        'GET /repos/o/r/issues/7/comments': [],
        'POST /repos/o/r/issues/7/comments': { id: 1, html_url: 'http://c' },
    };

    test('コメントを作り、HTML を書き、Artifact を載せ、承認待ちの状態を付ける', async () => {
        fakeGitHub(replies);
        const dir = tempDir();

        const path = writeReport(dir);

        await publish(loadReport(path), { report: path, pr: '7', head: 'abc', html: join(dir, 'out.html') });

        expect(calls.map((call) => `${call.method} ${call.path.split('?')[0]}`)).toEqual([
            'GET /repos/o/r/issues/7/comments',
            'GET /repos/o/r/issues/7/comments',
            'POST /repos/o/r/issues/7/comments',
            'PUT /repos/o/r/pulls/7/artifacts/UI%20Diff',
            'POST /repos/o/r/statuses/abc',
        ]);
        expect(readFileSync(join(dir, 'out.html'), 'utf8')).toContain('<title>UI Diff #7</title>');
        expect(calls[4]?.body).toMatchObject({ state: 'pending', description: '0/1 画面を承認済み' });
    });

    test('Artifact を載せられなくても、落とさず、サマリに書いて、状態は付ける', async () => {
        fakeGitHub({ ...replies, 'PUT /repos/o/r/pulls/7/artifacts': 'fail' });
        const dir = tempDir();
        const summary = join(dir, 'summary.md');
        vi.stubEnv('GITHUB_STEP_SUMMARY', summary);

        const path = writeReport(dir);

        await publish(loadReport(path), { report: path, pr: '7', head: 'abc' });

        expect(readFileSync(summary, 'utf8')).toContain('UI Diff の Artifact を公開できませんでした');
        // calls.at(-1) は、並びの最後の要素。
        expect(calls.at(-1)?.path).toBe('/repos/o/r/statuses/abc');
    });
});

describe('approve（チェックが変わったときの状態の付け直し）', () => {
    const body = buildChecklist({
        stories: [{ id: 'a', title: 'A', name: 'N', status: 'added', headHash: 'h1' }],
        headSha: 'abc',
        previousBody: '',
    }).replaceAll('- [ ]', '- [x]');

    // test.each([[名前, 値], ...]) は、組ごとにテストを作る。%s に名前が入る。_name は使わない引数。
    test.each([
        ['PR のコメントではない', { ...botComment(body), issue: { number: 7 } }],
        ['ボットのコメントではない', { ...botComment(body), comment: { body, user: { login: 'bob' } } }],
        ['チェックリストのコメントではない', botComment('ただの文')],
    ])('%s ときは、何も呼ばない', async (_name, event) => {
        fakeGitHub({});
        writeEvent(tempDir(), event);

        await approve();

        expect(calls).toEqual([]);
    });

    test('書き込みの権限が無い人のチェックは、承認として扱わない', async () => {
        fakeGitHub({ 'GET /repos/o/r/collaborators/alice/permission': { role_name: 'read', permission: 'read' } });
        writeEvent(tempDir(), botComment(body));

        await approve();

        expect(calls).toHaveLength(1);
    });

    test('コメントの head が PR の今の head と違えば、状態を変えない', async () => {
        fakeGitHub({
            'GET /repos/o/r/collaborators/alice/permission': { role_name: 'write' },
            'GET /repos/o/r/pulls/7': { head: { sha: 'newer' }, html_url: 'http://p' },
        });
        writeEvent(tempDir(), botComment(body));

        await approve();

        expect(calls.some((call) => call.path.includes('/statuses/'))).toBe(false);
    });

    test('権限があり head も合っていて、全部チェックされていれば、状態を成功にする', async () => {
        fakeGitHub({
            'GET /repos/o/r/collaborators/alice/permission': { role_name: 'maintain' },
            'GET /repos/o/r/pulls/7': { head: { sha: 'abc' }, html_url: 'http://p' },
        });
        writeEvent(tempDir(), botComment(body));

        await approve();

        expect(calls.at(-1)?.path).toBe('/repos/o/r/statuses/abc');
        expect(calls.at(-1)?.body).toMatchObject({ state: 'success', target_url: 'http://p/artifacts' });
    });
});

const HEAD = 'a'.repeat(40);
const REPLIES = {
    'GET /repos/o/r/pulls/7': { head: { sha: HEAD }, html_url: 'http://p' },
    'GET /repos/o/r/issues/7/comments': [],
    'POST /repos/o/r/issues/7/comments': { id: 1, html_url: 'http://c' },
};

// 検査に通る、画像の無い撮影結果を書く。status で、見本の状態を替えられる（不正な値を入れる試験用）。
function writeValid(dir: string, status = 'added'): string {
    const stories = [
        {
            id: 'a--one',
            title: 'A',
            name: 'One',
            status,
            headHash: 'b'.repeat(64),
            diffPixels: null,
            diffRatio: null,
            unstable: false,
        },
    ];
    const path = join(dir, 'report.json');
    writeFileSync(path, JSON.stringify({ baseSha: 'abc1234', headSha: 'def5678', stories, errors: [] }));
    return path;
}

describe('publishCaptured（検査・古い実行の確認つきの公開）', () => {
    test('検査に通り、head も最新なら、公開して承認待ちの状態を付ける', async () => {
        fakeGitHub(REPLIES);

        await publishCaptured({ report: writeValid(tempDir()), pr: '7', head: HEAD });

        expect(calls.some((call) => call.method === 'POST' && call.path === `/repos/o/r/statuses/${HEAD}`)).toBe(true);
        expect(calls.find((call) => call.path.includes('/statuses/'))?.body).toMatchObject({ state: 'pending' });
    });

    test('head が PR の今の head と違う（古い実行）なら、何も書かない', async () => {
        fakeGitHub({ ...REPLIES, 'GET /repos/o/r/pulls/7': { head: { sha: 'f'.repeat(40) }, html_url: 'http://p' } });

        await publishCaptured({ report: writeValid(tempDir()), pr: '7', head: HEAD });

        expect(calls.map((call) => call.method)).toEqual(['GET']);
    });
});

describe('publishCaptured（検査に通らない・形が不正なとき）', () => {
    test('撮影結果が検査に通らなければ、状態を失敗にして、公開せずに止まる', async () => {
        fakeGitHub(REPLIES);

        await expect(publishCaptured({ report: writeValid(tempDir(), 'weird'), pr: '7', head: HEAD })).rejects.toThrow(
            '検査',
        );

        const statuses = calls.filter((call) => call.path.includes('/statuses/'));
        expect(statuses).toHaveLength(1);
        expect(statuses[0]?.body).toMatchObject({ state: 'failure' });
        expect(calls.some((call) => call.path.includes('/comments') && call.method === 'POST')).toBe(false);
    });

    test('PR の番号・SHA の形が不正なら、API を 1 つも呼ばずに止まる', async () => {
        fakeGitHub(REPLIES);

        await expect(publishCaptured({ report: writeValid(tempDir()), pr: '7; x', head: HEAD })).rejects.toThrow('PR');

        expect(calls).toEqual([]);
    });
});

describe('publishCaptured（検査を通した値だけを公開に渡す）', () => {
    test('report.json の中身ではなく、検査が返した値が、コメントと HTML に出る', async () => {
        fakeGitHub(REPLIES);
        const dir = tempDir();
        const path = writeValid(dir);
        const raw = loadReport(path);
        const [first] = raw.stories;
        if (!first) throw new Error('見本がありません');
        // ファイルには title「RAW」。検査が返す値は title「CLEAN」（検査が捨てた・直した値、の見立て）。
        writeFileSync(path, JSON.stringify({ ...raw, stories: [{ ...first, title: 'RAW' }] }));
        vi.mocked(validateCapture).mockResolvedValueOnce({ ...raw, stories: [{ ...first, title: 'CLEAN' }] });

        await publishCaptured({ report: path, pr: '7', head: HEAD, html: join(dir, 'out.html') });

        const comment = calls.find((call) => call.method === 'POST' && call.path.endsWith('/issues/7/comments'));
        expect(String(comment?.body?.body)).toContain('CLEAN');
        expect(String(comment?.body?.body)).not.toContain('RAW');
        expect(readFileSync(join(dir, 'out.html'), 'utf8')).toContain('CLEAN');
        expect(readFileSync(join(dir, 'out.html'), 'utf8')).not.toContain('RAW');
    });
});

describe('コマンドの引数', () => {
    test('--名前 値 の組を、表にする', () => {
        expect(parseArgs(['--report', 'a.json', '--pr', '3'])).toEqual({ report: 'a.json', pr: '3' });
    });

    test('-- で始まらないものは読み飛ばす', () => {
        expect(parseArgs(['x', '--pr', '3'])).toEqual({ pr: '3' });
    });
});
