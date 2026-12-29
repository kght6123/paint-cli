// 見本（story）の id に許す文字と、画像の場所の名前。撮影（run-capture.mts）と検査（validate.mts）が、同じものを読む。
// 撮影が付けた名前を検査が読み戻せるように、1 か所で決める。合わない id は、撮影の時点で、理由を出して止める。

// 画像の種類。
export type ImageKind = 'base' | 'head' | 'diff';

// id に許す文字（正規表現の [ ] の中の書き方）。英数字・_ . - だけ（Storybook の id の形。空白・< > / % などを含まないので、ファイルの名前や HTML のコメントに入れても崩れない）。
export const STORY_ID_CHARS = 'A-Za-z0-9_.-';
// id の長さの上限。
export const STORY_ID_MAX = 200;
// id の形。英数字で始まり、許す文字だけが続く（全体で 200 文字まで）。
const ID_BODY = `[A-Za-z0-9][${STORY_ID_CHARS}]{0,${STORY_ID_MAX - 1}}`;
export const STORY_ID_RE = new RegExp(`^${ID_BODY}$`);
// 画像の場所。images/ の直下の「id.種類.jpg」だけ（途中に / や .. を許さない）。1 番目の ( ) が id、2 番目が種類。
export const IMAGE_RE = new RegExp(`^images/(${ID_BODY})\\.(base|head|diff)\\.jpg$`);

// 画像の場所（out からの相対）。id は検査済みなので、そのまま使う（. を _ に変えると、検査が元の id と食い違う）。
export function imageFile(id: string, kind: ImageKind): string {
    return `images/${id}.${kind}.jpg`;
}

// id が使えない理由を返す。使えれば null。
export function storyIdProblem(id: string): string | null {
    if (STORY_ID_RE.test(id)) return null;
    const shown = id.length > 40 ? `${id.slice(0, 40)}…` : id;
    return `見本の id が使えません: 「${shown}」は、英数字で始まり、${STORY_ID_CHARS}（英数字と _ . -）だけの ${STORY_ID_MAX} 文字までにしてください`;
}

// 撮る前に、全部の id を確かめる。使えない id があれば、全部の id と理由を並べた例外で止まる。
export function assertStoryIds(ids: readonly string[]): void {
    const problems = ids.flatMap((id) => storyIdProblem(id) ?? []);
    if (problems.length > 0) throw new Error(problems.join('\n'));
}
