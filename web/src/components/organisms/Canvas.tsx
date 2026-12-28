// src は絵の道（URL）、width と height は絵の大きさ（画素）、label は、絵の説明（読み上げと、絵の下の文字に使う）。
type Props = { src: string; width: number; height: number; label: string };

// API は呼ばず、絵の道を props で受け取るだけ（API を呼んでよいのは pages だけ）。
/** 絵の表示。暗い舞台の上に、縦横の比を保って、はみ出さないように置く */
export function Canvas({ src, width, height, label }: Props) {
    // <figure> と <figcaption> は、図とその説明を表す HTML の要素。<img> の src は画像の場所、alt は代わりの文字（読み上げ・操作テスト用）、width と height は、読み込む前に場所を空けておくための大きさ。
    // // { label } や {width}×{height} のように、{ } の中に値を書くと、その文字が出る。
    // // Tailwind: flex は横並びを始めて、flex-col で縦並びに、items-center は交差する方向で中央、gap-3 は子の隙間、p-6 は四方の余白、h-full は高さいっぱい。
    // // min-h-0 は、flex の子が中身より小さくなってよいとする指定（無いと、大きな絵が親の高さを押し広げる）。
    // // w-full は幅いっぱい、flex-1 は余った高さを使う、object-contain は縦横の比を保って枠に収める、rounded は角丸、shadow-2xl shadow-black/60 は、黒（60% の濃さ）の大きな影で、暗い舞台から絵を浮かせる。
    // // text-sm は小さめの文字、text-mute は控えめな色。
    return (
        <figure className="flex h-full min-h-0 flex-col items-center gap-3 p-6">
            <img
                src={src}
                width={width}
                height={height}
                alt={label}
                className="min-h-0 w-full flex-1 rounded object-contain shadow-2xl shadow-black/60"
            />
            <figcaption className="text-sm text-mute">
                {label} ・ {width}×{height}
            </figcaption>
        </figure>
    );
}
