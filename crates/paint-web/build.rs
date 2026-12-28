//! web/dist（vp build の出力）の全ファイルを、$OUT_DIR/embedded.rs の表（道とバイトの組）にする。
//! dist が無ければ空の表にする（Node が無い環境でも cargo build は通る）。外のクレートも Node も呼ばない。
// //! は、ファイル全体の説明（ドキュメントコメント）。build.rs は、cargo が paint-web をコンパイルする前に 1 回動くプログラム。出力は OUT_DIR（cargo が決める作業用のフォルダ）に置く。
// std::env は、環境変数を読む道具。cargo が CARGO_MANIFEST_DIR（このクレートのフォルダ）や OUT_DIR を環境変数で渡してくれる。
use std::env;
// std::fs は、ファイルとフォルダを読み書きする道具。
use std::fs;
// std::io は、入出力。io::Result<T> は、成功なら T、失敗なら io::Error。
use std::io;
// Path は借りた場所、PathBuf は持ち主のいる場所（String と &str の関係と同じ）。{ } で 2 つまとめて読み込む。
use std::path::{Path, PathBuf};

// main が io::Result<()> を返すと、? で失敗したときに、build.rs が失敗（cargo build が止まる）になる。() は「成功しても返す値は無い」。
fn main() -> io::Result<()> {
    // env::var(名前) は Result<String, VarError>。map_err(io::Error::other) は、エラーの型を io::Error に変える。? は、Err ならその場で関数を抜けてエラーを返す。PathBuf::from(文字) は、文字から場所を作る。
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(io::Error::other)?);
    let out = PathBuf::from(env::var("OUT_DIR").map_err(io::Error::other)?);
    // join は、場所をつなぐ。.. は 1 つ上のフォルダ。web/dist は、crates/paint-web から見て ../../web/dist。
    let dist = manifest.join("../../web/dist");
    // let mut は、あとで変えられる名前。collect は下の関数。sort() は、道を文字の順に並べる（並びを毎回同じにして、ビルドの結果を変えない）。
    let mut names = collect(&dist, "")?;
    names.sort();
    // iter() で順に見て、map(|name| ...) で 1 行の Rust のコード（文字）に変え、collect() で 1 つの String につなげる。
    // {name:?} は、Debug の形（"..." で囲み、中の記号をエスケープした文字）で入れる。{:?} は、後ろに並べた値を同じ形で入れる。trim_start_matches('/') は、先頭の / を外す。
    let rows: String = names
        .iter()
        .map(|name| {
            let file = dist.join(name.trim_start_matches('/'));
            format!(
                "    ({name:?}, include_bytes!({:?}) as &[u8]),\n",
                file.display().to_string()
            )
        })
        .collect();

    // println! で cargo: から始まる行を出すと、cargo への指示になる。rerun-if-changed は、このファイルかフォルダが新しくなったときだけ、build.rs をもう一度動かす指示。
    // println!("cargo:warning=文") は、cargo build の出力に、警告として文を出す指示。dist が空か無いときだけ出す（画面が埋め込まれないことに気づけるように）。
    // dist が無いと、rerun-if-changed の道が「無い」ので、cargo は毎回 build.rs を動かし直す。vp build で dist ができると、dist の更新時刻が新しいので、次の cargo build で表が作り直され、画面が埋め込まれる。mv や cp -a などで古い更新時刻のまま dist を戻したときは、touch web/dist をしてから cargo build する。
    if names.is_empty() {
        println!(
            "cargo:warning=web/dist が空か、ありません。画面は埋め込まれません（web/ で vp build してから cargo build をやり直してください）"
        );
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", dist.display());
    // fs::write は、ファイルに書く。最後の式（; が無い）の結果が、そのまま main の戻り値になる。生成した表は、assets.rs が include! で読む。
    fs::write(out.join("embedded.rs"), format!("&[\n{rows}]\n"))
}

/// dir の下の普通のファイルを、「/」で始まる道にして集める。シンボリックリンクは辿らない（dist の外のファイルを入れない）。
// 自分を呼ぶ関数（再帰）で、フォルダの中のフォルダも見る。Vec<String> は、文字の並び。
fn collect(dir: &Path, prefix: &str) -> io::Result<Vec<String>> {
    // let Ok(値) = 式 else { } は、Ok のときだけ先に進む。読めない（dist が無い）ときは、空の並びを返す。
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry?;
        // file_type() は、リンクを辿らずに種類を見る。リンクは、is_dir も is_file も false になるので、どちらの枠にも入らない。
        let kind = entry.file_type()?;
        let name = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        if kind.is_dir() {
            // extend は、別の並びの要素を全部足す。
            names.extend(collect(&entry.path(), &name)?);
        } else if kind.is_file() {
            names.push(name);
        }
    }

    Ok(names)
}
