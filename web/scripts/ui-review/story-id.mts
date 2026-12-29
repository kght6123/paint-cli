// 見本（story）の id に許す文字と、画像の場所の名前。撮影（run-capture.mts）と検査（validate.mts）が、同じものを読む。
// 撮影が付けた名前を検査が読み戻せるように、1 か所で決める。合わない id は、撮影の時点で、理由を出して止める。

// 画像の種類。type 名前 = 'a' | 'b' は、「文字 'a' か 'b' のどちらか」だけを入れられる型（ユニオン型）。export は、ほかのファイルから読み込めるようにする。
export type ImageKind = 'base' | 'head' | 'diff';

// id に許す文字（正規表現の [ ] の中の書き方）。英数字・_ . - だけ（Storybook の id の形。空白・< > / % などを含まないので、ファイルの名前や HTML のコメントに入れても崩れない）。
// A-Za-z0-9 は、大文字・小文字・数字の範囲。[ ] の中の . は、ただの . の文字で、- は最後に置くと、範囲ではなくただの - の文字。
export const STORY_ID_CHARS = 'A-Za-z0-9_.-';
// id の長さの上限。
export const STORY_ID_MAX = 200;
// id の形。英数字で始まり、許す文字だけが続く（全体で 200 文字まで）。`...${値}...` は、バッククォートの文字の中に値を入れる書き方（テンプレート文字列）。{0,199} は、直前の文字が 0〜199 回続く。
const ID_BODY = `[A-Za-z0-9][${STORY_ID_CHARS}]{0,${STORY_ID_MAX - 1}}`;
// new RegExp(文字) は、文字から正規表現を作る。^ は文の先頭、$ は文の終わり（全体が合うときだけ通る）。
export const STORY_ID_RE = new RegExp(`^${ID_BODY}$`);
// 画像の場所。images/ の直下の「id.種類.jpg」だけ（途中に / や .. を許さない）。1 番目の ( ) が id、2 番目が種類。| は「どれか」。\\. は、文字の中の \ が 1 つ消えて、正規表現では \. （ただの . の文字）になる。
export const IMAGE_RE = new RegExp(`^images/(${ID_BODY})\\.(base|head|diff)\\.jpg$`);

// 画像の場所（out からの相対）。id は検査済みなので、そのまま使う（. を _ に変えると、検査が元の id と食い違う）。: string は、戻り値の型。
export function imageFile(id: string, kind: ImageKind): string {
    // 値を入れた文字を、そのまま返す。
    return `images/${id}.${kind}.jpg`;
}

// id が使えない理由を返す。使えれば null。string | null は「文字か null」の型。
export function storyIdProblem(id: string): string | null {
    // test(文) は、正規表現に合えば true。合えば理由は要らないので null。
    if (STORY_ID_RE.test(id)) return null;
    // 長い id は、40 文字で切って … を付ける。slice(0, 40) は、先頭から 40 文字。条件 ? A : B は、条件が真なら A、偽なら B。
    const shown = id.length > 40 ? `${id.slice(0, 40)}…` : id;
    return `見本の id が使えません: 「${shown}」は、英数字で始まり、${STORY_ID_CHARS}（英数字と _ . -）だけの ${STORY_ID_MAX} 文字までにしてください`;
}

// 撮る前に、全部の id を確かめる。使えない id があれば、全部の id と理由を並べた例外で止まる。readonly string[] は、文字の並び（この関数の中では書き換えない）。void は、何も返さない。
export function assertStoryIds(ids: readonly string[]): void {
    // flatMap は、各 id の結果を 1 つの並びにつなぐ。a ?? b は、a が null のとき b。理由が無い（null）id は空の並び [] にして、使える id を消す。
    const problems = ids.flatMap((id) => storyIdProblem(id) ?? []);
    // throw new Error(文) は、例外を投げて、その場で止める。join('\n') は、並びを改行でつなぐ。
    if (problems.length > 0) throw new Error(problems.join('\n'));
}
