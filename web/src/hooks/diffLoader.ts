// useSyncExternalStore は、外の値を読むフック（EventLog.tsx で説明済み）。
import { useSyncExternalStore } from 'react';
import type { DiffInfo } from './diff.ts';
import { CURRENT } from './viewer.ts';

// const KEEP は、入れ直せない定数（projectLoader.ts と同じ考え）。
/** 結果を覚える組の数の上限。超えたら、古いものから捨てる（直前に peek した 1 組だけは捨てない。それ以外は、古ければ捨てる） */
const KEEP = 20;

// 結果は、成功（ok）か失敗（error）。kind の文字で見分ける判別つきユニオン（projectLoader.ts で説明済み）。
export type DiffResult =
    | { readonly kind: 'ok'; readonly diff: DiffInfo }
    | { readonly kind: 'error'; readonly message: string };

// peek は「この組の結果を見る。まだ無ければ undefined を返し、取得を始める」、subscribe は、結果が変わったとき呼ぶ関数を登録して、「やめる関数」を返す。revision は、いまのプロジェクトの版（project_revision）。現在（current）を含む組だけ、版が変わると読み直す。
export type DiffLoader = {
    readonly peek: (from: string, to: string, revision: number) => DiffResult | undefined;
    readonly subscribe: (listener: () => void) => () => void;
};

// HTTP の失敗（status つき）の Error を作る。Object.assign(a, b) は、a に b の項目を足して a を返す。status が無い失敗は、接続の失敗（fetch が投げる TypeError など）。
export function httpError(message: string, status: number): Error & { readonly status: number } {
    return Object.assign(new Error(message), { status });
}

// 読み直してよい失敗か。接続の失敗（status が無い）と 5xx（サーバー側の一時的な失敗）だけ。4xx（頼み方が悪い）と、形が違う（200 なのに読めない）は、読み直しても同じ。'status' in error は、error にその項目があるか。
function retryable(error: unknown): boolean {
    const status = error instanceof Error && 'status' in error ? error.status : undefined;

    return typeof status !== 'number' || status >= 500;
}

// 組ごとの、いちばん新しい成功の結果と、それを読んだ版。Map<キー, 値> の値は、{ revision, result } のオブジェクト。
type Latest = Map<string, { readonly revision: number; readonly result: DiffResult }>;

// 表が KEEP を超えたら、いちばん古い（最初に入れた）キーを捨てる。ただし、keep（直前に peek した 1 組）だけは捨てない（見つからなければ、何も捨てない）。table.keys() はキーの並びで、[...x] で配列にして、find で最初の条件に合うものを探す。1 回に増えるのは 1 件なので、捨てるのも 1 件でよい。捨てたキーを返す（無ければ undefined）。
// <V> は、型の引数（ジェネリクス）。表の値の型 V を、呼ぶ側に合わせる（results では DiffResult、latest ではべつの型）。Map<string, V> は、キーが文字で値が V の表。table.size は、表の件数。条件 ? A : B は、真なら A、偽なら B。[...table.keys()] の ... は、並びを 1 つずつ広げて配列にする。find((key) => key !== keep) は、条件に合う最初の要素（無ければ undefined）。string | undefined は「文字か undefined」の型。
function trim<V>(table: Map<string, V>, keep: string): string | undefined {
    const oldest = table.size > KEEP ? [...table.keys()].find((key) => key !== keep) : undefined;
    if (oldest !== undefined) table.delete(oldest);

    return oldest;
}

// 成功の結果を、読んだ版が、覚えている版以上のときだけ latest に入れる（?? は、左が undefined のときだけ右。まだ無ければ、自分の版と比べて入れる）。古い版の応答が、新しい版の応答より後に届いても、古いほうで上書きしない。
function remember(latest: Latest, pair: string, revision: number, result: DiffResult) {
    if (result.kind === 'ok' && revision >= (latest.get(pair)?.revision ?? revision)) {
        latest.set(pair, { revision, result });
    }
}

// やり尽くした時刻（lastTry。やり尽くしていなければ undefined）から、retryMs の 8 倍たったか。
// number | undefined は、数か undefined（まだやり尽くしていない）。&& は「かつ」。Date.now() は、いまの時刻（ミリ秒）。
function isStale(lastTry: number | undefined, retryMs: number): boolean {
    return lastTry !== undefined && Date.now() - lastTry >= retryMs * 8;
}

// 覚える表をまとめて作る。results は、組（前 後ろ。現在を含むときは版つき）ごとの結果（undefined は取得中）、gaveUp は、読み直しをやり尽くした時刻、latest は、組ごとに、いちばん新しく届いた成功の結果（現在との比較で、新しい版の結果が届くまでの間、前の結果を見せ続ける。枠と数がちらつかない）。
// let shown は、直前に peek した 1 組だけ（同時に別の組を見ていても、守るのは最後に peek した組だけ）。表が上限を超えても、これは捨てない。show は、見ている組を替える。tidy は、表を KEEP 件以内に整える（古いものから捨てる）。results から捨てたキーは、やり尽くした印（gaveUp）も一緒に捨てる。
// return { a, b } は、{ a: a, b: b } の短い書き方（項目名と変数名が同じとき）。呼ぶ側は、const { results, show } = createTables() のように、必要な項目だけ取り出す（分割代入）。let は、あとで入れ直せる名前（shown を show が替える）。
function createTables() {
    const results = new Map<string, DiffResult | undefined>();
    const gaveUp = new Map<string, number>();
    const latest: Latest = new Map();
    let shown = { pair: '', key: '' };

    function show(pair: string, key: string) {
        shown = { pair, key };
    }

    function tidy() {
        const dropped = trim(results, shown.key);
        if (dropped !== undefined) gaveUp.delete(dropped);
        trim(latest, shown.pair);
    }

    return { results, gaveUp, latest, show, tidy };
}

// 比べた結果の入れ物を作る。fetchDiff は、本物なら pages/api.ts の fetchDiff、テストなら偽物。retryMs = 2000 は、渡されなければ 2000 ミリ秒（引数の既定値）。
// new Map<キー, 値>() は、キーから値を引く表。値の型に undefined を許し、「取得中」を、キーがあって値が undefined で表す。new Set<() => void>() は、知らせる先の関数の集まり。キーは `前 後ろ` の文字（組ごとに 1 つ）。クロージャ（関数が外の results や listeners を覚えて使う）で、入れ物の中に閉じ込める。
export function createDiffLoader(
    fetchDiff: (from: string, to: string) => Promise<DiffInfo>,
    retryMs = 2000,
): DiffLoader {
    const { results, gaveUp, latest, show, tidy } = createTables();
    const listeners = new Set<() => void>();

    // 結果を表に入れて、購読している全員に知らせる。成功なら、組ごとの最新（latest）にも入れる。forEach((listener) => listener()) は、集まりの 1 つずつを呼ぶ。捨てた組（表に無いキー）の遅れて届いた結果は、表に戻さない。
    function settle(pair: string, key: string, revision: number, result: DiffResult) {
        if (!results.has(key)) return;
        results.set(key, result);
        remember(latest, pair, revision, result);
        tidy();
        listeners.forEach((listener) => listener());
    }

    // 取得する。attempt は、何回目の読み直しか（最初は 0）。失敗しても結果は表に残す（undefined に戻さない = 表示がちらつかない）。読み直してよい失敗で、3 回（attempt が 0・1・2 のとき）までなら、setTimeout で、retryMs × 2 の attempt 乗 たってから、もう一度取得する。
    // (error: unknown) は、何が投げられたか分からない値で、Error ならそのメッセージを使う（error instanceof Error ? ... : ...）。fetchDiff(...).then(成功のとき, 失敗のとき) は、projectLoader.ts の settle と同じ形。捨てた組（表に無いキー）は、読み直さない。
    function load(pair: string, key: string, revision: number, from: string, to: string, attempt: number) {
        if (!results.has(key)) return;
        fetchDiff(from, to).then(
            (diff) => settle(pair, key, revision, { kind: 'ok', diff }),
            (error: unknown) => {
                const message = error instanceof Error ? error.message : '読み込めませんでした';
                settle(pair, key, revision, { kind: 'error', message });
                if (!retryable(error) || !results.has(key)) return;
                if (attempt < 3)
                    setTimeout(() => load(pair, key, revision, from, to, attempt + 1), retryMs * 2 ** attempt);
                else gaveUp.set(key, Date.now());
            },
        );
    }

    // やり尽くした（gaveUp）組は、やり尽くしてから retryMs の 8 倍たっていれば、次に見たとき、回数を 0 に戻して読み直す（結果は、読み直しが終わるまで、失敗のまま残す）。見るたびには読み直さない（描き直しのたびに叩く無限ループにしない）。4xx と形が違う答えは、gaveUp に入れないので、読み直さない。
    // 表に組が無ければ、取得中（undefined）として入れて（results.set(key, results.get(key)) は、あれば同じ値のまま、無ければ undefined を入れる）、取得を始める。results.get(key) は、表の値（無ければ undefined）。同じ組には、同じ結果を返し続ける。
    // pair は `前 後ろ`、key は、現在（CURRENT）を含むときだけ、後ろに版を足した文字（現在の絵が変わると、別の key になる）。新しい key の結果がまだ無い間は、同じ組の前の成功（latest）を返す（?? は、左が undefined のときだけ右）。
    function peek(from: string, to: string, revision: number): DiffResult | undefined {
        const pair = `${from} ${to}`;
        const key = from === CURRENT || to === CURRENT ? `${pair} ${revision}` : pair;
        show(pair, key);
        const stale = isStale(gaveUp.get(key), retryMs);
        if (stale || !results.has(key)) {
            gaveUp.delete(key);
            results.set(key, results.get(key));
            tidy();
            load(pair, key, revision, from, to, 0);
        }

        return results.get(key) ?? latest.get(pair)?.result;
    }

    // listeners.add は、集まりに足す。返す () => { ... } は、やめる関数（delete で集まりから外す）。
    function subscribe(listener: () => void) {
        listeners.add(listener);

        return () => listeners.delete(listener);
    }

    return { peek, subscribe };
}

// useDiff は、部品から使うフック。useSyncExternalStore(subscribe, getSnapshot) の getSnapshot として、() => diffs.peek(from, to) を渡す。結果が変わると、知らせを受けて描き直す。値は表に覚えてあるので、変わらない間は同じ値を返す。
/** 2 つのチェックポイントを比べた結果。届くまでは undefined。見るだけで、取得が始まる */
export function useDiff(diffs: DiffLoader, from: string, to: string, revision: number): DiffResult | undefined {
    return useSyncExternalStore(diffs.subscribe, () => diffs.peek(from, to, revision));
}
