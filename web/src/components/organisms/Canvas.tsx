type Props = { src: string; width: number; height: number; label: string };

/** 絵の表示。暗い舞台の上に、縦横の比を保って、はみ出さないように置く */
export function Canvas({ src, width, height, label }: Props) {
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
