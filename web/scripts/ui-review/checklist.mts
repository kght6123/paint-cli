// 見た目が変わった画面の「承認チェックリスト」を作り、読み取り、状態表示（UI Review）を決めるファイル。
// すべて「純粋な関数」（入力だけから答えを作り、外へ何も送らない関数）で、テストしやすくしてある。
// コマンドとして動かす処理（publish と approve）は commands.mts にある。
// pr-ui-review スキルの checklist.mjs の前半を、型を付けて .mts にしたもの。

// import { 名前 } は、ほかのファイルから export された値を読み込む。./ は、このファイルと同じフォルダ。.mts の拡張子まで書く。
import { MARKER } from './github.mts';
// import type は、型だけを読み込む書き方（実行するときは消える）。
import type { StatusState } from './github.mts';

// 撮影の結果 1 件（report.json の stories の 1 つ）。headHash は head の見た目の指紋（削除された見本は無いので null）。
// export type は、型に名前を付けて、ほかのファイルからも使えるようにする。'changed' | 'added' | ... は、この 4 つの文字のどれか、という型（ユニオン型）。
export type Story = {
    id: string;
    title: string;
    name: string;
    status: 'changed' | 'added' | 'removed' | 'unchanged';
    headHash: string | null;
};
// 撮影に失敗した見本。
export type CaptureError = { id: string; message: string };
// コメントのチェック項目 1 行。hash は、見た目の指紋か、removed か、error（撮影の失敗）。
export type Item = { id: string; hash: string; checked: boolean };

// 状態ごとの日本語の表示名。
// Record<string, string> は、「文字の名前: 文字の値」の表の型。
const LABEL: Record<string, string> = { changed: '変更', added: '追加', removed: '削除' };

// 1 行分のチェック項目を見つける正規表現（文字の並びのパターン）。/.../ で囲んで書く。
// ^ は行の頭、\s* は空白 0 個以上、\[( |x|X)\] は [ ] か [x] か [X]、( ) で囲んだ所はあとで取り出せる「グループ」。
// .*? は「何でも、できるだけ短く」、([^\s]+) は「空白以外が 1 文字以上」。
// 末尾の m は「複数行モード（^ を各行の頭に合わせる）」、g は「全部探す」。
const ITEM_RE = /^\s*-\s*\[( |x|X)\].*?<!--\s*story=([^\s]+)\s+hash=([^\s]+)\s*-->/gm;
// head の SHA を書いた目印を探す正規表現。[0-9a-f]+ は 16 進数の文字が 1 個以上。
const HEAD_RE = /<!--\s*ui-review:head=([0-9a-f]+)\s*-->/;

// 見本の id を、HTML コメント（<!-- ... -->）の中に書ける形にする。encodeURIComponent は、空白・< > % などを %XX の形にする（--> の > も替わるので、コメントが途中で閉じない）。
function encodeId(id: string): string {
    return encodeURIComponent(id);
}

// encodeId の逆。decodeURIComponent は、% の並びが壊れていると例外を投げるので、try / catch で、そのときは元の文字のまま返す。
function decodeId(text: string): string {
    try {
        return decodeURIComponent(text);
    } catch {
        return text;
    }
}

// コメント本文を読んで、head の SHA とチェック項目の一覧を返す。
// string | null | undefined は「文字か、null か、無い（undefined）」。戻り値の型 { headSha: ...; items: Item[] } は、オブジェクトの形。Item[] は Item の並び。
export function parseChecklist(body: string | null | undefined): { headSha: string | null; items: Item[] } {
    // body ?? '' で、null が来ても空の文字として扱う。
    const text = body ?? '';
    // 文字列.match(正規表現) は、合った部分を配列で返す（合わなければ null）。[1] は 1 番目のグループ。
    const head = text.match(HEAD_RE);
    // [...文字列.matchAll(正規表現)] は、合った所を全部集めて配列にする。
    const items = [...text.matchAll(ITEM_RE)].map((m) => ({
        // m[2] は、型の上では「あるかもしれない」ので、?? '' で、無ければ空の文字にする。decodeId で、書くときの符号化（encodeId）を戻す。
        id: decodeId(m[2] ?? ''),
        hash: m[3] ?? '',
        // m[1] が x か X なら「チェック済み」。toLowerCase() は小文字にする。
        checked: (m[1] ?? '').toLowerCase() === 'x',
    }));
    // head?.[1] の ?. は、head が null ならエラーにせず undefined にする書き方。
    return { headSha: head?.[1] ?? null, items };
}

// チェック項目の一覧から、状態表示の state と説明文を決める。
export function summarize(all: Item[]): { state: StatusState; description: string } {
    // hash=error の行は撮影に失敗した見本。チェックしても承認にならない（成功にしない）。
    const errors = all.filter((i) => i.hash === 'error').length;
    const items = all.filter((i) => i.hash !== 'error');
    // filter(関数) は条件に合う要素だけを残す。length は個数。
    const done = items.filter((i) => i.checked).length;
    if (errors) {
        return { state: 'pending', description: `撮影エラー ${errors} 件・${done}/${items.length} 画面を承認済み` };
    }
    if (items.length === 0) return { state: 'success', description: '見た目の変化はありません' };
    if (done === items.length) return { state: 'success', description: `${done}/${items.length} 画面をすべて承認済み` };
    return { state: 'pending', description: `${done}/${items.length} 画面を承認済み` };
}

// Markdown の中で意味を持つ記号の前に \ を付けて、ただの文字として出す。< と > は、\ ではなく &lt; と &gt; にする（<!-- story=... --> そっくりの文字が、項目の目印として読まれないように）。
// replace(/[...]/g, '\\$&') の $& は「合った文字そのもの」。\\ は \ 1 文字を表す書き方。
function md(s: string): string {
    return s
        .replace(/[\\`*_[\]|#]/g, '\\$&')
        .replaceAll('<', '&lt;')
        .replaceAll('>', '&gt;');
}

// チェックリストのコメント本文に渡す材料。errors は撮影に失敗した見本の一覧（無ければ空）。
// previousBody?: は、あってもなくてもよい項目。
export type ChecklistInput = {
    stories: Story[];
    headSha: string;
    previousBody?: string | null;
    artifactsUrl?: string;
    errors?: CaptureError[];
};

// 見本 1 件の行。前のコメントで同じ見本が同じ見た目のままチェック済みなら、チェックを引き継ぐ。
// Set<string> は、文字の集まり（重複しない）の型。
function storyLine(story: Story, approved: Set<string>): string {
    // 削除された見本には head の画像が無いので、hash は 'removed' と決めておく。
    const hash = story.status === 'removed' ? 'removed' : story.headHash;
    const mark = approved.has(`${story.id}|${hash}`) ? 'x' : ' ';
    const label = LABEL[story.status] ?? story.status;
    return `- [${mark}] **${md(story.title)} › ${md(story.name)}**（${label}）<!-- story=${encodeId(story.id)} hash=${hash} -->`;
}

// チェックリストのコメント本文（Markdown）を作る。
// ({ stories, headSha, ... }: ChecklistInput) は、引数のオブジェクトを、項目の名前でほどいて受け取る書き方（分割代入）に、型 ChecklistInput を付けたもの。errors = [] は、渡されなければ空の並びにする初期値。
export function buildChecklist({ stories, headSha, previousBody, artifactsUrl, errors = [] }: ChecklistInput): string {
    // 前のコメントで「チェック済み」だった (id, hash) の組を集める。new Set() は「重複しない値の集まり」。
    const approved = new Set(
        parseChecklist(previousBody)
            .items.filter((i) => i.checked)
            .map((i) => `${i.id}|${i.hash}`),
    );
    // 変化なし以外の見本（変更・追加・削除）だけを並べる。
    const targets = stories.filter((s) => s.status !== 'unchanged');
    const lines = [MARKER, `<!-- ui-review:head=${headSha} -->`, '## UI レビュー（見た目の差分）', ''];
    if (targets.length === 0 && errors.length === 0) {
        lines.push('この PR では、Storybook の見た目の変化はありません。');
        return lines.join('\n');
    }
    lines.push(
        `見た目が変わった画面が ${targets.length} 件、撮影に失敗した画面が ${errors.length} 件あります。差分は PR の **Artifacts** タブの「UI Diff」で見られます（各自で Feature preview の「Pull Request Artifacts」を有効にしてください）。`,
    );
    // artifactsUrl があるときだけリンクを足す。
    if (artifactsUrl) lines.push(`→ [Artifacts を開く](${artifactsUrl})`);
    lines.push(
        '',
        '確認できた画面のチェックボックスにチェックを入れると承認になります。すべて承認すると「UI Review」が成功になります。画面がまた変わると、その画面だけ承認が外れます。',
        '',
    );
    // push(...並び) は、並びの中身を 1 つずつ末尾に足す（... は展開）。
    lines.push(...targets.map((story) => storyLine(story, approved)));
    // 撮影に失敗した見本は、承認できない行として並べる（hash=error。summarize が成功にしない）。
    lines.push(
        ...errors.map(
            (e) =>
                `- [ ] ⚠ 撮影エラー: ${md(e.id)}（直してから push し直してください）<!-- story=${encodeId(e.id)} hash=error -->`,
        ),
    );
    return lines.join('\n');
}
