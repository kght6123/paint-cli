// import type { ... } は「型だけ」を読む（main.tsx で説明済み）。実行するときは消える。
// ButtonHTMLAttributes<HTMLButtonElement> は、<button> に書ける属性（onClick・disabled・children など）をまとめた型。
// <...> は型の引数（ジェネリクス）。「button 要素の属性」と指定している。
import type { ButtonHTMLAttributes } from 'react';

// 全てのボタンに共通のクラス。色は src/styles.css の @theme（accent・ink・paper）から取る。
// const は入れ直せない名前。文字が長くて 1 行に入らないときは、= のあとで改行してよい。
// Tailwind のクラス: rounded は角丸、border は枠線 1px、px-4 は左右の余白、py-2 は上下の余白、
// text-sm は小さめの文字、font-semibold は少し太い字。
// disabled: で始まるクラスは「押せない（disabled）ときだけ」効く。cursor-not-allowed は禁止のカーソル、opacity-50 は半透明。
const BASE = 'rounded border px-4 py-2 text-sm font-semibold disabled:cursor-not-allowed disabled:opacity-50';

// 種類ごとの色のクラス。primary は目立たせ、secondary はふつうのボタン。
// Record<Variant, string> は「キーが Variant のどれかで、値が文字のオブジェクト」の型。全部のキーを書かないと型の誤りになる。
// : の左が名前、右が型。= のあとが値。
const VARIANTS: Record<Variant, string> = {
    // border-accent は枠の色、bg-accent は背景色、text-white は文字色（accent は styles.css の --color-accent）。
    primary: 'border-accent bg-accent text-white',
    // border-ink/30 は、ink の色を 30% の濃さにした枠。hover: は「マウスを載せたときだけ」効く。hover:bg-paper-dim は、少し濃い紙の色（透けない色）。暗い色を透かした背景（bg-ink/10）にすると、暗い舞台の上で、暗い文字（text-ink）が読めなくなる。
    secondary: 'border-ink/30 bg-paper text-ink hover:bg-paper-dim',
};

// type 名前 = 'a' | 'b' は「この文字のどれか」だけを許す型。| は「または」。
type Variant = 'primary' | 'secondary';

// className は受け取らない。見た目は variant で選ぶ。
// Omit<型, '名前'> は、型から指定した項目を取り除いた型。A & B は「A の項目と B の項目の両方を持つ」型（交差型）。
// variant?: Variant の ? は「書かなくてもよい」。
type Props = Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'className'> & { variant?: Variant };

/** ボタン。primary（目立つ）と secondary（ふつう）の 2 種類 */
// ({ variant = 'secondary', ...props }: Props) は、受け取ったオブジェクトを分けて取り出す書き方（分割代入）。
// variant = 'secondary' は「無ければ 'secondary'」という既定値。...props は「残り全部」を props にまとめる。
export function Button({ variant = 'secondary', ...props }: Props) {
    // `${BASE} ${VARIANTS[variant]}` はテンプレート文字列。VARIANTS[variant] は、表から variant と同じ名前の値を取り出す。
    const className = `${BASE} ${VARIANTS[variant]}`;

    // type="button" は、フォームの中に置いても送信しないボタンにする指定。
    // {...props} は、props の中身を全部この要素の属性として広げる（スプレッド）。className は最後に書いて、上書きされないようにする。
    return <button type="button" {...props} className={className} />;
}
