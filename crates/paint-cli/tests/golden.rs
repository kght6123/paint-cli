// ゴールデン画像（見本の絵）との比較（ハーネス設計 §4・§8）。
// tests/golden/<名前>/ に、input.png（入力）・ops.ndjson（操作列）・expected.png（見本）を置く。
// 本物の paint で init → apply → export を動かし、書き出した絵を見本と、画素ごと・チャンネル（R・G・B・A）ごとに比べる。
// このファイルの全部を mod golden に入れる。cargo のテスト名は golden::名前 になり、check.sh の cargo test の段は --skip golden:: で全部を除く（最後の段で1回だけ流すため）。
// mod 名前 { ... } は、中の項目に名前の道（golden::）を付けるまとまり。テストの名前は golden::関数名 になる。中から外の名前を使うときは use や super::（1つ上）が要るが、このファイルは全部が中に入るので要らない。
mod golden {
    // use a::{B, C}; は、同じ場所（a）から B と C の2つの名前をまとめて読む書き方。
    // BTreeMap は「名前 → 値」の表で、名前の順に並ぶ。BTreeSet は「重ならない名前の集まり」で、これも順に並ぶ。順が決まっているので、食い違いの出る順番がいつも同じになる。
    use std::collections::{BTreeMap, BTreeSet};
    // fmt は、値を文字にして見せる仕組み（Display・Debug）の置き場。fmt::Display を実装すると、{} で文字にできる。
    use std::fmt;
    // fs は、ファイルとフォルダを読み書きする標準の部品。
    use std::fs;
    // Path は、ファイルの場所を借りて見る型（&Path）。PathBuf は、持ち主になれる場所の型（組み立てて持っておく）。
    use std::path::{Path, PathBuf};
    // Command は、別のプログラム（ここでは paint）を動かす型。
    use std::process::Command;

    // 見本との違いを許す幅。設計書 §4 のリプレイ合格基準「各ch ±1 以内」。
    // const は、決して変わらない値。名前は大文字で書く。u8 は 0〜255 の整数。設計書の「各チャンネル ±1 以内」の 1。
    const TOLERANCE: u8 = 1;

    // チャンネルの名前。画素は R・G・B・A の順に4バイト。
    // [char; 4] は、char（1文字）が4つの配列。'R' のように、1文字は ' ' で囲む（文字列は " "）。画素の4バイトの順番と同じ。
    const CHANNELS: [char; 4] = ['R', 'G', 'B', 'A'];

    // 1つの見本のフォルダの中のファイル名。
    // &str は、文字列の借り物。const の文字列は、プログラムの中にずっとある。
    const EXPECTED_FILE: &str = "expected.png";
    const INPUT_FILE: &str = "input.png";
    const OPS_FILE: &str = "ops.ndjson";
    // 落ちたときに書き出す絵と説明のファイル名。出力（actual.png）は、run_case が書く out.png のコピー。
    const ACTUAL_FILE: &str = "actual.png";
    const DIFF_FILE: &str = "diff.png";
    const PROBLEM_FILE: &str = "problem.txt";
    const OUTPUT_FILE: &str = "out.png";

    // 差分の絵の色。差のある画素は赤、差の無い画素は薄い灰色。
    const DIFF_COLOR: [u8; 4] = [255, 0, 0, 255];
    const SAME_COLOR: [u8; 4] = [230, 230, 230, 255];

    // 落ちたときの絵を書き出す場所を決める環境変数（CI が決める）。無ければ何も書かない。
    // DIFF_COLOR と SAME_COLOR（上）の [u8; 4] は、u8 が4つの配列。1画素の R・G・B・A。
    const REPORT_DIR_ENV: &str = "PAINT_GOLDEN_REPORT_DIR";

    // 画素を並べた絵。pixels は1画素4バイトの RGBA（straight alpha、8bit）。
    // struct は、いくつかの値を1つにまとめる型。ここでは幅・高さ・画素の並び。
    struct Image {
        width: u32,
        height: u32,
        // Vec<u8> は、u8（1バイト）を並べた、長さを変えられる並び。
        pixels: Vec<u8>,
    }

    // 見つけた食い違い。
    // #[derive(...)] は、決まった機能を自動で作る指示。Debug は {:?} で中身を見せる機能、PartialEq は == で比べる機能。assert_eq! で比べて、落ちたときに中身を見せるために要る。
    #[derive(Debug, PartialEq)]
    // enum は「いくつかの形のうちどれか」を表す型。Problem は、食い違いの4つの形のどれか。
    enum Problem {
        // 見本はあるが、出力が出ない（操作列 ops.ndjson が無い）。
        // 形は値を持てる。OnlyExpected(String) は、名前（String）を1つ持つ形。
        OnlyExpected(String),
        // 出力は出るが、見本 expected.png が無い。
        OnlyActual(String),
        // 絵の大きさが違う。
        // 形は名前つきの値（struct と同じ書き方）も持てる。
        SizeDiffers {
            name: String,
            // (u32, u32) は、2つの値の組（タプル）。ここでは（幅, 高さ）。first.0 のように、番号で取り出す。
            expected: (u32, u32),
            actual: (u32, u32),
        },
        // 許す幅を超えた違いがある。count は幅を超えたチャンネルの数、max は最大の差、first は最初の場所（x, y, チャンネル）。
        PixelsDiffer {
            name: String,
            count: usize,
            max: u8,
            // 3つの値の組。（x, y, チャンネルの文字）。
            first: (u32, u32, char),
        },
    }

    // テスト用の一時フォルダ。Drop で片付ける。
    // 一時フォルダの場所を持つだけの型。下の impl Drop で、使い終わったら消す。
    struct TempDir {
        path: PathBuf,
    }

    // impl 型 for 型 は、「この型に、この機能を足す」書き方。Display を足すと、Problem を {} で文字にできる（to_string() も使える）。
    impl fmt::Display for Problem {
        // &self は、呼ばれた値を借りる（読むだけ）。f は、文字を書き込む先。&mut は「書き換える借り方」。
        fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
            // match は、形ごとに処理を分ける。全部の形を書かないとコンパイルできないので、足した形の書き忘れに気づける。
            match self {
                // 形の名前に続けて ( ) で値を取り出して、name という名前で使う。=> の右が、その形のときの処理。
                Problem::OnlyExpected(name) => {
                    // write! は、文字を f に書き込むマクロ。"{name}" のように { } の中に変数の名前を書くと、その値が入る。{OPS_FILE} のように定数も書ける。
                    write!(
                        f,
                        "{name}: 見本だけあります（操作列 {OPS_FILE} がありません）"
                    )
                }
                Problem::OnlyActual(name) => {
                    write!(
                        f,
                        "{name}: 出力だけあります（見本 {EXPECTED_FILE} がありません）"
                    )
                }
                // { name, expected, actual } のように、名前つきの値を、同じ名前の変数で取り出す。
                Problem::SizeDiffers {
                    name,
                    expected,
                    actual,
                } => write!(
                    f,
                    // 空の { } は、後ろに並べた値を順に入れる。
                    "{name}: 大きさが違います（見本 {}×{}、出力 {}×{}）",
                    expected.0, expected.1, actual.0, actual.1
                ),
                Problem::PixelsDiffer {
                    name,
                    count,
                    max,
                    first,
                } => write!(
                    f,
                    "{name}: ±{TOLERANCE} を超える違いが {count} チャンネルあります（最大 {max}、最初は x={} y={} の {}）",
                    first.0, first.1, first.2
                ),
            }
        }
    }

    impl Problem {
        // どの見本の食い違いか（見本のフォルダの名前）。
        // -> &str は、借り物の文字を返す（&self から借りているので、Problem が生きている間だけ使える）。
        fn name(&self) -> &str {
            match self {
                // | は、2つの形をまとめて、同じ処理にする書き方（or パターン）。どちらも name を取り出すので、1つの腕で書ける。
                Problem::OnlyExpected(name) | Problem::OnlyActual(name) => name,
                // { name, .. } の .. は、「残りの項目は使わない」。
                Problem::SizeDiffers { name, .. } | Problem::PixelsDiffer { name, .. } => name,
            }
        }
    }

    impl TempDir {
        // Self は、impl している型そのもの（ここでは TempDir）。new は、型の値を作る関数の習慣の名前。
        fn new(label: &str) -> Self {
            let path =
            // temp_dir() は、OS の一時フォルダ。process::id() は、いま動いているプログラムの番号。同時に動くほかのテストと、フォルダの名前が重ならないようにする。format! は、文字を組み立てるマクロ。
            std::env::temp_dir().join(format!("paint-golden-{label}-{}", std::process::id()));
            // let _ = ... は、結果（Result）を使わずに捨てる書き方。前の残りを消すだけで、無くても困らないので、失敗は無視する。
            let _ = fs::remove_dir_all(&path);
            // unwrap_or_else(|error| ...) は、失敗（Err）のときだけ、| | の中の引数でクロージャ（その場で書く無名関数）を動かす。panic! で、説明つきでテストを落とす。テストの外の補助関数では expect を使えないので、この形にしている。
            fs::create_dir_all(&path).unwrap_or_else(|error| panic!("作れません: {error}"));
            // Self { path } は、フィールドと同じ名前の変数を、そのまま入れる略記（path: path と同じ）。
            Self { path }
        }
    }

    // Drop は、値が使われなくなったときに自動で動く処理。TempDir がテストの終わりで消えると、一時フォルダも消える。
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    // 2枚の絵を比べる。大きさが違う、または1チャンネルでも幅を超えて違えば、その食い違いを返す。
    // &Image は、Image を借りる（持ち主は変わらず、読むだけ）。Option<Problem> は、食い違いがあれば Some(Problem)、無ければ None。
    fn compare_images(name: &str, expected: &Image, actual: &Image) -> Option<Problem> {
        // タプルどうしは == で比べられる。幅と高さが両方同じなら true。
        let same_size = (expected.width, expected.height) == (actual.width, actual.height);
        // mut は、あとで値を変えてよい印。無いと変えられない。数の型は、使い方から決まる（ここでは usize）。
        let mut count = 0;
        let mut max = 0;
        // None は「まだ無い」。見つけたら Some(番号) にする。型は、あとの使い方から決まる。
        let mut first = None;

        // ! は「でない」。大きさが違えば、画素を見ずに、ここで返す。
        if !same_size {
            // return は、関数をその場で抜けて値を返す。
            return Some(Problem::SizeDiffers {
                // &str（借り物）から String（持ち主つきの文字列）を作る。形の中に持たせるには、持ち主つきが要る。
                name: name.to_string(),
                expected: (expected.width, expected.height),
                actual: (actual.width, actual.height),
            });
        }
        // iter() は、並びの値を順に借りる。zip は、2つの並びを同じ番号どうしで組にする。enumerate は、番号をつける。(index, (want, got)) は、組を3つの名前にほどいて受け取る書き方。
        for (index, (want, got)) in expected.pixels.iter().zip(&actual.pixels).enumerate() {
            // abs_diff は、2つの数の差（大きいほうから小さいほうを引いた値）。引き算の負けを気にしなくてよい。*got は、借りている値の中身を取り出す。
            let diff = want.abs_diff(*got);
            if diff > TOLERANCE {
                count += 1;
                // x.max(y) は、大きいほうの値。ここでは、これまでの最大の差を更新する。
                max = max.max(diff);
                // Option の or は、すでに Some ならそのまま、None なら右の値にする。つまり「最初に見つけた番号」だけが残る。
                first = first.or(Some(index));
            }
        }

        // Option の map は、Some のときだけ中の値を変えて、None はそのまま。食い違いが無ければ None が返る。|index| { ... } はクロージャ。
        first.map(|index| {
            // index は「バイトの番号」。4バイトで1画素なので、4で割ると画素の番号。try_from は、入りきるときだけ Ok の変換。unwrap_or(値) は、失敗のときの代わりの値。
            let pixel = u32::try_from(index / 4).unwrap_or(u32::MAX);
            Problem::PixelsDiffer {
                name: name.to_string(),
                count,
                max,
                // 場所は、幅で割った余りが x、商が y。チャンネルは、4で割った余りで、CHANNELS から選ぶ。% は余り、/ は整数の割り算（切り捨て）。
                first: (
                    pixel % expected.width,
                    pixel / expected.width,
                    CHANNELS[index % 4],
                ),
            }
        })
    }

    // 見本の一式と出力の一式を、名前で突き合わせる。どちらかだけにある名前と、絵の違いを、名前順に返す。
    fn compare_sets(
        // BTreeMap<キー, 値> は表。ここでは、見本の名前 → 絵。
        expected: &BTreeMap<String, Image>,
        actual: &BTreeMap<String, Image>,
    ) -> Vec<Problem> {
        // keys() は表の名前の並び。chain は2つの並びをつなぐ。collect() は、並びを集めて別の入れ物（ここでは BTreeSet）にする。集まりなので、両方にある名前は1つにまとまる。: の後ろの型は、collect に「何に集めるか」を教える。
        let names: BTreeSet<&String> = expected.keys().chain(actual.keys()).collect();

        names
            .into_iter()
            // filter_map は、クロージャが Some を返したものだけを集める（None は捨てる）。get(名前) は、表から値を探して Option で返す。2つの Option をタプルにして match すると、4つの組み合わせを書き分けられる。
            .filter_map(|name| match (expected.get(name), actual.get(name)) {
                // 両方にあれば、絵を比べる。
                (Some(want), Some(got)) => compare_images(name, want, got),
                // _ は「使わない値」。見本だけあれば OnlyExpected。clone() は、値の複製。
                (Some(_), None) => Some(Problem::OnlyExpected(name.clone())),
                (None, Some(_)) => Some(Problem::OnlyActual(name.clone())),
                (None, None) => None,
            })
            .collect()
    }

    // PNG を読む。RGBA の 8bit でなければ断る（見本も出力も paint が書く形）。
    // Result<成功の型, 失敗の型>。失敗は、人が読める文（String）にして返す。
    fn read_png(path: &Path) -> Result<Image, String> {
        let file = fs::File::open(path)
            // map_err は、Err のときだけ中のエラーを別のもの（ここでは説明つきの文）に変える。? は、Err ならその場で関数を抜けて Err を返し、Ok なら中の値を取り出す。display() は、場所を文字にして見せる。
            .map_err(|error| format!("{} を開けません: {error}", path.display()))?;
        // png クレートの読み手。BufReader は、まとめて読んで速くする包み。読み方は、e2e.rs の read_png と同じ。
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .map_err(|error| format!("{} を PNG として読めません: {error}", path.display()))?;
        // vec![0; n] は、0 を n 個並べた Vec を作るマクロ。n は、PNG を読むのに要る大きさ。ok_or("...") は、Option の None を Err に変える。
        let mut buffer = vec![
            0;
            reader
                .output_buffer_size()
                .ok_or("大きさを数えられません")?
        ];
        let info = reader
            .next_frame(&mut buffer)
            .map_err(|error| format!("{} の画素を読めません: {error}", path.display()))?;

        // || は「または」。RGBA の8bit でなければ、断る。
        if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
            return Err(format!("{} は RGBA の 8bit ではありません", path.display()));
        }
        // truncate(n) は、先頭の n 個だけ残す。
        buffer.truncate(info.buffer_size());

        // Ok(値) で成功を返す。最後の式に ; が無いと、それが関数の返す値になる。
        Ok(Image {
            width: info.width,
            height: info.height,
            pixels: buffer,
        })
    }

    // dir の直下のフォルダの名前を、名前順に返す。dir が無ければ空（見本が0個）。
    // フォルダの直下にあるフォルダの名前を集める。
    fn case_names(dir: &Path) -> Result<Vec<String>, String> {
        let mut names = Vec::new();
        // is_dir() は、フォルダかどうか。フォルダが無いときは、見本が0個として、空を返す。
        if !dir.is_dir() {
            return Ok(names);
        }
        // for は、並びの値を1つずつ取り出して繰り返す。read_dir は、フォルダの中身の並び（1つずつが Result）。
        for entry in
            fs::read_dir(dir).map_err(|error| format!("{} を読めません: {error}", dir.display()))?
        {
            let entry =
                entry.map_err(|error| format!("{} を読めません: {error}", dir.display()))?;
            if entry.path().is_dir() {
                // push は、並びの末尾に足す。file_name() は OS の文字なので、to_string_lossy で文字にし（読めない文字は ? に置き換える）、into_owned で持ち主つきの String にする。
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        // sort() は、並びを小さい順（文字なら辞書順）に並べ替える。見る順番を決めておく。
        names.sort();
        Ok(names)
    }

    // paint を case_dir（作業用のフォルダ）で動かす。失敗したら、標準エラーつきで Err。
    // &[&Path] は、Path の借り物の並び（スライス）を借りたもの。Result<(), String> の () は「値なし」。成功か失敗かだけを返す。
    fn run_paint(work: &Path, args: &[&Path]) -> Result<(), String> {
        // env!("...") は、ビルドのときに環境変数を読むマクロ。cargo が、作った paint の場所を入れてくれる。
        let output = Command::new(env!("CARGO_BIN_EXE_paint"))
            .args(args)
            // current_dir は、動かすときの「いまのフォルダ」。作業フォルダの中に .paint ができる。
            .current_dir(work)
            .output()
            .map_err(|error| format!("paint を起動できません: {error}"))?;

        // 終了コードが 0（成功）か。
        if output.status.success() {
            return Ok(());
        }
        Err(format!(
            // {:?} は、Debug の形で見せる（並びの中身を全部見せる）。
            "paint {args:?} が失敗しました: {}",
            String::from_utf8_lossy(&output.stderr)
        ))
    }

    // 1つの見本の操作列を、空の作業フォルダで動かして、書き出した絵を返す。
    fn run_case(case: &Path, work: &Path) -> Result<Image, String> {
        fs::create_dir_all(work)
            .map_err(|error| format!("{} を作れません: {error}", work.display()))?;
        let input = case.join(INPUT_FILE);
        let ops = case.join(OPS_FILE);
        // Path::new は、文字から Path を作る（コピーせず、借りる）。
        let out = Path::new(OUTPUT_FILE);

        // paint init --from <入力> と同じ。? で、失敗ならここで Err を返して止める。&[...] は、並びを借りる。
        run_paint(work, &[Path::new("init"), Path::new("--from"), &input])?;
        // paint apply <操作列> と同じ。全部成功か、全部なしで動く。
        run_paint(work, &[Path::new("apply"), &ops])?;
        // paint export out.png と同じ。sRGB 8bit の PNG を書く。
        run_paint(work, &[Path::new("export"), out])?;

        read_png(&work.join(out))
    }

    // golden の下の見本を全部、操作列から作り直して見本と比べる。見本が0個なら、食い違いは無し。
    // この部品が、全体の流れ。見本のフォルダごとに、見本を読み、操作列があれば動かして、最後に突き合わせる。Err は、paint が動かないなど、比べられなかったとき。
    fn check_golden(golden: &Path, work: &Path) -> Result<Vec<Problem>, String> {
        // 型は書かなくてよい。あとで insert する値から、BTreeMap<String, Image> と決まる。
        let mut expected = BTreeMap::new();
        let mut actual = BTreeMap::new();
        // 不完全なフォルダの名前を集める。Vec は、あとで push で足していく並び（型は、push する String から決まる）。
        let mut incomplete = Vec::new();

        for name in case_names(golden)? {
            let case = golden.join(&name);
            // expected.png も ops.ndjson も無いフォルダ（input.png だけ、空など）は、見本として不完全。黙って通さない。
            if !case.join(EXPECTED_FILE).is_file() && !case.join(OPS_FILE).is_file() {
                // push は、並びの末尾に足す。name.clone() は、name の複製（name は、このあとも使うので、持ち主を渡さない）。
                incomplete.push(name.clone());
            }
            if case.join(EXPECTED_FILE).is_file() {
                // insert(名前, 値) は、表に足す。join は、場所をつなぐ（フォルダ / ファイル名）。is_file() は、ファイルがあるか。
                expected.insert(name.clone(), read_png(&case.join(EXPECTED_FILE))?);
            }
            if case.join(OPS_FILE).is_file() {
                actual.insert(name.clone(), run_case(&case, &work.join(&name))?);
            }
        }

        // is_empty() は、並びが空か。! で「空でない」。1つでもあれば、比べずに Err を返す。
        if !incomplete.is_empty() {
            return Err(format!(
                "見本のフォルダとして不完全です（{EXPECTED_FILE} も {OPS_FILE} もありません）: {}",
                // join は、文字の並びを、間に「、」をはさんでつなぐ。format! の {EXPECTED_FILE} のように、定数の名前も { } に書ける。
                incomplete.join("、")
            ));
        }

        Ok(compare_sets(&expected, &actual))
    }

    // 食い違いを1行ずつの文にする。
    // 食い違いを、1行ずつの文にして、改行でつなぐ。落ちたときの説明に使う。
    fn describe(problems: &[Problem]) -> String {
        problems
            .iter()
            // Problem::to_string は、関数の名前をそのまま渡す書き方（|p| p.to_string() と同じ）。to_string は、Display を足したので使える。
            .map(Problem::to_string)
            // ::<型> は、collect に「何に集めるか」を教える書き方。Vec<_> の _ は「中の型は任せる」。
            .collect::<Vec<_>>()
            // join は、文字の並びを、間に文字をはさんでつなぐ。\n は改行。
            .join("\n")
    }

    // 見本と出力の差の絵。許す幅（TOLERANCE）を超えるチャンネルのある画素は赤、それ以外は薄い灰色。大きさが違えば比べられないので None。
    fn diff_image(expected: &Image, actual: &Image) -> Option<Image> {
        // 幅と高さの組どうしを比べる（compare_images と同じ）。
        let same_size = (expected.width, expected.height) == (actual.width, actual.height);
        // 大きさが違えば、画素が対応しないので、差分の絵は作れない。None を返して抜ける。
        if !same_size {
            return None;
        }
        // as_chunks::<4>() は、並びを4個ずつの配列（1画素 = R・G・B・A）に区切る。.0 は、区切った配列の並び（端数は .1）。
        let pixels = expected
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(actual.pixels.as_chunks::<4>().0)
            // flat_map は、1つずつ並び（ここでは4バイトの配列）に変えて、全部を1本の並びにつなぐ。(want, got) は、見本の画素と出力の画素の組。
            .flat_map(|(want, got)| {
                // any(条件) は、1つでも条件に合えば true。1チャンネルでも許す幅を超えれば、その画素は「違う」。*b は、借りている値の中身。
                let differs = want
                    .iter()
                    .zip(got)
                    .any(|(a, b)| a.abs_diff(*b) > TOLERANCE);
                // if ... { 値 } else { 値 } は、値を返す式。違えば赤、同じなら灰色の4バイト。
                if differs { DIFF_COLOR } else { SAME_COLOR }
            })
            // collect() は、並びを集める。pixels の型は、下の Image の項目（Vec<u8>）から決まる。
            .collect();

        // Some(値) は「ある」。
        Some(Image {
            width: expected.width,
            height: expected.height,
            pixels,
        })
    }

    // from があれば to へコピーする。無ければ何もしない。
    fn copy_if_exists(from: &Path, to: &Path) -> Result<(), String> {
        // is_file() は、ファイルがあるか。
        if from.is_file() {
            // fs::copy は、ファイルをコピーする（中身は同じ）。map_err と ? は、失敗を説明の文にして、その場で返す書き方（read_png と同じ）。
            fs::copy(from, to)
                .map_err(|error| format!("{} を写せません: {error}", from.display()))?;
        }
        // Ok(()) は「成功で、返す値は無い」。
        Ok(())
    }

    // 落ちた見本ごとに、out/<名前>/ へ、見本（expected.png）・出力（actual.png）・差分（diff.png）・説明（problem.txt）を書く。
    // 有るものだけ書く（片方しか無い名前、大きさが違う名前は、差分を書かない）。食い違いが無ければ、out も作らない。
    fn save_failures(
        problems: &[Problem],
        golden: &Path,
        work: &Path,
        out: &Path,
    ) -> Result<(), String> {
        // for 名前 in 並び は、1つずつ取り出して繰り返す。problems は &[Problem]（借りた並び）なので、problem も借り物（&Problem）。食い違いが無ければ、1回も回らず、out は作られない。
        for problem in problems {
            // 見本のフォルダの名前。見本（golden/名前/expected.png）と、出力（work/名前/out.png。run_case が書いたもの）の場所と、書き出す先（out/名前）。
            let name = problem.name();
            let expected = golden.join(name).join(EXPECTED_FILE);
            let actual = work.join(name).join(OUTPUT_FILE);
            let dir = out.join(name);
            // create_dir_all は、途中のフォルダも含めて作る（あっても失敗にしない）。
            fs::create_dir_all(&dir)
                .map_err(|error| format!("{} を作れません: {error}", dir.display()))?;
            // fs::write(場所, 中身) は、ファイルに書く。to_string() は、Display で作った説明の文（describe と同じ文）。
            fs::write(dir.join(PROBLEM_FILE), problem.to_string())
                .map_err(|error| format!("{} を書けません: {error}", dir.display()))?;
            // 見本と出力は、有れば、そのままコピーする。
            copy_if_exists(&expected, &dir.join(EXPECTED_FILE))?;
            copy_if_exists(&actual, &dir.join(ACTUAL_FILE))?;
            // && は「かつ」。両方あるときだけ、差分の絵を作る。大きさが違えば diff_image が None なので、何も書かない。
            if expected.is_file() && actual.is_file() {
                let diff = diff_image(&read_png(&expected)?, &read_png(&actual)?);
                // if let Some(image) = 値 は、Some のときだけ中身を取り出して実行する。
                if let Some(image) = diff {
                    write_png(&dir.join(DIFF_FILE), &image);
                }
            }
        }
        Ok(())
    }

    // 全チャンネルが同じ値の絵（比べるテスト用）。
    // [u8; 4] は、u8 が4つの配列。1画素の R・G・B・A。
    fn flat(width: u32, height: u32, rgba: [u8; 4]) -> Image {
        Image {
            width,
            height,
            // repeat(n) は、並びを n 回くり返してつなげる。全画素が同じ色の並びができる。
            pixels: rgba.repeat(usize::try_from(width * height).unwrap_or(0)),
        }
    }

    // 1チャンネルだけ差をつけた絵。channel は 0〜3（R・G・B・A）、delta は足す量。
    // i16 は、負の数も持てる整数。差（delta）に使う。
    fn nudged(image: &Image, pixel: usize, channel: usize, delta: i16) -> Image {
        // clone() で並びを複製する。元の絵は変えない。
        let mut pixels = image.pixels.clone();
        let index = pixel * 4 + channel;
        // pixels[index] は、並びの index 番目。i16::from は、小さい整数から大きい整数への、失敗しない変換。足した結果が 0〜255 に収まらなければ、u8::MAX（255）にする。
        pixels[index] = u8::try_from(i16::from(pixels[index]) + delta).unwrap_or(u8::MAX);
        Image {
            width: image.width,
            height: image.height,
            pixels,
        }
    }

    // 1つ名前をつけた1枚の集まり。
    fn one(name: &str, image: Image) -> BTreeMap<String, Image> {
        // BTreeMap::from([...]) は、(名前, 値) の組の配列から表を作る。
        BTreeMap::from([(name.to_string(), image)])
    }

    // 見本のフォルダを作る。2×2 の灰色の入力を、全面を赤で塗る操作列で塗ると、全画素が (255, 0, 0, 255) になる。expected があれば、その絵を見本として置く。ops が false なら操作列は置かない。
    // Option<&Image> は、見本の絵を置くなら Some(&絵)、置かないなら None。
    fn write_case(golden: &Path, name: &str, expected: Option<&Image>, ops: bool) {
        let case = golden.join(name);
        fs::create_dir_all(&case).unwrap_or_else(|error| panic!("作れません: {error}"));
        write_png(&case.join(INPUT_FILE), &flat(2, 2, [10, 20, 30, 255]));
        if ops {
            // r##"..."## は、中の " や # をそのまま書ける文字列（raw string）。1行が1つの操作の JSON（NDJSON）。
            let text = r##"{"op":"region_add","region":{"id":"r1","polygon":[[0,0],[2,0],[2,2],[0,2]],"feather":0}}
{"op":"fill","region":"r1","color":"#ff0000"}
"##;
            fs::write(case.join(OPS_FILE), text)
                .unwrap_or_else(|error| panic!("書けません: {error}"));
        }
        // if let 形 = 値 { } は、形が合うときだけ、中身を取り出して実行する。ここでは、Some のときだけ見本を置く。
        if let Some(image) = expected {
            write_png(&case.join(EXPECTED_FILE), image);
        }
    }

    // 絵を PNG として書く。
    fn write_png(path: &Path, image: &Image) {
        let file = fs::File::create(path).unwrap_or_else(|error| panic!("作れません: {error}"));
        // PNG を書く側。色の種類（RGBA）と深さ（8bit）を決めてから、ヘッダ、画素の順に書く。
        let mut encoder = png::Encoder::new(file, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .unwrap_or_else(|error| panic!("ヘッダを書けません: {error}"));
        writer
            .write_image_data(&image.pixels)
            .unwrap_or_else(|error| panic!("画素を書けません: {error}"));
    }

    // #[test] は、cargo test が動かす関数の印。名前は日本語で書く。
    // 本物の見本（tests/golden/<名前>/expected.png）の、(x, y) の画素 [R, G, B, A]。
    // 戻り値の [u8; 4] は、u8 が4つの配列（R・G・B・A）。配列どうしは == や assert_eq! で、中身を順に比べられる。
    fn golden_pixel(name: &str, x: u32, y: u32) -> [u8; 4] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            // join を続けて書くと、場所を順につなげる（.. は1つ上のフォルダ）。CARGO_MANIFEST_DIR は paint-cli の Cargo.toml があるフォルダなので、../../ でリポジトリの一番上。
            .join("../../tests/golden")
            .join(name)
            .join(EXPECTED_FILE);
        // read_png は Result を返す。Err のときは、その文でテストを落とす（テストの外の補助関数では expect を使えないので、unwrap_or_else と panic!）。
        let image = read_png(&path).unwrap_or_else(|message| panic!("{message}"));
        // 画素の番号 = 行 * 幅 + 列。1画素が4バイトなので 4 倍すると、並びの中の位置になる。usize は、並びの番号に使う整数。
        let start = usize::try_from((y * image.width + x) * 4).unwrap_or(usize::MAX);

        [
            // pixels[番号] は、並びの番号の位置の値（範囲の外なら、テストが落ちる）。start から4つが R・G・B・A。
            image.pixels[start],
            image.pixels[start + 1],
            image.pixels[start + 2],
            image.pixels[start + 3],
        ]
    }

    // 4つのチャンネルが、どれも TOLERANCE 以内で合うか。
    // 配列を値のまま受け取る（u8 の4つ配列は小さいので、コピーされる）。
    fn near(actual: [u8; 4], want: [u8; 4]) -> bool {
        actual
            .iter()
            // zip は、2つの並びを同じ番号どうしで組にする。配列は、そのまま zip に渡せる。
            .zip(want)
            // all(条件) は、全部が条件を満たすとき true（1つでも外れたら false）。|(got, want)| は、組をほどいて受け取るクロージャ。
            .all(|(got, want)| got.abs_diff(want) <= TOLERANCE)
    }

    #[test]
    fn 同じ絵は一致する() {
        let image = flat(3, 2, [10, 20, 30, 255]);

        assert_eq!(compare_images("a", &image, &image), None);
    }

    #[test]
    fn 各チャンネルの差が1以内なら一致する() {
        // 255 だと +1 が飽和して差が 0 になり、A の境界を確かめられない。どのチャンネルも ±1 できる値にする。
        let base = flat(3, 2, [10, 20, 30, 254]);

        // 0..4 は、0 から 3 までの範囲（4 は入らない）。R・G・B・A を1つずつ試す。
        for channel in 0..4 {
            // 配列を1つずつ取り出す。-1 と +1 の両方が、許す幅に入ることを確かめる。
            for delta in [-1, 1] {
                let near = nudged(&base, 4, channel, delta);

                // 本当に 1 だけ違う絵になっていること（飽和して同じ絵になっていないこと）。
                // assert_ne! は、左と右が等しくないことを確かめる（assert_eq! の反対）。255 のチャンネルに +1 すると、飽和（255 のまま）して同じ絵になり、境界を確かめたことにならない。それを防ぐ。
                assert_ne!(near.pixels, base.pixels, "{channel} {delta}");

                // assert_eq!(左, 右, 説明) は、左と右が等しいことを確かめ、違えばテストを落とす。説明は、落ちたとき見える。
                assert_eq!(compare_images("a", &base, &near), None, "{channel} {delta}");
            }
        }
    }

    #[test]
    fn 差が2以上のチャンネルは食い違いとして場所と大きさを返す() {
        let base = flat(3, 2, [10, 20, 30, 128]);

        // CHANNELS の文字を、番号つきで1つずつ取り出す。
        for (channel, letter) in CHANNELS.iter().enumerate() {
            let far = nudged(&base, 4, channel, -2);

            // -2 した絵が、元の絵と本当に違うこと。
            assert_ne!(far.pixels, base.pixels);

            assert_eq!(
                compare_images("a", &base, &far),
                Some(Problem::PixelsDiffer {
                    name: "a".to_string(),
                    count: 1,
                    max: 2,
                    // *letter は、借りている文字の中身。
                    first: (1, 1, *letter),
                })
            );
        }
    }

    #[test]
    fn 食い違いは数と最大の差と最初の場所を返す() {
        let base = flat(2, 2, [100, 100, 100, 255]);
        let once = nudged(&base, 1, 2, 5);
        let twice = nudged(&once, 3, 0, -9);

        assert_eq!(
            compare_images("a", &base, &twice),
            Some(Problem::PixelsDiffer {
                name: "a".to_string(),
                count: 2,
                max: 9,
                first: (1, 0, 'B'),
            })
        );
    }

    #[test]
    fn 大きさが違えば画素を比べずに大きさの食い違いを返す() {
        let wide = flat(3, 2, [0, 0, 0, 0]);
        let tall = flat(2, 3, [0, 0, 0, 0]);

        assert_eq!(
            compare_images("a", &wide, &tall),
            Some(Problem::SizeDiffers {
                name: "a".to_string(),
                expected: (3, 2),
                actual: (2, 3),
            })
        );
    }

    #[test]
    fn 見本だけある名前は出力が無い食い違いになる() {
        let expected = one("circle", flat(1, 1, [0, 0, 0, 255]));

        assert_eq!(
            compare_sets(&expected, &BTreeMap::new()),
            vec![Problem::OnlyExpected("circle".to_string())]
        );
    }

    #[test]
    fn 出力だけある名前は見本が無い食い違いになる() {
        let actual = one("circle", flat(1, 1, [0, 0, 0, 255]));

        assert_eq!(
            compare_sets(&BTreeMap::new(), &actual),
            vec![Problem::OnlyActual("circle".to_string())]
        );
    }

    #[test]
    fn 名前が合った絵だけが比べられ_食い違いは名前順に並ぶ() {
        let mut expected = one("b", flat(1, 1, [0, 0, 0, 255]));
        expected.insert("a".to_string(), flat(1, 1, [0, 0, 0, 255]));
        expected.insert("c".to_string(), flat(1, 1, [0, 0, 0, 255]));
        let mut actual = one("b", flat(1, 1, [9, 0, 0, 255]));
        actual.insert("a".to_string(), flat(1, 1, [1, 0, 0, 255]));
        actual.insert("d".to_string(), flat(1, 1, [0, 0, 0, 255]));

        let problems = compare_sets(&expected, &actual);

        assert_eq!(problems.len(), 3, "{}", describe(&problems));
        // matches!(値, 形) は、形に合うかどうかを bool で返す。{ .. } は、中の値は見ない、という意味。problems[0] は、並びの 0 番目。
        assert!(matches!(problems[0], Problem::PixelsDiffer { .. }));
        assert_eq!(problems[1], Problem::OnlyExpected("c".to_string()));
        assert_eq!(problems[2], Problem::OnlyActual("d".to_string()));
    }

    #[test]
    fn 見本のフォルダが無くても空でも_食い違いは無い() {
        let temp = TempDir::new("none");
        let empty = temp.path.join("empty");
        fs::create_dir_all(&empty).unwrap_or_else(|error| panic!("作れません: {error}"));

        let missing = check_golden(&temp.path.join("missing"), &temp.path.join("work1"));
        let none = check_golden(&empty, &temp.path.join("work2"));

        // Ok(Vec::new()) は「成功で、食い違いが空」。Result も == で比べられる。
        assert_eq!(missing, Ok(Vec::new()));
        assert_eq!(none, Ok(Vec::new()));
    }

    #[test]
    fn 操作列を本物の_paint_で動かした絵が見本と一致すれば食い違いは無い() {
        let temp = TempDir::new("match");
        let golden = temp.path.join("golden");
        // 見本は、全面が (255, 0, 0, 255)。±1 までは許す（赤を 1 だけずらしてある）。
        write_case(&golden, "exact", Some(&flat(2, 2, [255, 0, 0, 255])), true);
        write_case(&golden, "near", Some(&flat(2, 2, [254, 1, 0, 254])), true);

        let problems = check_golden(&golden, &temp.path.join("work"));

        assert_eq!(problems, Ok(Vec::new()));
    }

    #[test]
    fn 見本と2以上違う出力は食い違いとして返る() {
        let temp = TempDir::new("differ");
        let golden = temp.path.join("golden");
        write_case(&golden, "far", Some(&flat(2, 2, [253, 0, 0, 255])), true);
        write_case(&golden, "size", Some(&flat(3, 2, [255, 0, 0, 255])), true);

        // unwrap_or_default() は、Err のとき、その型の初期値（空の Vec）にする。比べる側の assert_eq! で落ちるので、ここでは止めない。
        let problems = check_golden(&golden, &temp.path.join("work")).unwrap_or_default();

        assert_eq!(
            problems,
            vec![
                Problem::PixelsDiffer {
                    name: "far".to_string(),
                    count: 4,
                    max: 2,
                    first: (0, 0, 'R'),
                },
                Problem::SizeDiffers {
                    name: "size".to_string(),
                    expected: (3, 2),
                    actual: (2, 2),
                },
            ]
        );
    }

    #[test]
    fn 見本だけの名前と出力だけの名前がフォルダにあれば食い違いとして返る() {
        let temp = TempDir::new("sets");
        let golden = temp.path.join("golden");
        write_case(
            &golden,
            "no_ops",
            Some(&flat(2, 2, [255, 0, 0, 255])),
            false,
        );
        write_case(&golden, "no_expected", None, true);

        let problems = check_golden(&golden, &temp.path.join("work"));

        assert_eq!(
            problems,
            Ok(vec![
                Problem::OnlyActual("no_expected".to_string()),
                Problem::OnlyExpected("no_ops".to_string()),
            ])
        );
    }

    #[test]
    fn 見本のフォルダが入力の絵だけなら不完全として_err() {
        let temp = TempDir::new("incomplete");
        let golden = temp.path.join("golden");
        // input.png だけ（expected.png も ops.ndjson も無い）。空のフォルダも同じ。
        // write_case に None と false を渡すと、input.png だけのフォルダができる。
        write_case(&golden, "only_input", None, false);
        // 中身が空のフォルダも作る。
        fs::create_dir_all(golden.join("empty"))
            .unwrap_or_else(|error| panic!("作れません: {error}"));

        let result = check_golden(&golden, &temp.path.join("work"));

        assert!(
            // Err の文に、不完全なフォルダの名前が両方入っていること。&& は「かつ」。
            result
                .is_err_and(|message| message.contains("only_input") && message.contains("empty"))
        );
    }

    #[test]
    fn 操作列が失敗すれば_paint_のエラーつきで_err() {
        let temp = TempDir::new("broken");
        let golden = temp.path.join("golden");
        write_case(&golden, "bad", Some(&flat(2, 2, [255, 0, 0, 255])), true);
        fs::write(golden.join("bad").join(OPS_FILE), "{\"op\":\"nothing\"}\n")
            .unwrap_or_else(|error| panic!("書けません: {error}"));

        let result = check_golden(&golden, &temp.path.join("work"));

        // is_err_and(条件) は、Err で、かつ中身が条件を満たすとき true。contains は、文の中に含まれるか。
        assert!(result.is_err_and(|message| message.contains("apply")));
    }

    // 以下の「見本の数画素」のテストは、見本（expected.png）を、実装とは別に手で計算した値と比べる。見本が実装の出力の丸写しにならないようにするため。
    // 手計算の元: 入力は一色 (40, 90, 160, 255) か、x と y が増えるグラデーション（R = x*255/31、G = y*255/31、B = 128、整数の割り算）。範囲の中は塗った色が全部、外（半径 ceil(3σ) の外）は入力のまま。
    #[test]
    fn 四角の見本は中が塗った色で外が元の色で境目は画素の線に合う() {
        let inside = [255, 204, 0, 255];
        let outside = [40, 90, 160, 255];

        // 四角は x が 8〜24、y が 8〜22（右と下は含まない）。#ffcc00 は 255, 204, 0。
        assert_eq!(golden_pixel("rect_fill", 16, 15), inside);
        assert_eq!(golden_pixel("rect_fill", 8, 8), inside);
        assert_eq!(golden_pixel("rect_fill", 23, 21), inside);
        // (x, y) の組の配列を、1組ずつ取り出して、同じ確かめを繰り返す。
        for (x, y) in [(7, 8), (8, 7), (24, 21), (23, 22), (2, 2), (31, 31)] {
            // 第3引数は、落ちたとき見える説明（どの画素か）。
            assert_eq!(golden_pixel("rect_fill", x, y), outside, "{x},{y}");
        }
    }

    #[test]
    fn 円の見本は円の中が白で外が元の色のまま() {
        let outside = [40, 90, 160, 255];

        // 中心 (16, 16)・半径 10 の円。(16, 7) は、4 つの角が中心から 9.06 以内なので、全部が円の中。(16, 5) は、円の上の端（y = 6）より外。
        assert_eq!(golden_pixel("circle_fill", 16, 16), [255, 255, 255, 255]);
        assert_eq!(golden_pixel("circle_fill", 16, 7), [255, 255, 255, 255]);
        for (x, y) in [(16, 5), (1, 1), (30, 30)] {
            assert_eq!(golden_pixel("circle_fill", x, y), outside, "{x},{y}");
        }
    }

    #[test]
    fn ぼかしの塗りの中心は半透明の赤がリニア光で混ざった色になる() {
        // 入力は (131, 131, 128, 255)（131 = 16*255/31）。#ff000080 は、赤で透明度 128/255。中心は、四角の縁から 10 画素（ぼかしの半径 9 の外）なので、塗りが全部かかる。
        // sRGB を線形に直して 128/255 の割合で混ぜ、sRGB に戻すと (206, 94, 92)。手計算した値と ±1 で合う。
        assert!(near(
            golden_pixel("feather_fill", 16, 16),
            [206, 94, 92, 255]
        ));
    }

    #[test]
    fn 透明の縁は塗っても黒くならず外は元のまま() {
        // 透明な画素 (0, 0) に、青の半透明（128/255）を、四角の角（縁の 0.5 画素内側）の被覆率 約 0.36（= Φ(0.25)² ≒ 0.598²）でかけた。透明度は 128 * 0.36 ≒ 46。色は、黒（0, 0, 0）ではなく青（0, 0, 255）のまま。
        assert!(near(golden_pixel("alpha_edge", 0, 0), [0, 0, 255, 46]));
        // [..3] は、並びの先頭から3つ（R・G・B）の範囲（スライス）。右辺の [0, 0, 255] は長さ3の配列で、スライスと == で比べられる。
        assert_eq!(golden_pixel("alpha_edge", 0, 0)[..3], [0, 0, 255]);
        // 不透明な (220, 60, 60) の上に、青の半透明をリニア光で混ぜると (161, 41, 192)。手計算した値と ±1 で合う。
        assert!(near(golden_pixel("alpha_edge", 16, 8), [161, 41, 192, 255]));
        // 四角の下の端（y = 18）から 11 画素（ぼかしの半径 6 の外）は元のまま。入力の透明度は (14 - 13.51) * 64 ≒ 31。
        assert_eq!(golden_pixel("alpha_edge", 16, 29), [220, 60, 60, 31]);
    }

    #[test]
    fn 写し貼りの見本はずらした先の画素を持ってきて外は元のまま() {
        // offset (8, 0) なので、(10, 10) の色は、(18, 10) の入力の色。(18*255/31, 10*255/31, 128) = (148, 82, 128)。範囲 [4, 16]（ぼかし 1）の中心なので、全部が置きかわる。
        assert_eq!(golden_pixel("patch_self", 10, 10), [148, 82, 128, 255]);
        // 範囲の外（ぼかしの半径 3 の外）は入力のまま。(30*255/31, 30*255/31, 128) = (246, 246, 128)。
        assert_eq!(golden_pixel("patch_self", 30, 30), [246, 246, 128, 255]);
    }

    #[test]
    fn 太さの変わる線の見本は線の中が塗った色で線の外は元のまま() {
        // 線は (20, 24) を通り、そこでの太さは 2 より太い。(20, 23) の画素の中心は、芯から 1 画素以内なので、全部が線の中。
        // golden_pixel(名前, x, y) は、見本の 1 画素を [R, G, B, A] で返す。#ffcc00 は (255, 204, 0)。
        assert_eq!(golden_pixel("stroke_taper", 20, 23), [255, 204, 0, 255]);
        // 線から遠い所は、入力の (40, 90, 160) のまま。
        // 組の配列を、(x, y) に分けて 1 つずつ取り出す。
        for (x, y) in [(0, 0), (31, 0), (0, 31), (31, 31), (20, 8), (2, 12)] {
            assert_eq!(
                golden_pixel("stroke_taper", x, y),
                [40, 90, 160, 255],
                "{x},{y}"
            );
        }
    }

    #[test]
    fn 半透明の線の見本は線の中でリニア光で混ざり外は元のまま() {
        // 入力は (14*255/31, 8*255/31, 128) = (115, 65, 128)。線は幅 5 で、(14, 8) は芯から 2 画素以内。#0040ff80 をリニア光で混ぜると (82, 65, 205)。手計算した値と ±1 で合う。
        // near は、各チャンネルの差が 1 以内かを返す（手計算の値との比べ）。assert! は true を確かめる。
        assert!(near(
            golden_pixel("stroke_overlap", 14, 8),
            [82, 65, 205, 255]
        ));
        // 線から遠い隅は入力のまま。(31*255/31, 0, 128)。
        assert_eq!(golden_pixel("stroke_overlap", 31, 0), [255, 0, 128, 255]);
        assert_eq!(golden_pixel("stroke_overlap", 0, 0), [0, 0, 128, 255]);
    }

    // #[test] は、テストの関数の印（説明済み）。名前は日本語。見本の絵の数画素を、手計算した範囲と比べる（上の見本のテストと同じ流れ）。
    #[test]
    fn 斜めに並べた3色の見本は始まりの近くが最初の色で真ん中が黄色で終わりの近くが青に寄る() {
        // 3 色は #ff2020・#ffe040・#2060ff。(6, 6) から (26, 26) へ並べるので、(8, 8) は 12.5%、(16, 16) は 52.5%、(23, 23) は 87.5% の位置。
        // golden_pixel は、見本（expected.png）の (x, y) の画素 [R, G, B, A] を返す補助。
        let first = golden_pixel("gradient_linear", 8, 8);
        let middle = golden_pixel("gradient_linear", 16, 16);
        let last = golden_pixel("gradient_linear", 23, 23);
        // assert!(条件, 文) は、条件が false なら落ちる。&& は「かつ」。first[0] は R、[1] は G、[2] は B。範囲で確かめるのは、リニア光で混ぜて丸めるので、ぴったりの値は出ないため。{first:?} は、落ちたとき画素をデバッグの形で出す。
        assert!(
            first[0] >= 240 && first[1] <= 120 && first[2] <= 60,
            "{first:?}"
        );
        // 真ん中は黄色（赤と緑が大きく、青が小さい）。
        assert!(
            middle[0] >= 230 && middle[1] >= 200 && middle[2] <= 110,
            "{middle:?}"
        );
        // 終わりの近くは青に寄る（赤が小さく、青が大きい）。
        assert!(last[0] <= 100 && last[2] >= 200, "{last:?}");
        // ぼかしの外の隅は、入力の (40, 90, 160) のまま。
        // assert_eq! は、配列どうしを中身で比べる。
        assert_eq!(golden_pixel("gradient_linear", 31, 31), [40, 90, 160, 255]);
    }

    #[test]
    fn 透明へ薄れる円形の見本は中心が白に近く半径の外は元のまま() {
        // 色は #ffffff・#ff0080・透明な #ff0080。中心 (16, 16) から半径 11 まで。(15, 15) は中心から 0.7 画素で、ほぼ白（赤は 255）。
        let center = golden_pixel("gradient_radial", 15, 15);
        // == は等しいか。赤はちょうど 255、緑と青は 200 以上（ほぼ白）。
        assert!(
            center[0] == 255 && center[1] >= 200 && center[2] >= 200,
            "{center:?}"
        );
        // 半径 11 の外は透明なので、入力のまま。入力は (x*255/31, y*255/31, 128)。
        // 手で計算した値と、ぴったり比べる（塗られていない画素は、1 バイトも変わらない）。
        assert_eq!(
            golden_pixel("gradient_radial", 29, 16),
            [238, 131, 128, 255]
        );
        assert_eq!(golden_pixel("gradient_radial", 16, 3), [131, 24, 128, 255]);
        // 左上と右上の隅も、入力のまま。
        assert_eq!(golden_pixel("gradient_radial", 31, 0), [255, 0, 128, 255]);
        assert_eq!(golden_pixel("gradient_radial", 0, 0), [0, 0, 128, 255]);
        // 中間の位置は、白でも桃色でも入力でもない色になる。
        let ring = golden_pixel("gradient_radial", 20, 16);
        // assert_ne! は、等しくないことを確かめる。
        assert_ne!(ring, [255, 255, 255, 255]);
        assert_ne!(ring, [255, 0, 128, 255]);
        assert_ne!(ring, [164, 131, 128, 255]);
    }

    // #[test] は、テストの関数の印（説明済み）。
    #[test]
    fn 三十度回した市松の見本は範囲の外が元のままで中は元の色の間の色が出る() {
        // 入力は 4 画素の升目の市松模様で、明るい (235, 235, 235) と濃い (30, 70, 150)。範囲は (12, 12)〜(28, 28)。
        // let は変数を作る（説明済み）。配列 [R, G, B, A] を light と dark の名前で持つ。
        let light = [235, 235, 235, 255];
        let dark = [30, 70, 150, 255];
        // 範囲から遠い所は、入力のまま。
        // assert_eq! は、左と右が等しいか確かめる（説明済み）。golden_pixel は、見本の (x, y) の画素 [R, G, B, A]（説明済み）。
        assert_eq!(golden_pixel("clone_rotate", 2, 2), light);
        assert_eq!(golden_pixel("clone_rotate", 31, 31), light);
        assert_eq!(golden_pixel("clone_rotate", 8, 20), dark);
        assert_eq!(golden_pixel("clone_rotate", 20, 30), light);
        // 元の位置が濃い升目の真ん中に落ちる画素は、濃い色のまま。(24, 24) の元は (18.15, 13.65)。
        assert_eq!(golden_pixel("clone_rotate", 24, 24), dark);
        // 升目の境目に落ちる画素は、明るい色でも濃い色でもない間の色になる。(20, 20) の元は (12.68, 12.18)、(20, 19) の元は (12.18, 11.32)。
        // assert_ne! は、等しくないことを確かめる（説明済み）。ここは、明るい色でも濃い色でもないこと。
        let edge = golden_pixel("clone_rotate", 20, 20);
        assert_ne!(edge, light);
        assert_ne!(edge, dark);
        let between = golden_pixel("clone_rotate", 20, 19);
        // assert! は、条件が false なら落ちる（説明済み）。&& は「かつ」。between[0] は R、[2] は B。範囲で確かめるのは、双三次で混ぜて丸めるので、ぴったりの値は出ないため。
        assert!(
            between[0] >= 60 && between[0] <= 200 && between[2] >= 160 && between[2] <= 200,
            "{between:?}"
        );
        // どの画素も、明るい色と濃い色の間に収まる（読んだ 4×4 画素の最小〜最大に収めるので、元にない濃い青や明るすぎる色が出ない）。for は範囲の値を 1 つずつ取り出して繰り返す（説明済み）。見本は 32×32。
        // 二重の for で、32×32 の全部の画素 (x, y) を見る。外が行 y、中が列 x。x と y は、golden_pixel の引数の型から u32 に決まる。
        for y in 0..32 {
            for x in 0..32 {
                // got は、見本の画素 (x, y) の [R, G, B, A]（説明済み）。
                let got = golden_pixel("clone_rotate", x, y);
                // assert!(条件, メッセージ) は、条件が false のときに、メッセージを出して落ちる（説明済み）。条件は、4 つを && でつなぐ（「かつ」。説明済み）。長いので、rustfmt が 1 行に 1 つずつ並べた形。
                // (a..=b).contains(&値) は、値が a 以上 b 以下か（b を含む範囲。説明済み）。got[0]・[1]・[2] は R・G・B。下限は濃い色（30, 70, 150）、上限は明るい色（235）。範囲の整数は、got の要素の型 u8 に決まる。got[3] == 255 は、透明度が 255（不透明）。
                // メッセージの {x} {y} は、同じ名前の変数を埋める。{got:?} は Debug の形（説明済み）。( ) は、そのままの文字。
                assert!(
                    (30..=235).contains(&got[0])
                        && (70..=235).contains(&got[1])
                        && (150..=235).contains(&got[2])
                        && got[3] == 255,
                    "({x}, {y}) {got:?}"
                );
            }
        }
    }

    // テストの関数の印（説明済み）。
    #[test]
    fn 左右に裏返した見本は範囲の中が元の画素を左右に入れ替えた色で外は元のまま() {
        // 入力は (x*255/31, y*255/31, 128)。範囲は (18, 6)〜(30, 26)、先は (24, 16)、元は (10, 16)。
        // 先の x は、元の x = 33 - x に入れ替わる。y は同じ。
        // assert_eq! は、配列どうしを中身で比べる（説明済み）。画素の位置は整数なので、色はぴったり決まる。
        assert_eq!(golden_pixel("clone_flip", 20, 10), [106, 82, 128, 255]);
        assert_eq!(golden_pixel("clone_flip", 18, 6), [123, 49, 128, 255]);
        assert_eq!(golden_pixel("clone_flip", 29, 25), [32, 205, 128, 255]);
        // 範囲の外は、入力のまま。
        assert_eq!(golden_pixel("clone_flip", 17, 10), [139, 82, 128, 255]);
        assert_eq!(golden_pixel("clone_flip", 30, 10), [246, 82, 128, 255]);
        assert_eq!(golden_pixel("clone_flip", 24, 26), [197, 213, 128, 255]);
        assert_eq!(golden_pixel("clone_flip", 24, 5), [197, 41, 128, 255]);
    }

    #[test]
    fn 横の移り変わりを横になでた見本は線の上が左の青で引きのばされ外は元のまま() {
        // 入力は横だけに移り変わり、(x*255/31, 90, 255 - x*255/31)。線は (4, 16) から (28, 16) まで、筆の太さは 12。
        // assert_eq! は、配列どうしを中身で比べる（説明済み）。golden_pixel は、見本の (x, y) の画素 [R, G, B, A]（説明済み）。
        // 筆の半径の外（上と下）は、入力のまま。(16, 16) の入力は (131, 90, 124)。
        assert_eq!(golden_pixel("smudge_gradient", 16, 8), [131, 90, 124, 255]);
        assert_eq!(golden_pixel("smudge_gradient", 16, 24), [131, 90, 124, 255]);
        assert_eq!(golden_pixel("smudge_gradient", 0, 2), [0, 90, 255, 255]);
        // 線の上は、左の青が右へ引きのばされる。入力は右ほど赤くなるが、見本は赤が少なく青が多いまま。
        assert_eq!(golden_pixel("smudge_gradient", 16, 16), [57, 90, 225, 255]);
        assert_eq!(golden_pixel("smudge_gradient", 22, 16), [89, 90, 208, 255]);
        assert_eq!(golden_pixel("smudge_gradient", 29, 16), [133, 90, 167, 255]);
        // 入力と比べて、右にいくほど、元の色との差が大きくなる（赤が 131 → 238 に増える所で、見本は 57 → 133）。
        // let は変数を作る（説明済み）。ここでは、見本の画素 [R, G, B, A] を middle と right の名前で持つ。
        let middle = golden_pixel("smudge_gradient", 16, 16);
        let right = golden_pixel("smudge_gradient", 29, 16);
        // assert! は、条件が false なら落ちる（説明済み）。&& は「かつ」。middle[0] は R、[2] は B。< と > は大小の比べ。見本の赤が入力より小さく、青が大きいこと。
        assert!(middle[0] < 131 && right[0] < 238);
        assert!(middle[2] > 124 && right[2] > 17);
    }

    #[test]
    fn 二色の境目を曲線でなでた見本は明るい色が濃い側へ引き込まれ筆の外は元のまま() {
        // 入力は x = 16 で、左が明るい (235, 235, 235)、右が濃い (30, 70, 150) に切り替わる。線は 4 つの点 (5, 24)、(13, 12)、(21, 20)、(28, 8) を通る曲線で、筆の太さは 10。
        // 配列 [R, G, B, A] を light と dark の名前で持つ（説明済み）。
        let light = [235, 235, 235, 255];
        let dark = [30, 70, 150, 255];
        // assert_eq! は、左と右が等しいか確かめる（説明済み）。
        // 筆から遠い所は、入力のまま。明るい側をなでても、運ぶ色が明るい色なので、左は変わらない。
        assert_eq!(golden_pixel("smudge_curve", 2, 2), light);
        assert_eq!(golden_pixel("smudge_curve", 10, 16), light);
        assert_eq!(golden_pixel("smudge_curve", 20, 2), dark);
        assert_eq!(golden_pixel("smudge_curve", 30, 30), dark);
        // 境目を越えた濃い側の筆の下は、明るい色が引き込まれる。
        assert_eq!(golden_pixel("smudge_curve", 18, 16), [200, 202, 213, 255]);
        assert_eq!(golden_pixel("smudge_curve", 21, 20), [173, 177, 198, 255]);
        // 線の終わりの近くは、運ぶ色が薄れて、濃い色との間の色になる。
        // let end = ...; は、見本の画素を end の名前で持つ（説明済み）。
        let end = golden_pixel("smudge_curve", 28, 8);
        assert_eq!(end, [99, 113, 165, 255]);
        // assert_ne! は、等しくないことを確かめる（説明済み）。明るい色でも濃い色でもないこと。
        assert_ne!(end, light);
        assert_ne!(end, dark);
    }

    #[test]
    fn なめらかな輪の見本は輪の中が塗った色で輪の外は元のまま() {
        // 輪は 5 つの点を順に通り、中心 (16, 16) の近くを囲む。#ff8000 は (255, 128, 0)。
        // 組の配列を 1 組ずつ取り出して、x と y に分ける（3 点を同じ確かめにかける）。
        for (x, y) in [(16, 16), (16, 6), (10, 20)] {
            assert_eq!(
                // golden_pixel は、見本の (x, y) の画素 [R, G, B, A]。次の行の配列と、中身を順に比べる。
                golden_pixel("region_smooth", x, y),
                [255, 128, 0, 255],
                // 最後の引数は、失敗したとき出す文。{x} と {y} は、同じ名前の変数の値を埋める。
                "{x},{y}"
            );
        }
        // 輪から遠い所は、入力の (40, 90, 160) のまま。
        // 輪の外の 6 点も、同じ形で元の色と比べる。
        for (x, y) in [(0, 0), (31, 0), (0, 31), (31, 31), (16, 1), (2, 16)] {
            assert_eq!(
                golden_pixel("region_smooth", x, y),
                [40, 90, 160, 255],
                "{x},{y}"
            );
        }
    }

    #[test]
    fn 差分の絵は差のある画素だけ赤で_残りは灰色になる() {
        let expected = flat(3, 2, [100, 100, 100, 255]);
        // 4番目の画素（x=0, y=1）の R だけ 2 ずらす（許す幅 ±1 を超える）。5番目は 1 だけずらす（許す幅の中）。
        let actual = nudged(&nudged(&expected, 3, 0, 2), 4, 1, 1);

        let diff = diff_image(&expected, &actual);

        // unwrap_or_else(|| ...) は、None のときだけ、クロージャ（引数の無い無名関数）を動かす。panic! で、説明つきでテストを落とす。
        let diff = diff.unwrap_or_else(|| panic!("同じ大きさなので作れるはず"));
        assert_eq!((diff.width, diff.height), (3, 2));
        // 4バイト（1画素）ごとに分けた並び。chunks(4) は、4個ずつに区切る。
        // &[u8] は、u8 の並びの借り物（スライス）。chunks(4) は、4個ずつに区切る。
        let pixels: Vec<&[u8]> = diff.pixels.chunks(4).collect();
        assert_eq!(pixels[3], [255, 0, 0, 255]);
        assert_eq!(pixels[4], [230, 230, 230, 255]);
        assert_eq!(
            pixels
                .iter()
                // filter の引数は借りた値への借りなので、* を重ねて中身を取り出し、配列と == で比べる。count() は、条件に合った数。
                .filter(|pixel| ***pixel == [255, 0, 0, 255])
                .count(),
            1
        );
    }

    #[test]
    fn 大きさが違う2枚からは差分の絵を作らない() {
        let small = flat(2, 2, [0, 0, 0, 255]);
        let large = flat(3, 2, [0, 0, 0, 255]);

        assert!(diff_image(&small, &large).is_none());
    }

    #[test]
    fn 落ちた見本は名前のフォルダに見本と出力と差分と説明を書く() {
        let temp = TempDir::new("save");
        let golden = temp.path.join("golden");
        let work = temp.path.join("work");
        let out = temp.path.join("out");
        write_case(&golden, "far", Some(&flat(2, 2, [253, 0, 0, 255])), true);
        let problems = check_golden(&golden, &work).unwrap_or_default();

        let saved = save_failures(&problems, &golden, &work, &out);

        // Ok(()) は「成功で、値は無い」。Result どうしも assert_eq! で比べられる。
        assert_eq!(saved, Ok(()));
        let dir = out.join("far");
        // Result の map は、Ok のときだけ中の値を変える（Err はそのまま）。ここでは、読んだ絵の最初のバイト（R）を取り出す。
        assert_eq!(
            read_png(&dir.join("expected.png")).map(|image| image.pixels[0]),
            Ok(253)
        );
        assert_eq!(
            read_png(&dir.join("actual.png")).map(|image| image.pixels[0]),
            Ok(255)
        );
        // 全 4 画素が R で 2 違うので、差分の絵は全部赤。repeat(4) は、[255, 0, 0, 255] を4回つなげた並び。
        assert_eq!(
            read_png(&dir.join("diff.png")).map(|image| image.pixels),
            Ok([255, 0, 0, 255].repeat(4))
        );
        assert!(
            fs::read_to_string(dir.join("problem.txt"))
                .unwrap_or_default()
                .contains("far")
        );
    }

    #[test]
    fn 大きさが違う見本は差分の絵だけ無く_片方しか無い名前は有る方だけ書く() {
        let temp = TempDir::new("partial");
        let golden = temp.path.join("golden");
        let work = temp.path.join("work");
        let out = temp.path.join("out");
        write_case(&golden, "size", Some(&flat(3, 2, [255, 0, 0, 255])), true);
        write_case(
            &golden,
            "no_ops",
            Some(&flat(2, 2, [255, 0, 0, 255])),
            false,
        );
        let problems = check_golden(&golden, &work).unwrap_or_default();

        let saved = save_failures(&problems, &golden, &work, &out);

        assert_eq!(saved, Ok(()));
        assert!(out.join("size/expected.png").is_file() && out.join("size/actual.png").is_file());
        assert!(!out.join("size/diff.png").exists());
        assert!(out.join("no_ops/expected.png").is_file());
        assert!(!out.join("no_ops/actual.png").exists());
        assert!(out.join("no_ops/problem.txt").is_file());
    }

    #[test]
    fn 食い違いが無ければ何も書かず_出力のフォルダも作らない() {
        let temp = TempDir::new("nothing");
        let out = temp.path.join("out");

        let saved = save_failures(&[], &temp.path, &temp.path, &out);

        assert_eq!(saved, Ok(()));
        assert!(!out.exists());
    }

    #[test]
    fn 見本の絵は今の出力と各チャンネル1以内で一致する() {
        // CARGO_MANIFEST_DIR は、paint-cli の Cargo.toml があるフォルダ（cargo が入れる）。そこから ../../ で、リポジトリの一番上の tests/golden/ を指す。
        let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden");
        let temp = TempDir::new("real");

        // len() は、並びの長さ。見本のフォルダが何個あるかを数える。
        let found = case_names(&golden).unwrap_or_default().len();
        let problems = check_golden(&golden, &temp.path)
            .unwrap_or_else(|message| panic!("見本の絵を比べられません: {message}"));

        // 見本が0個のときは、通る。ただし、何も比べていないことが分かるよう、標準エラーに出す（cargo test は、落ちたときと --nocapture のときに見せる）。eprintln! は、標準エラーに1行出すマクロ。
        if found == 0 {
            eprintln!("見本が0個です（tests/golden/ に見本を置くと比べます）");
        }
        // 環境変数があれば、落ちた見本の絵を書き出す（CI が成果物にする）。食い違いが無ければ何も書かない。
        // var_os(名前) は、環境変数の値を Option で返す（無ければ None）。Some(dir) のときだけ書き出す。Path::new(&dir) は、その値を場所として借りる。
        if let Some(dir) = std::env::var_os(REPORT_DIR_ENV) {
            save_failures(&problems, &golden, &temp.path, Path::new(&dir))
                .unwrap_or_else(|message| panic!("落ちた絵を書き出せません: {message}"));
        }
        assert!(problems.is_empty(), "\n{}", describe(&problems));
    }
    // ここで mod golden の { を閉じる。
}
