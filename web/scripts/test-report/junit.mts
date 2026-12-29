// テスト結果1件の形と、cargo test の文字出力・JUnit の XML を読み書きする部品。
export type Status = 'passed' | 'failed' | 'skipped';

export type TestCase = { suite: string; name: string; status: Status; seconds: number; message: string };

const ESC = String.fromCharCode(27);
const ANSI = new RegExp(`${ESC}\\[[0-9;]*m`, 'g');
const RUNNING = /^\s*Running .*\((?:.*\/)?([^/]+?)-[0-9a-f]{16}\)\s*$/;
const DOC_TESTS = /^\s*Doc-tests (\S+)/;
const RESULT = /^test (.+) \.\.\. (ok|FAILED|ignored.*)$/;
const FAILURE_HEAD = /^---- (.+) stdout ----$/;
const ATTRIBUTE = /(\w+)="([^"]*)"/g;
const TESTCASE = /<testcase\b([^>]*?)(?:\/>|>([\s\S]*?)<\/testcase>)/g;
const ENTITIES: Record<string, string> = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&quot;': '"', '&apos;': "'" };

export function stripAnsi(text: string): string {
    return text.replace(ANSI, '');
}

export function escapeXml(text: string): string {
    return text
        .replaceAll('&', '&amp;')
        .replaceAll('<', '&lt;')
        .replaceAll('>', '&gt;')
        .replaceAll('"', '&quot;')
        .replaceAll("'", '&apos;');
}

function unescapeXml(text: string): string {
    return text.replace(/&(?:amp|lt|gt|quot|apos);/g, (entity) => ENTITIES[entity] ?? entity);
}

function statusOf(word: string): Status {
    if (word === 'ok') return 'passed';
    return word === 'FAILED' ? 'failed' : 'skipped';
}

// cargo test の出力を、テスト1件ずつの並びにする。失敗の説明は、「---- 名前 stdout ----」の次の行から、次の見出しか failures: の前まで。
export function parseCargo(raw: string): TestCase[] {
    const cases: TestCase[] = [];
    const details = new Map<string, string[]>();
    let suite = 'cargo';
    let current: string[] | null = null;

    for (const line of stripAnsi(raw).split('\n')) {
        const running = RUNNING.exec(line);
        const doc = DOC_TESTS.exec(line);
        const result = RESULT.exec(line);
        const head = FAILURE_HEAD.exec(line);
        if (running) suite = running[1] ?? suite;
        if (doc) suite = `${doc[1] ?? 'cargo'} (doc)`;
        if (result)
            cases.push({ suite, name: result[1] ?? '', status: statusOf(result[2] ?? ''), seconds: 0, message: '' });
        if (head) {
            current = [];
            details.set(`${suite}\u0000${head[1] ?? ''}`, current);
        } else if (current && /^(failures:|test result:)/.test(line)) {
            current = null;
        } else if (current) {
            current.push(line);
        }
    }
    return cases.map((item) => ({
        ...item,
        message: (details.get(`${item.suite}\u0000${item.name}`) ?? []).join('\n').trim(),
    }));
}

// 組ごとに <testsuite> を作り、1件ずつ <testcase> を書く。失敗は <failure>、飛ばしは <skipped/>。
export function toJunit(cases: TestCase[]): string {
    const suites = [...new Set(cases.map((item) => item.suite))];
    const body = suites.map((suite) => {
        const items = cases.filter((item) => item.suite === suite);
        const lines = items.map((item) => {
            const open = `<testcase classname="${escapeXml(item.suite)}" name="${escapeXml(item.name)}" time="${item.seconds}">`;
            if (item.status === 'failed') return `${open}<failure message="${escapeXml(item.message)}"/></testcase>`;
            return `${open}${item.status === 'skipped' ? '<skipped/>' : ''}</testcase>`;
        });
        return `<testsuite name="${escapeXml(suite)}" tests="${items.length}">\n${lines.join('\n')}\n</testsuite>`;
    });
    return `<?xml version="1.0" encoding="UTF-8"?>\n<testsuites>\n${body.join('\n')}\n</testsuites>\n`;
}

function attributesOf(text: string): Record<string, string> {
    const found: Record<string, string> = {};
    for (const [, key, value] of text.matchAll(ATTRIBUTE)) {
        found[key ?? ''] = unescapeXml(value ?? '');
    }
    return found;
}

// JUnit の XML を読む。<failure> か <error> があれば失敗、<skipped があれば飛ばし。説明は message 属性、無ければ中の文字。
export function parseJunit(xml: string): TestCase[] {
    return [...xml.matchAll(TESTCASE)].map((match) => {
        const attributes = attributesOf(match[1] ?? '');
        const inner = match[2] ?? '';
        const failure = /<(?:failure|error)\b([^>]*?)(?:\/>|>([\s\S]*?)<\/(?:failure|error)>)/.exec(inner);
        const reason = failure ? (attributesOf(failure[1] ?? '').message ?? '') : '';
        const detail = unescapeXml((failure?.[2] ?? '').trim());
        const status: Status = failure ? 'failed' : /<skipped\b/.test(inner) ? 'skipped' : 'passed';
        return {
            suite: attributes.classname ?? '',
            name: attributes.name ?? '',
            status,
            seconds: Number(attributes.time ?? 0),
            message: [reason, detail].filter((part) => part !== '').join('\n'),
        };
    });
}
