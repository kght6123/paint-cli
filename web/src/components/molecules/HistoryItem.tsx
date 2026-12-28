// Props は、この部品が受け取る値の型。title と detail は文字、selected は真偽（boolean）、onSelect は「引数なしで何も返さない関数」（() => void）。
type Props = { title: string; detail: string; selected: boolean; onSelect: () => void };

// 部品は、大文字で始まる関数。{ title, detail, selected, onSelect }: Props は、受け取った props を名前に分けて受ける（分割代入）と、その型。
/** 履歴の 1 行。選んでいる行は枠と色で目立たせる */
export function HistoryItem({ title, detail, selected, onSelect }: Props) {
    // 計算した値（部品の中は フック → 計算した値 → イベントの関数 → JSX の順）。選んでいる行と、そうでない行で、Tailwind のクラスを替える。
    // // border-accent は枠の色（accent は styles.css の @theme）、bg-accent/15 は accent を 15% の濃さにした背景、text-fg は文字色。
    // // border-transparent は透明な枠（選んでいない行も同じ太さの枠を持たせ、選んだときに行がずれない）。text-fg/80 は 80% の濃さの文字色。
    // // hover: は、マウスを載せたときだけ効く。bg-fg/5 は fg の色を 5% にした薄い背景。
    const tone = selected
        ? 'border-accent bg-accent/15 text-fg'
        : 'border-transparent text-fg/80 hover:bg-fg/5 hover:text-fg';

    // JSX は、HTML に似た書き方。{ } の中は JavaScript の式。
    // // <button type="button"> は、フォームを送らないボタン。aria-pressed={selected} は、押された状態かを、読み上げソフトと操作テストに伝える属性。onClick={onSelect} は、押したときに onSelect を呼ぶ。
    // // className に ${tone} を埋め込むのは、テンプレート文字列（`...`）。
    // // Tailwind: flex は横並び（flex-col で縦並びに）、w-full は幅いっぱい、gap-0.5 は子の間の小さな隙間、rounded は角丸、border は 1px の枠、px-3 は左右の余白、py-2 は上下の余白、text-left は左揃え。
    // // 中の <span> の text-sm は小さめの文字、font-semibold は少し太い字、text-xs はさらに小さい文字、text-mute は控えめな色。
    return (
        <button
            type="button"
            aria-pressed={selected}
            onClick={onSelect}
            className={`flex w-full flex-col gap-0.5 rounded border px-3 py-2 text-left ${tone}`}
        >
            <span className="text-sm font-semibold">{title}</span>
            <span className="text-xs text-mute">{detail}</span>
        </button>
    );
}
