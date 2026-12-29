// コマンドの引数を読む部品（cli.mts の入口とは別のファイルにして、テストから読み込んでも、コマンドが動き出さないようにする）。

// コマンドの引数（--report a.json --pr 3 など）を { report: 'a.json', pr: '3' } の表にする。-- で始まらないものは読み飛ばす。
// string[] は文字の並びの型。Record<string, string | undefined> は、「名前: 文字か無い」の表の型。
export function parseArgs(argv: string[]): Record<string, string | undefined> {
    const out: Record<string, string | undefined> = {};
    for (let i = 0; i < argv.length; i++) {
        // argv[i] は、型の上では「無いかもしれない」ので、arg?.startsWith のように ?. で呼ぶ。
        const arg = argv[i];
        // startsWith('--') は「-- で始まるか」。slice(2) で先頭の -- を取り除く。値の分も 1 つ進める。
        if (arg?.startsWith('--')) {
            out[arg.slice(2)] = argv[i + 1];
            i++;
        }
    }
    return out;
}
