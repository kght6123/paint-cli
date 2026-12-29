// 撮影結果（成果物のフォルダ）を、公開する前に検査する部品。
// 成果物は、PR のコードが動いた撮影のジョブが作る。つまり「信用できないデータ」なので、書き込みの権限を持つ公開のジョブは、中身を読む前に、形・大きさ・id・画像の場所を確かめる。
// 検査に通ったものだけを渡し、通らなければ理由つきの例外で止める。

import { lstat, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import type { CaptureError } from './checklist.mts';
import type { Report, ReportStory } from './report.mts';

// 大きさの上限。reportBytes は report.json、stories は見本の数、imageBytes は画像 1 枚、totalBytes は画像の合計（バイト）。
export type Limits = { reportBytes: number; stories: number; imageBytes: number; totalBytes: number };

// 既定の上限。5 MiB・2000 件・8 MiB・40 MiB（1 MiB は 1024 × 1024 バイト）。
const DEFAULT_LIMITS: Limits = {
    reportBytes: 5 * 1024 * 1024,
    stories: 2000,
    imageBytes: 8 * 1024 * 1024,
    totalBytes: 40 * 1024 * 1024,
};

// 文字の長さの上限（title・name は 300 文字、エラーの message は 500 文字）。
const TEXT_MAX = 300;
const MESSAGE_MAX = 500;
// 見本の id。英数字で始まり、英数字・_ . - だけの 200 文字まで（Storybook の id の形。空白・< > / % などを含まないので、HTML のコメントやファイルの名前に入れても崩れない）。
const ID_RE = /^[A-Za-z0-9][A-Za-z0-9_.-]{0,199}$/;
// 画像の指紋は sha256 の 16 進 64 文字。SHA は、コミットの SHA の短い形（7〜40 文字）か null。
const HASH_RE = /^[0-9a-f]{64}$/;
const SHA_RE = /^[0-9a-f]{7,40}$/;
// 画像の場所。images/ の直下の「id.種類.jpg」だけ（途中に / や .. を許さない）。
const IMAGE_RE = /^images\/([A-Za-z0-9][A-Za-z0-9_.-]{0,199})\.(base|head|diff)\.jpg$/;
// 状態の 4 つ。
const STATUSES: readonly string[] = ['changed', 'added', 'removed', 'unchanged'];

// 例外を投げる小さな関数。戻り値の never は「戻ってこない（必ず例外になる）」という型。
function fail(message: string): never {
    throw new Error(`撮影結果を検査できません: ${message}`);
}

// 値が「名前: 値」の表（オブジェクト）か。x is Record<...> は、true のとき、その型として扱ってよいという約束（型ガード）。
function isRecord(x: unknown): x is Record<string, unknown> {
    return typeof x === 'object' && x !== null && !Array.isArray(x);
}

// 文字の項目を取り出す。文字でない・長すぎるときは止まる。
function text(value: unknown, label: string, max: number): string {
    if (typeof value !== 'string' || value.length > max) return fail(`${label} は ${max} 文字までの文字です`);
    return value;
}

// 数の項目を取り出す。null を許すとき（nullable）は null も返す。min 以上 max 以下の数だけ通す。
function number(value: unknown, label: string, max: number, nullable: boolean): number | null {
    if (nullable && value === null) return null;
    if (typeof value !== 'number' || !Number.isFinite(value) || value < 0 || value > max) {
        return fail(`${label} は 0 以上 ${max} 以下の数です`);
    }
    return value;
}

// 画像の場所（report.json の中の文字）を検査し、あれば、ファイルの大きさ（バイト）を返す。無い項目（undefined）は 0。
async function checkImage(dir: string, value: unknown, kind: string, id: string, limits: Limits): Promise<number> {
    if (value === undefined) return 0;
    // 文字でなければ空の文字として扱い、場所の形の検査で落とす。
    const rel = typeof value === 'string' ? value : '';
    const found = IMAGE_RE.exec(rel);
    // 場所の形が合い、種類（base・head・diff）が項目の名前と合い、名前の id が、この見本の id と同じであること（ほかの見本の画像を借りさせない）。
    if (!found || found[2] !== kind || found[1] !== id) return fail(`見本 ${id} の画像の場所が不正です`);
    // images/ のフォルダ自体が、リンクや、ふつうのフォルダでないものなら止める（リンクだと、中のファイルの検査が、外のファイルに届いてしまう）。
    const folder = await lstat(join(dir, 'images')).catch(() => null);
    if (!folder?.isDirectory()) return fail(`見本 ${id} の画像の images/ がふつうのフォルダではありません`);
    // lstat は、シンボリックリンクをたどらずに調べる。リンクや、ふつうのファイルでないものは、止める。
    const info = await lstat(join(dir, rel)).catch(() => null);
    if (!info) return fail(`見本 ${id} の画像が見つかりません`);
    if (!info.isFile()) return fail(`見本 ${id} の画像がふつうのファイルではありません`);
    if (info.size > limits.imageBytes) return fail(`見本 ${id} の画像が大きすぎます`);
    // JPEG の先頭 3 バイトは FF D8 FF。
    const head = (await readFile(join(dir, rel))).subarray(0, 3);
    if (!head.equals(Buffer.from([0xff, 0xd8, 0xff]))) return fail(`見本 ${id} の画像が JPEG ではありません`);
    return info.size;
}

// 見本 1 件を検査して、知っている項目だけを写した新しい値を返す（知らない項目は捨てる）。画像の大きさの合計は sizes に足す。
async function checkStory(raw: unknown, dir: string, limits: Limits, sizes: number[]): Promise<ReportStory> {
    if (!isRecord(raw)) return fail('見本が表ではありません');
    const id = text(raw.id, '見本の id', 200);
    if (!ID_RE.test(id)) return fail(`見本の id が不正です: ${id.slice(0, 40)}`);
    const status = text(raw.status, `見本 ${id} の status`, 20);
    if (!STATUSES.includes(status)) return fail(`見本 ${id} の status が不正です`);
    const hash = raw.headHash;
    if (hash !== null && (typeof hash !== 'string' || !HASH_RE.test(hash))) return fail(`見本 ${id} の指紋が不正です`);
    if (typeof raw.unstable !== 'boolean') return fail(`見本 ${id} の unstable が真偽ではありません`);
    const out: ReportStory = {
        id,
        title: text(raw.title, `見本 ${id} の title`, TEXT_MAX),
        name: text(raw.name, `見本 ${id} の name`, TEXT_MAX),
        status: status as ReportStory['status'],
        headHash: hash,
        diffPixels: number(raw.diffPixels, `見本 ${id} の diffPixels`, Number.MAX_SAFE_INTEGER, true),
        diffRatio: number(raw.diffRatio, `見本 ${id} の diffRatio`, 1, true),
        unstable: raw.unstable,
    };
    if (raw.noise === true) out.noise = true;
    for (const kind of ['base', 'head', 'diff'] as const) {
        sizes.push(await checkImage(dir, raw[kind], kind, id, limits));
        const path = raw[kind];
        if (typeof path === 'string') out[kind] = path;
    }
    return out;
}

// errors（撮影に失敗した見本）の並びを検査する。
function checkErrors(raw: unknown): CaptureError[] {
    if (!Array.isArray(raw) || raw.length > DEFAULT_LIMITS.stories) return fail('errors が並びでないか、多すぎます');
    return raw.map((item: unknown) => {
        if (!isRecord(item)) return fail('errors の項目が表ではありません');
        const id = text(item.id, 'errors の id', 200);
        if (!ID_RE.test(id)) return fail(`errors の id が不正です: ${id.slice(0, 40)}`);
        return { id, message: text(item.message, 'errors の message', MESSAGE_MAX) };
    });
}

// ファイルを JSON として読む。読めない・壊れているときは undefined（try / catch は、例外が出ても止まらず、catch の中に進む書き方）。
async function parseJson(path: string): Promise<unknown> {
    try {
        return JSON.parse(await readFile(path, 'utf8'));
    } catch {
        return undefined;
    }
}

// report.json を読む。無い・大きすぎる・JSON でない・表でないときは止まる。
async function readReport(dir: string, limits: Limits): Promise<Record<string, unknown>> {
    const path = join(dir, 'report.json');
    const info = await lstat(path).catch(() => null);
    if (!info?.isFile()) return fail('report.json がありません');
    if (info.size > limits.reportBytes) return fail('report.json が大きすぎます');
    const parsed = await parseJson(path);
    return isRecord(parsed) ? parsed : fail('report.json が JSON として読めません');
}

// 撮影結果のフォルダ（report.json と images/）を検査し、検査を通した Report を返す。通らなければ、理由つきの例外で止まる。
// limits は、上限の一部だけ替えるとき（テスト用）。Partial<Limits> は、項目を全部「あってもなくてもよい」にした型。
export async function validateCapture(dir: string, limits: Partial<Limits> = {}): Promise<Report> {
    const max: Limits = { ...DEFAULT_LIMITS, ...limits };
    const raw = await readReport(dir, max);
    if (!Array.isArray(raw.stories)) return fail('stories が並びではありません');
    if (raw.stories.length > max.stories) return fail('見本が多すぎます');
    const sizes: number[] = [];
    const stories: ReportStory[] = [];
    for (const item of raw.stories as unknown[]) stories.push(await checkStory(item, dir, max, sizes));
    // new Set(ids).size は重複を除いた数。数が減れば、同じ id がある。
    if (new Set(stories.map((story) => story.id)).size !== stories.length) return fail('見本の id が重複しています');
    if (sizes.reduce((sum, size) => sum + size, 0) > max.totalBytes) return fail('画像の合計が大きすぎます');
    return {
        baseSha: sha(raw.baseSha, 'baseSha'),
        headSha: sha(raw.headSha, 'headSha'),
        stories,
        errors: checkErrors(raw.errors),
        ...(raw.noiseCount === undefined
            ? {}
            : { noiseCount: number(raw.noiseCount, 'noiseCount', max.stories, false) ?? 0 }),
    };
}

// コミットの SHA（短くしてよい）か null。
function sha(value: unknown, label: string): string | null {
    if (value === null) return null;
    return typeof value === 'string' && SHA_RE.test(value) ? value : fail(`${label} が不正です`);
}

// 公開の対象（PR の番号と head の SHA）を検査する。この 2 つは、成果物ではなく、workflow_run の出来事から渡される値だが、コマンドの引数に入れる前に、形を確かめる。
export function parseTarget(pr: string, head: string): { pr: number; head: string } {
    // ^[1-9][0-9]{0,8}$ は、0 で始まらない 9 桁までの数字だけ。
    if (!/^[1-9][0-9]{0,8}$/.test(pr)) return fail(`PR の番号が不正です: ${pr.slice(0, 20)}`);
    if (!/^[0-9a-f]{40}$/.test(head)) return fail('PR の head の SHA が不正です');
    return { pr: Number(pr), head };
}
