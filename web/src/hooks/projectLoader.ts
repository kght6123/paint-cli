import type { ProjectInfo } from './viewer.ts';

// const KEEP は、入れ直せない定数。同じ版の答えを覚える数の上限。
/** 古い版の答えを覚えておく数。超えたら、古いものから捨てる */
const KEEP = 20;

/** 版が分からない最初の読み込みの鍵 */
const INITIAL = -1;

// | で始まる型は、A | B（どちらか）を行を分けて書いたもの。kind の文字で、成功（'ok'）と失敗（'error'）を見分ける（判別つきユニオン）。kind を調べると、TypeScript は、その枝で project か message のどちらが使えるか分かる。
export type ProjectResult =
    | { readonly kind: 'ok'; readonly project: ProjectInfo }
    | { readonly kind: 'error'; readonly message: string };

// load は「版（数、または undefined）を受け取り、結果の約束（Promise<ProjectResult>）を返す関数」。Promise<T> は、あとで T が届く約束（use(Promise) で読むと、届くまで Suspense の fallback が出る）。number | undefined は、数か、版がまだ分からない。
export type ProjectLoader = { readonly load: (revision: number | undefined) => Promise<ProjectResult> };

/**
 * 版ごとにプロジェクトを読み込む。同じ版には同じ Promise を返す（use に渡す Promise が、描き直しのたびに変わらないように）。
 * 失敗は投げずに error の結果にする。同じ版では読み直さず、次の版が届いたときに読み直す。
 */
// 関数が関数（load）を返す作りで、cache という覚え書きを、その関数の中に閉じ込める（クロージャ）。fetchProject は、本物なら pages/api.ts の fetch、テストなら偽物。
export function createProjectLoader(fetchProject: () => Promise<ProjectInfo>): ProjectLoader {
    // new Map<キーの型, 値の型>() は、キーから値を引く表。キーは版、値は Promise。Map は、入れた順を覚えている。
    const cache = new Map<number, Promise<ProjectResult>>();

    // function の中に function を書ける（宣言は先頭に固める）。cache.set(key, promise) は表に入れる。cache.keys().next().value は、いちばん古いキー（最初に入れたもの）。size が KEEP を超えたら、delete で消す。
    function remember(key: number, promise: Promise<ProjectResult>) {
        cache.set(key, promise);
        const oldest = cache.keys().next().value;
        if (cache.size > KEEP && oldest !== undefined) cache.delete(oldest);
    }

    // revision ?? INITIAL は「revision が無ければ INITIAL」。cached ?? fetchProject().then(...) は、覚えていればそれを、無ければ読み込む。
    function load(revision: number | undefined): Promise<ProjectResult> {
        const key = revision ?? INITIAL;
        const cached = cache.get(key);
        // promise の型を自分で書くのは、then の中で promise 自身を使う（自分を指す）ため。
        const promise: Promise<ProjectResult> =
            cached ??
            // then(成功のとき, 失敗のとき) は、Promise の結果に応じて関数を呼び、変えた結果の新しい Promise を返す。ここでは、成功なら { kind: 'ok', project }、失敗なら { kind: 'error', message } にして、投げない（use が投げると、画面が止まるため）。
            fetchProject().then(
                (project) => {
                    // 最初の読み込み（版が分からない）が終わったら、分かった版の答えとしても覚える。あとで SSE から同じ版が届いても、読み直さない。
                    if (key === INITIAL) remember(project.project_revision, promise);

                    return { kind: 'ok', project };
                },
                // error: unknown は、何が投げられたか分からない値。error instanceof Error ? error.message : '...' は、Error ならそのメッセージ、違えば決めた文。
                (error: unknown) => ({
                    kind: 'error',
                    message: error instanceof Error ? error.message : '読み込めませんでした',
                }),
            );
        // 新しく読み込み始めたときだけ、表に入れる。
        if (cached === undefined) remember(key, promise);

        return promise;
    }

    // { load } は { load: load } の省略。
    return { load };
}
