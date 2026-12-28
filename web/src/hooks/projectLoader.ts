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

// 項目名の後ろの ? は「省いてよい」。省いたときの値は、使う側の分割代入の既定値（= 150 など）で決める。
export type LoaderOptions = {
    /** 取得を始める間隔の最小（ミリ秒）。連続の知らせは、この間隔でまとめる */
    readonly intervalMs?: number;
    /** 失敗の結果を、この時間（ミリ秒）だけ返して、そのあとは捨てて読み直す */
    readonly retryMs?: number;
};

// load は「版（数、または undefined）を受け取り、結果の約束（Promise<ProjectResult>）を返す関数」。Promise<T> は、あとで T が届く約束（use(Promise) で読むと、届くまで Suspense の fallback が出る）。subscribe は、変わったときに呼ぶ関数 listener を受け取り、「購読をやめる関数」を返す。getVersion は、捨てた回数（useSyncExternalStore の getSnapshot に渡す）。
export type ProjectLoader = {
    readonly load: (revision: number | undefined) => Promise<ProjectResult>;
    readonly subscribe: (listener: () => void) => () => void;
    readonly getVersion: () => number;
};

// async function は、Promise を返す関数。try { ... } catch (error: unknown) { ... } は、中で投げられたもの（throw、または Promise の失敗）を catch で受ける。await は、Promise の結果が届くまで待つ。
async function settle(fetchProject: () => Promise<ProjectInfo>): Promise<ProjectResult> {
    try {
        return { kind: 'ok', project: await fetchProject() };
    } catch (error: unknown) {
        // error instanceof Error ? error.message : '...' は、Error ならそのメッセージ、違えば決めた文。
        return { kind: 'error', message: error instanceof Error ? error.message : '読み込めませんでした' };
    }
}

/**
 * 取得を、1 つずつ、間隔をあけて始める。前の取得が終わるのを待ち、始めてから intervalMs たってから次を始める。
 * まだ始まっていない取得を待つ呼び出しは、同じ 1 回の取得にまとめる（取得の途中に来た呼び出しも、次の 1 回にまとまる）。
 * 失敗は投げずに error の結果にする。
 */
// 戻り値の型 () => Promise<ProjectResult> は、引数なしで約束を返す関数。Number.NEGATIVE_INFINITY は「いちばん小さい数」で、最初の取得は待たない。
export function createThrottledFetch(
    fetchProject: () => Promise<ProjectInfo>,
    intervalMs: number,
): () => Promise<ProjectResult> {
    // let x: A | undefined = undefined は、あとで入れ替える変数。waiting は、まだ始まっていない取得の約束。running は、いま走っている取得の約束（settle は投げないので、必ず果たされる）。lastStart は、最後に取得を始めた時刻（ミリ秒）。
    let waiting: Promise<ProjectResult> | undefined = undefined;
    let running: Promise<ProjectResult | void> = Promise.resolve();
    let lastStart = Number.NEGATIVE_INFINITY;

    // Date.now() は今の時刻（ミリ秒）。取得を始めるとき、時刻を覚え、待っている取得を空にして、走っている取得として覚える。
    function start(): Promise<ProjectResult> {
        lastStart = Date.now();
        waiting = undefined;
        const result = settle(fetchProject);
        running = result;

        return result;
    }

    // 走っている取得が終わってから、間隔の残りを待って、始める。Math.max(0, x) は大きいほう（マイナスの待ちにしない）。waiting ??= A は「waiting が空のときだけ A を入れる」。new Promise<void>((resolve) => setTimeout(resolve, ms)) は、ms ミリ秒たつと果たされる約束。
    function begin(): Promise<ProjectResult> {
        const ms = Math.max(0, lastStart + intervalMs - Date.now());
        if (ms === 0) return start();

        return new Promise<void>((resolve) => setTimeout(resolve, ms)).then(start);
    }

    return function request() {
        waiting ??= running.then(begin);

        return waiting;
    };
}

// 購読の入れ物。subscribe は、購読を足して「やめる関数」を返す（useSyncExternalStore は、その関数で購読を外す）。notify は、購読している全員に知らせる。
function createSubscription() {
    // new Set<型>() は、同じ物を 1 つしか持てない集まり。
    const listeners = new Set<() => void>();

    function subscribe(listener: () => void) {
        listeners.add(listener);

        return () => {
            listeners.delete(listener);
        };
    }

    function notify() {
        listeners.forEach((listener) => listener());
    }

    return { subscribe, notify };
}

/**
 * 版ごとにプロジェクトを読み込む。同じ版には同じ Promise を返す（use に渡す Promise が、描き直しのたびに変わらないように）。
 * 成功は覚える。失敗は retryMs だけ返したあと捨て、購読している側に知らせる（次の描き直しで、読み直しが始まる）。
 */
// 関数が関数（load など）を返す作りで、cache や listeners を、その関数の中に閉じ込める（クロージャ）。fetchProject は、本物なら pages/api.ts の fetch、テストなら偽物。options = {} は、省いたら空の物。
export function createProjectLoader(
    fetchProject: () => Promise<ProjectInfo>,
    options: LoaderOptions = {},
): ProjectLoader {
    // const { a = 1, b = 2 } = options は、分割代入。項目が無ければ、= の右の既定値になる。
    const { intervalMs = 150, retryMs = 2000 } = options;
    const request = createThrottledFetch(fetchProject, intervalMs);
    // new Map<キーの型, 値の型>() は、キーから値を引く表（入れた順を覚えている）。
    const cache = new Map<number, Promise<ProjectResult>>();
    const { subscribe, notify } = createSubscription();
    let version = 0;

    // function の中に function を書ける（宣言は先頭に固める）。cache.keys().next().value は、いちばん古いキー。size が KEEP を超えたら、delete で消す。
    function remember(key: number, promise: Promise<ProjectResult>) {
        cache.set(key, promise);
        const oldest = cache.keys().next().value;
        if (cache.size > KEEP && oldest !== undefined) cache.delete(oldest);
    }

    // 表の中身が、いま捨てようとする約束と同じときだけ消す（その間に読み直されていたら、触らない）。version += 1 は 1 足す。
    function forget(key: number, promise: Promise<ProjectResult>) {
        if (cache.get(key) !== promise) return;
        cache.delete(key);
        version += 1;
        notify();
    }

    // revision ?? INITIAL は「revision が無ければ INITIAL」。cached ?? request().then(...) は、覚えていればそれを、無ければ読み込む。
    function load(revision: number | undefined): Promise<ProjectResult> {
        const key = revision ?? INITIAL;
        const cached = cache.get(key);
        // promise の型を自分で書くのは、then の中で promise 自身を使う（自分を指す）ため。
        const promise: Promise<ProjectResult> =
            cached ??
            request().then((result) => {
                // 失敗は、retryMs たってから捨てる（setTimeout(関数, ミリ秒) は、時間がたってから関数を呼ぶ）。それまでは同じ失敗を返すので、use に渡す約束が変わらない。
                if (result.kind === 'error') setTimeout(() => forget(key, promise), retryMs);
                // 成功は、分かった版の答えとしても覚える。あとで SSE から同じ版が届いても、読み直さない。
                else if (!cache.has(result.project.project_revision)) {
                    // Promise.resolve(値) は、すでに果たされた約束を作る。
                    remember(result.project.project_revision, Promise.resolve(result));
                }

                return result;
            });
        // 新しく読み込み始めたときだけ、表に入れる。
        if (cached === undefined) remember(key, promise);

        return promise;
    }

    return { load, subscribe, getVersion: () => version };
}
