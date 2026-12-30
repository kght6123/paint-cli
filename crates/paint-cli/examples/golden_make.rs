// ゴールデン画像の見本の入力（input.png）と操作列（ops.ndjson）を作る。expected.png は作らない（docs/golden-images.md の手順で、paint が書き出した絵を置く）。
// 使い方: cargo run -q -p paint-cli --example golden_make -- tests/golden
// 絵はどれも、計算で作った図形（四角・円・グラデーション・透明の縁）だけ。
// use a::b::C; は、その名前（C）を短く使えるようにする。TAU は、円周率の2倍（6.283…。円を1周した角度、ラジアン）の定数。f64 は 64bit の小数。
use std::f64::consts::TAU;
use std::fs;
use std::path::Path;

// 見本の絵の大きさ（正方形の一辺）。小さくして、PNG を数 KB に収める。
// const は変わらない値。u32 は 0 以上の整数（32bit）。
const SIZE: u32 = 32;

// 1つの見本。input は、画素の位置（x, y）から色（R, G, B, A）を決める関数。ops は、操作列（1行が1つの操作の JSON）。
// struct は、いくつかの値を1つにまとめる型。1つの見本の定義。
struct Case {
    // &'static str は、プログラムの実行中ずっとある文字列（"rect_fill" のように、コードに直接書いた文字）の借り物。
    name: &'static str,
    // fn(u32, u32) -> [u8; 4] は「関数の型」。u32 を2つ（x と y）受け取り、u8 が4つの配列（R・G・B・A）を返す関数を、値として持てる。
    input: fn(u32, u32) -> [u8; 4],
    // String は、持ち主つきの文字列（あとで足したり組み立てたりできる）。
    ops: String,
}

// 一色のべた塗り。
// 引数の名前が _ で始まるのは「使わない」印。使わないと警告が出るので、付けておく。最後の式（; が無い）が、返す値。
fn flat(_x: u32, _y: u32) -> [u8; 4] {
    [40, 90, 160, 255]
}

// 4 画素の升目の市松模様（明るい灰色と濃い青）。
// flat と同じ形の関数（位置を受け取って [u8; 4] の色を返す）。
fn checker(x: u32, y: u32) -> [u8; 4] {
    // if 条件 { 値 } else { 値 } は、条件で2つの値のどちらかを選ぶ式（; が無いので、選んだ値がそのまま関数の戻り値になる）。x / 4 は、整数どうしの割り算で、小数点以下を捨てる（0〜3 は 0、4〜7 は 1）ので、4 画素ごとの升目の番号になる。
    // is_multiple_of(2) は、2 の倍数（偶数）なら true。升目の番号の和が偶数なら明るい色、奇数なら濃い色になり、升目が交互に並ぶ。
    if (x / 4 + y / 4).is_multiple_of(2) {
        // 明るい灰色。配列の 4 つの値は R・G・B・A。
        [235, 235, 235, 255]
    } else {
        // 濃い青。
        [30, 70, 150, 255]
    }
}

// 左が青、右がオレンジへ、横だけに移り変わるグラデーション（縦には変わらない）。
// flat と同じ形の関数（位置を受け取って [u8; 4] の色を返す。_y は使わない印）。
fn ramp(x: u32, _y: u32) -> [u8; 4] {
    // let は変数を作る。x * 255 / (SIZE - 1) は、x を 0〜255 に広げた値（左端 0、右端 255）。as u8 は型の変換（gradient で説明済み）。
    let red = (x * 255 / (SIZE - 1)) as u8;
    // 4 つの値は R・G・B・A。255 - red は、u8 どうしの引き算。red は 255 以下なので、負にならない。赤が増えるぶん青が減る。最後の式が戻り値（説明済み）。
    [red, 90, 255 - red, 255]
}

// 左半分が明るい灰色、右半分が濃い青の、境目がくっきりした 2 色（x = 16 で切り替わる）。
// ramp と同じ形の関数。
fn halves(x: u32, _y: u32) -> [u8; 4] {
    // if ... else は、2 つの値から選ぶ式（checker で説明済み）。x < 16 は、x が 16 より小さければ true。
    if x < 16 {
        [235, 235, 235, 255]
    } else {
        [30, 70, 150, 255]
    }
}

// 横に赤、縦に緑が増えるグラデーション。
fn gradient(x: u32, y: u32) -> [u8; 4] {
    [
        // as u8 は、型を変える書き方（u32 → u8）。値が 255 以下なので、切り捨てられない。
        (x * 255 / (SIZE - 1)) as u8,
        (y * 255 / (SIZE - 1)) as u8,
        128,
        255,
    ]
}

// 中心が不透明で、縁に向かって透明になる丸。外は完全に透明。色は縁でも同じ（黒く混ざらないことを見る）。
fn badge(x: u32, y: u32) -> [u8; 4] {
    // let (a, b) = (式, 式); は、2つの値の組を、2つの変数にほどいて受け取る。f64::from(x) は、整数から小数への、失敗しない変換。+ 0.5 は、画素の中心（設計書 §4）。16.0 は丸の中心。
    let (dx, dy) = (f64::from(x) + 0.5 - 16.0, f64::from(y) + 0.5 - 16.0);
    // hypot は、斜辺の長さ（√(dx² + dy²)）。中心からの距離。半径 14 より内側ほど大きい値になる。clamp(最小, 最大) は、値を範囲に収める。
    let alpha = ((14.0 - dx.hypot(dy)) * 64.0).clamp(0.0, 255.0);
    // 小数 → u8 の as は、小数部を切り捨てる（範囲の外は端の値になる）。
    [220, 60, 60, alpha as u8]
}

// 四角の多角形（左上の x, y と右下の x, y）。
fn rect(left: f64, top: f64, right: f64, bottom: f64) -> String {
    // format! は、文字を組み立てるマクロ。{名前} の所に、その名前の変数の値が入る。ここは JSON の配列の [ ] と { } の入れ子（[[x,y],[x,y],…]）で、4つの角を時計回りに並べる。
    format!("[[{left},{top}],[{right},{top}],[{right},{bottom}],[{left},{bottom}]]")
}

// 円（中心 16, 16）を 48 角形で近づけた多角形。
fn circle(radius: f64) -> String {
    // (0..48) は、0 から 47 までの範囲。.map(|index| ...) は、1つずつ変えて新しい並びにする。: Vec<String> は、結果を入れる型。
    let points: Vec<String> = (0..48)
        .map(|index| {
            // 1周を 48 等分した、index 番目の角度。
            let angle = TAU * f64::from(index) / 48.0;
            format!(
                // {:.3} は、小数を小数点以下3桁で書く。位置の引数が、順に入る。
                "[{:.3},{:.3}]",
                16.0 + radius * angle.cos(),
                16.0 + radius * angle.sin()
            )
        })
        .collect();
    // join(",") は、文字の並びを、間に , をはさんでつなぐ。
    format!("[{}]", points.join(","))
}

// 範囲 r1 を足す操作の1行。
fn region(polygon: &str, feather: f64) -> String {
    format!(
        // format! の中で { } の文字そのものを書くときは、{{ と }} にする。\" は " の文字。\n は改行。1行が1つの操作の JSON（NDJSON）で、`paint apply` が読む。
        "{{\"op\":\"region_add\",\"region\":{{\"id\":\"r1\",\"polygon\":{polygon},\"feather\":{feather}}}}}\n"
    )
}

// 範囲 r1 を、点を順に通るなめらかな輪（smooth）で足す操作の1行。polygon は region と同じ [[x,y],…]。
// fn の引数 &str は借りた文字、-> String は新しく作った文字。region と同じ形。
fn smooth_region(polygon: &str, feather: f64) -> String {
    // format! は文字を組み立てるマクロ。{polygon} と {feather} は、同じ名前の引数の値をそのまま埋める。
    format!(
        // region と同じ形に、"smooth":true の項目を足す（apply の入力だけが書ける）。
        // 文字列の中の {{ と }} は、format! では { と } の 1 文字。\" は、文字列の中の " の 1 文字。
        "{{\"op\":\"region_add\",\"region\":{{\"id\":\"r1\",\"polygon\":{polygon},\"feather\":{feather},\"smooth\":true}}}}\n"
    )
}

// r1 を色で塗る操作の1行。
fn fill(color: &str) -> String {
    format!("{{\"op\":\"fill\",\"region\":\"r1\",\"color\":\"{color}\"}}\n")
}

// 線を引く操作の1行。points は [[x,y],…]、widths は [太さ,…]（太さは直径）。
// &str は借りた文字、f64 は小数。操作の 1 行を、新しい文（String）で返す。
fn stroke(points: &str, widths: &str, color: &str, feather: f64) -> String {
    format!(
        // {{ と }} は { } の文字そのもの、\" は " 1 文字（fill と同じ形）。{points} のような名前は、変数を文に埋め込む。
        "{{\"op\":\"stroke\",\"points\":{points},\"widths\":{widths},\"color\":\"{color}\",\"feather\":{feather}}}\n"
    )
}

// r1 を、移り変わる色で塗る操作の1行。colors は ["#rrggbb",…]、shape は linear か radial、start と end は [x,y]。
// stroke と同じ形。&str は借りた文字、-> String は新しく作った文字。引数は、JSON の部分を文のまま受け取る。
fn gradient_op(colors: &str, shape: &str, start: &str, end: &str) -> String {
    // format! の最後の式（; が無い）が、戻り値。
    format!(
        // {{ と }} は { } の文字そのもの、\" は " 1 文字。{colors} などは、同じ名前の引数の値を埋める。
        "{{\"op\":\"gradient\",\"region\":\"r1\",\"colors\":{colors},\"shape\":\"{shape}\",\"start\":{start},\"end\":{end}}}\n"
    )
}

// r1 に、絵の別の場所を写す操作の1行。source と dest は [x,y]、rotate は度、flip は none か horizontal か vertical。
// gradient_op と同じ形。&str は借りた文字、f64 は小数（度）、-> String は新しく作った文字。
fn clone_op(source: &str, dest: &str, rotate: f64, flip: &str) -> String {
    format!(
        // {{ と }} は { } の文字そのもの、\" は " 1 文字。{source} などは、同じ名前の引数の値を埋める。{rotate} は小数なので、30.0 は 30 と書かれる。
        "{{\"op\":\"clone\",\"region\":\"r1\",\"source\":{source},\"dest\":{dest},\"rotate\":{rotate},\"flip\":\"{flip}\"}}\n"
    )
}

// 色を引きのばす操作の1行。points は [[x,y],…]、width は筆の直径、strength は 0 より大きく 1 以下の数。範囲は要らない。
// clone_op と同じ形。&str は借りた文字、f64 は小数、-> String は新しく作った文字。
fn smudge_op(points: &str, width: f64, strength: f64) -> String {
    // format! の {{ }} は { } の文字そのもの、\" は " 1 文字（説明済み）。{points} などは、同じ名前の引数の値を埋める。{width} は小数なので、12.0 は 12 と書かれる。
    format!("{{\"op\":\"smudge\",\"points\":{points},\"width\":{width},\"strength\":{strength}}}\n")
}

// 全部の見本。gradient の見本は gradient_cases に分けた（関数の長さの上限のため）。
fn cases() -> Vec<Case> {
    // vec![...] は、値を並べて Vec（長さを変えられる並び）を作るマクロ。
    // 見本が増えて cases が長くなったので、いまある分を basic に入れ、gradient の分は別の関数で作ってつなぐ。let は、変数を作る。
    let basic = vec![
        // Case { 項目: 値, ... } で、struct の値を作る。input: flat は、関数 flat を値として渡す（呼ばない）。
        Case {
            name: "rect_fill",
            input: flat,
            // String + &str は、文字をつなげた新しい String を返す。&rect(...) の & は、値を借りる印。
            ops: region(&rect(8.0, 8.0, 24.0, 22.0), 0.0) + &fill("#ffcc00"),
        },
        Case {
            name: "circle_fill",
            input: flat,
            ops: region(&circle(10.0), 0.0) + &fill("#ffffff"),
        },
        Case {
            name: "feather_fill",
            input: gradient,
            ops: region(&rect(6.0, 6.0, 26.0, 26.0), 3.0) + &fill("#ff000080"),
        },
        Case {
            name: "feather_circle",
            input: flat,
            ops: region(&circle(9.0), 4.0) + &fill("#00e0ff"),
        },
        Case {
            name: "alpha_edge",
            input: badge,
            ops: region(&rect(0.0, 0.0, 32.0, 18.0), 2.0) + &fill("#0000ff80"),
        },
        Case {
            name: "patch_self",
            input: gradient,
            ops: region(&rect(4.0, 4.0, 16.0, 16.0), 1.0)
                + "{\"op\":\"patch_self\",\"region\":\"r1\",\"offset\":[8,0]}\n",
        },
        Case {
            // 見本の名前（tests/golden/<名前>/ の名前）。
            name: "stroke_taper",
            input: flat,
            // 点は [[x,y],…]。太さは 3 つ（線の長さを等分した位置）で、先が細い線になる。色は #rrggbb、ぼかしは 0。
            ops: stroke("[[3,25],[11,8],[20,24],[29,7]]", "[1,8,2]", "#ffcc00", 0.0),
        },
        Case {
            // 半透明の線が、自分に重なる見本。
            name: "stroke_overlap",
            input: gradient,
            ops: stroke(
                // 折れ曲がって、最後に自分の上を通る点の並び。
                "[[4,8],[28,8],[28,26],[14,26],[14,4]]",
                "[5]",
                // 半透明の青（80 は 16 進で 128）。
                "#0040ff80",
                1.0,
            ),
        },
        Case {
            // 5 つの点を順に通る、なめらかな輪を塗る見本（ぼかし 0）。
            name: "region_smooth",
            input: flat,
            // + &fill(..) は、文字（String）に、借りた文字をつなぐ。2 つの操作の行が 1 つの ops になる。
            ops: smooth_region("[[16,4],[27,11],[23,26],[9,25],[5,11]]", 0.0) + &fill("#ff8000"),
        },
    ];

    // into_iter() は、Vec の中身を持ち主ごと 1 つずつ取り出す並びにする。chain は、別の並びをつなぐ（gradient_cases() の Vec も、そのまま並びとして渡せる）。collect は、集めて Vec にする（集め先は、戻り値の型 Vec<Case> から決まる）。最後の式なので、; なしで返す。
    // chain を続けて書くと、並びが 3 つつながる（basic、gradient の分、clone の分）。
    basic
        .into_iter()
        .chain(gradient_cases())
        .chain(clone_cases())
        .chain(smudge_cases())
        .collect()
}

// clone の見本。
// gradient_cases と同じ形（Case の並びを返す）。
fn clone_cases() -> Vec<Case> {
    vec![
        Case {
            // 市松模様を、30 度（90 度の倍数でない）回して写す見本。回す中心は dest の (20,20)。元は (12,12) のまわり。
            name: "clone_rotate",
            // input: checker は、関数 checker を値として渡す（呼ばない）。
            input: checker,
            // 範囲を足す行に、clone の行をつなげて 2 行の ops にする（gradient の見本と同じ）。
            ops: region(&rect(12.0, 12.0, 28.0, 28.0), 1.0)
                + &clone_op("[12,12]", "[20,20]", 30.0, "none"),
        },
        Case {
            // 縦横のグラデーションを、左右に裏返して写す見本。元と先の差が整数なので、画素がそのまま入れ替わる（ぼかし 0）。
            name: "clone_flip",
            // 位置で色が変わる入力の絵を作る関数 gradient（操作の行を作る gradient_op とは別のもの）。
            input: gradient,
            ops: region(&rect(18.0, 6.0, 30.0, 26.0), 0.0)
                + &clone_op("[10,16]", "[24,16]", 0.0, "horizontal"),
        },
    ]
}

// smudge の見本。
// clone_cases と同じ形（Case の並びを返す）。
fn smudge_cases() -> Vec<Case> {
    // vec![...] は Vec を作るマクロ、Case { ... } は struct の値（説明済み）。
    vec![
        Case {
            // 横の移り変わりの上を、移り変わりに直角な線（同じ色の縦の筋）を横切るように、左から右へまっすぐなでる見本。左の青を、右へ引きのばす。
            name: "smudge_gradient",
            // input: ramp は、関数 ramp を値として渡す（呼ばない）。
            input: ramp,
            // smudge_op(..) を呼んだ結果の String が、そのまま ops になる。範囲を足す行は要らないので、1 行だけの ops になる。
            ops: smudge_op("[[4,16],[28,16]]", 12.0, 0.9),
        },
        Case {
            // くっきりした 2 色の境目の上を、曲線（4 つの点を通る）でなでる見本。
            name: "smudge_curve",
            // 関数 halves を値として渡す（説明済み）。
            input: halves,
            // 点を 4 つ渡すので、曲線になる。
            ops: smudge_op("[[5,24],[13,12],[21,20],[28,8]]", 10.0, 0.8),
        },
    ]
}

// gradient の見本。
// cases と同じ形。Vec<Case> は、Case の並びを返す型。
fn gradient_cases() -> Vec<Case> {
    // vec![...] で Case を並べて返す。
    vec![
        Case {
            // 3 色を斜めに並べる見本。四角の縁は、ぼかし 2 でなじむ。
            name: "gradient_linear",
            // input: flat は、関数 flat を値として渡す（呼ばない）。全部同じ色の入力の絵。
            input: flat,
            // String + &文字 は、文字に、借りた文字をつなぐ。範囲を足す行の後ろに、gradient の行がつながり、2 行の ops になる。&rect(...) は、返った String を借りて渡す。
            ops: region(&rect(4.0, 4.0, 28.0, 28.0), 2.0)
                + &gradient_op(
                    // 文字列の中の \" は " 1 文字。JSON の配列を、文のまま渡す。
                    "[\"#ff2020\",\"#ffe040\",\"#2060ff\"]",
                    "linear",
                    "[6,6]",
                    "[26,26]",
                ),
        },
        Case {
            // 丸い範囲を、中心から外へ、白 → 桃色 → 透明な桃色で塗る見本（透明へ薄れても、間に別の色が出ない）。
            name: "gradient_radial",
            // 入力は、関数 gradient（位置で色が変わる入力の絵を作る関数）を値として渡す。操作の 1 行を作る gradient_op とは別のもの。
            input: gradient,
            ops: region(&circle(12.0), 1.0)
                + &gradient_op(
                    "[\"#ffffff\",\"#ff0080\",\"#ff008000\"]",
                    "radial",
                    "[16,16]",
                    "[27,16]",
                ),
        },
    ]
}

// 画素の並びを PNG（RGBA、8bit）にして書く。
// Result<(), String> は、成功なら値なし、失敗なら説明の文。
fn write_png(path: &Path, input: fn(u32, u32) -> [u8; 4]) -> Result<(), String> {
    // y を縦、x を横に回して、全画素の色（4バイト）を左上から順につなげる。flat_map は、1つの値から並びを作り、全部をつなげる。move は、クロージャが外の変数（y）を自分のものとして持つ指示。input(x, y) で、渡された関数を呼ぶ。
    let pixels: Vec<u8> = (0..SIZE)
        .flat_map(|y| (0..SIZE).flat_map(move |x| input(x, y)))
        .collect();
    let file = fs::File::create(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut encoder = png::Encoder::new(file, SIZE, SIZE);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);

    encoder
        .write_header()
        // Result の and_then は、Ok のときだけ次の処理を動かす（失敗が続けて起きないようにつなぐ）。ヘッダを書けたら、画素を書く。
        .and_then(|mut writer| writer.write_image_data(&pixels))
        .map_err(|error| format!("{}: {error}", path.display()))
}

// main は、プログラムの入口。Result を返すと、Err のとき、中身を標準エラーに出して、終了コード 1 で終わる。
fn main() -> Result<(), String> {
    // env::args() は、コマンドラインの引数の並び（0番目はプログラム自身）。nth(1) は、1番目（最初の引数）で、Option で返る。ok_or は、None のとき Err にする。? は、Err ならここで抜ける。
    let golden = std::env::args()
        .nth(1)
        .ok_or("使い方: golden_make <tests/golden のパス>")?;

    // cases() が返した見本を1つずつ取り出して、input.png と ops.ndjson を書く。
    for case in cases() {
        // Path::new(&golden) は、文字から場所を作る。join は、場所をつなぐ（tests/golden / 見本の名前）。
        let dir = Path::new(&golden).join(case.name);
        fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        // fs::write(場所, 中身) は、ファイルに中身を書く（無ければ作り、あれば上書き）。
        fs::write(dir.join("ops.ndjson"), &case.ops)
            .map_err(|error| format!("{}: {error}", dir.display()))?;
        write_png(&dir.join("input.png"), case.input)?;
    }

    // Ok(()) は、成功で、値は無い。
    Ok(())
}
