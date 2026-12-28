// import { 名前 } from 'ファイル' は、そのファイルから名前を指定して読む（vite.config.ts で説明済み）。../../hooks は 2 つ上の src の中の hooks。CURRENT は「いまの状態」を表す文字。
// // organisms は、下の段の molecules（HistoryItem）を読める。hooks も読める。
import { CURRENT } from '../../hooks/viewer.ts';
import type { CheckpointInfo } from '../../hooks/viewer.ts';
import { HistoryItem } from '../molecules/HistoryItem.tsx';

// Props の中の onSelect: (id: string) => void は、「文字（id）を 1 つ受け取って、何も返さない関数」の型。選ぶとき、親（pages）が受け取る。
type Props = {
    checkpoints: readonly CheckpointInfo[];
    selected: string;
    onSelect: (id: string) => void;
};

// 1 つのチェックポイントの 2 行目の文字を作る。checkpoint.restored_from === null は、戻して作ったものではないか（=== は型も含めて等しい）。
function detailOf(checkpoint: CheckpointInfo): string {
    // 条件 ? '' : `...` は、戻していなければ空の文字、戻していれば「 ・ 元の id に戻した」を足す。
    const restored = checkpoint.restored_from === null ? '' : ` ・ ${checkpoint.restored_from} に戻した`;

    return `${checkpoint.id} ・ 版 ${checkpoint.project_revision}${restored}`;
}

// 部品の中で、先に値を計算する。[...checkpoints] は、配列の中身を新しい配列に並べ直す（コピー）。.reverse() は、その配列を逆順にする（コピーなので、元の checkpoints は変わらない）。古い順の API の並びを、新しい順にする。
/** チェックポイントの一覧（新しい順）。いちばん上は、作業中の「現在」。選ぶと、その時点の絵に替わる */
export function History({ checkpoints, selected, onSelect }: Props) {
    const newest = [...checkpoints].reverse();

    // <nav aria-label="履歴"> は、ナビゲーションの領域。aria-label は、読み上げソフトに見せる名前。
    // // <ul> と <li> は、箇条書き。先頭の 1 つが「現在」で、そのあとに newest.map((checkpoint) => (...)) で、チェックポイントごとの <li> を並べる。key={checkpoint.id} は、React が項目を見分ける目印。
    // // onSelect={() => onSelect(CURRENT)} は、押したときに onSelect を CURRENT つきで呼ぶ、その場で書いたアロー関数。
    // // title={... === '' ? ... : ...} は、名前が空なら id を、あれば名前を出す。
    // // Tailwind: space-y-2 は、子の要素どうしの縦の間隔。px-1 は左右の余白、text-xs は小さい文字、font-semibold は少し太い字、tracking-wider は字の間を少し広く、text-mute は控えめな色。
    return (
        <nav aria-label="履歴" className="space-y-2">
            <h2 className="px-1 text-xs font-semibold tracking-wider text-mute">履歴</h2>
            <ul className="space-y-1">
                <li>
                    <HistoryItem
                        title="現在"
                        detail="作業中の絵"
                        selected={selected === CURRENT}
                        onSelect={() => onSelect(CURRENT)}
                    />
                </li>
                {newest.map((checkpoint) => (
                    <li key={checkpoint.id}>
                        <HistoryItem
                            title={checkpoint.name === '' ? checkpoint.id : checkpoint.name}
                            detail={detailOf(checkpoint)}
                            selected={selected === checkpoint.id}
                            onSelect={() => onSelect(checkpoint.id)}
                        />
                    </li>
                ))}
            </ul>
        </nav>
    );
}
