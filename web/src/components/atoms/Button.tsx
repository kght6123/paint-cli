import type { ButtonHTMLAttributes } from 'react';

// 全てのボタンに共通のクラス。色は src/styles.css の @theme（accent・ink・paper）から取る。
const BASE = 'rounded border px-4 py-2 text-sm font-semibold disabled:cursor-not-allowed disabled:opacity-50';

// 種類ごとの色のクラス。primary は目立たせ、secondary はふつうのボタン。
const VARIANTS: Record<Variant, string> = {
    primary: 'border-accent bg-accent text-white',
    secondary: 'border-ink/30 bg-paper text-ink hover:bg-ink/10',
};

type Variant = 'primary' | 'secondary';

// className は受け取らない。見た目は variant で選ぶ。
type Props = Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'className'> & { variant?: Variant };

/** ボタン。primary（目立つ）と secondary（ふつう）の 2 種類 */
export function Button({ variant = 'secondary', ...props }: Props) {
    const className = `${BASE} ${VARIANTS[variant]}`;

    return <button type="button" {...props} className={className} />;
}
