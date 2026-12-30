// paint smudge の計算（DESIGN §4・§5 の「4. paint smudge」）。曲線に沿って筆を進め、運んでいる色で絵を引きのばす。ここは計算だけ。
// 筆の位置は曲線を 0.5px 以下で刻んで画素に切り下げたもの。筆の位置 (ix, iy) の中心は (ix + 0.5, iy + 0.5)。四角の中の画素 (dx, dy) は、筆の位置からの整数のずれで数える。
// 運んでいる色は、筆の四角の画素ごとに 1 つ持つ。始まりは、各画素がその下の操作の前の絵の色をそのまま持つ（設計書の「筆の下の色を拾う」を画素ごとに読んだ。w で平均した 1 色にしないので、一色の上では運ぶ色が元の値そのもので、バイトまで変わらない）。
// 計算は f32 のリニア・premultiplied。最後に 1 回だけ straight alpha の sRGB 8bit に丸め、値が変わらなかった画素は元のバイトのままにする。

// use は、他のファイルの名前を使えるようにする（説明済み）。crate::color::{a, b} は、このクレートの color.rs から名前を 2 つ取り込む（{ } でまとめる）。linear_table は 0〜255 の線形の表、linear_to_srgb は線形の値を 8bit の sRGB にする関数。
// 次の 3 行も同じ形。CurveError は曲線の誤りの型、curve_points は点を曲線（折れ線）にする関数、Image と ImageError は画像の型と誤りの型。Point は (f64, f64) の別名（region.rs で説明済み）。
use crate::color::{linear_table, linear_to_srgb};
use crate::curve::{CurveError, curve_points};
use crate::image::{Image, ImageError};
// {Bounds, Point} は、同じ道から 2 つの名前をまとめて使う書き方（説明済み）。Bounds は、変わる画素の四角（x・y・幅・高さ）の型。
use crate::region::{Bounds, Mask, Point};
// from_fn は、番号から値を作って配列にする関数（color.rs で説明済み）。std::array は標準ライブラリの配列のモジュール。
use std::array::from_fn;

// 筆の太さ（直径、px）の下限と上限。
// const 名前: 型 = 値; は、ずっと変わらない値（説明済み）。f64 は 64 ビットの小数。次の MAX_WIDTH と、STEP・FALLOFF も同じ形。
// pub を付けると、外のクレートからも使える（説明済み）。paint-usecase が誤りの文に使う。次の MAX_WIDTH も同じ。
pub const MIN_WIDTH: f64 = 1.0;
pub const MAX_WIDTH: f64 = 500.0;
// 曲線を刻む間隔の上限（px）。
const STEP: f64 = 0.5;
// 筆の濃さが 1 のまま続く内側の割合の残り。(1 − ρ) / 0.5 の 0.5。
const FALLOFF: f64 = 0.5;
// 計算の量の上限。筆の位置の数 × 筆の四角の画素数。
// usize は、並びの番号や長さを表す整数。1 << 30 は 2 の 30 乗（ビットを左へ 30 個ずらす。region.rs で説明済み）。
const MAX_WORK: usize = 1 << 30;
// 運ぶ値の 5 つめ q がこの値以下なら、絵に置かない。
const MIN_DENSITY: f32 = 1e-6;

// 赤・緑・青・透明度の順の、線形・premultiplied の 1 画素。
// type 名前 = 型; は、型に別の名前を付ける（ops_json.rs で説明済み）。[f32; 4] は、f32（32 ビットの小数）を 4 つ並べた配列。
type Px = [f32; 4];
// 運ぶ値。色（premultiplied）× m の 4 つと、m 自身（範囲の濃さ）。
type Carry = [f32; 5];
// 筆の位置（画素）と、前に使った筆の位置からそこまでの、曲線上の長さ d（px。飛ばした刻みの分も足す）。
// (A, B) は、2 つの値の組（タプル）の型。((i64, i64), f64) は、「(x, y) の組」と「f64」の組。i64 は符号付きの 64 ビット整数（負の数も入る）。
type Stop = ((i64, i64), f64);

// smudge を作れなかった理由。Curve は曲線にできない（点が 2 つ未満、有限でないなど）、StrengthOutOfRange・WidthOutOfRange は範囲の外か NaN、TooHeavy は計算の量が上限を超える、Image は、できた画像を作れなかった内部の誤り。
// derive は error.rs で説明済み。Debug は {:?} で表示でき、Eq と PartialEq は == で比べられる。テストが SmudgeError を assert_eq! で比べるために付ける。
#[derive(Debug, Eq, PartialEq)]
// enum は「いくつかの形のうちどれか」（error.rs で説明済み）。Curve(CurveError) と Image(ImageError) は、誤りを 1 つ中に持つ形。ほかの 3 つは名前だけの形。
pub enum SmudgeError {
    Curve(CurveError),
    Image(ImageError),
    StrengthOutOfRange,
    TooHeavy,
    WidthOutOfRange,
}

// 筆。四角の一辺は 2 × radius + 1 画素。weights は、四角の画素ごとの濃さ w（上の行から、左から右）。
// struct は値をまとめる型（説明済み）。pub が無いので、このファイルの中だけで使う。Vec<f32> は、f32 の並び（長さを変えられる）。
struct Brush {
    radius: i64,
    side: usize,
    weights: Vec<f32>,
}

// 操作の前の絵。範囲の外は、いちばん近い縁の画素の色。
// <'a> は、借りる長さの名前（ライフタイム。ops_json.rs で説明済み）。&'a Image は、'a の間だけ借りた Image。借りた値を持つ struct には、この名前が要る。
struct Source<'a> {
    image: &'a Image,
    // 範囲の濃さ m を引くマスク。無ければ、どこも 1。
    region: Option<&'a Mask>,
    // [f32; 256] は、f32 を 256 個並べた配列（color.rs で説明済み）。0〜255 のバイトから線形の値を引く表。
    table: [f32; 256],
}

// 1 回のなでる計算に要るものをまとめたもの。
// Source<'a> を中に持つので、Smudger にも <'a> が付く。
struct Smudger<'a> {
    brush: Brush,
    source: Source<'a>,
    strength: f32,
    width: f64,
}

// impl 型 { } は、その型のメソッドをまとめて書く場所（error.rs で説明済み）。
impl Brush {
    // 濃さが 0 より大きい画素を、(weights の番号, 筆の位置からの dx, dy, w) で返す。
    // &self は、呼んだ値を借りる（読むだけ。説明済み）。
    // -> impl Iterator<Item = T> は、「T を 1 つずつ出す並び」を返す、という戻り値の型（curve.rs では引数の型として出た。ここは戻り値）。本当の型の名前は書かない。Item の (usize, i64, i64, f32) は、4 つの値の組。
    // + '_ は、「この並びは &self を借りたままなので、self より長く使えない」という印。'_ は、長さの名前をコンパイラにまかせる印（exif.rs で説明済み）。
    fn cells(&self) -> impl Iterator<Item = (usize, i64, i64, f32)> + '_ {
        self.weights
            // iter() で借りて 1 つずつ取り出し、enumerate() で (番号, 値) の組にする（説明済み）。値は借りた &f32。
            .iter()
            .enumerate()
            // filter は、条件が true の要素だけ残す。|(_, weight)| は組を分け、番号は使わない（_）。filter には要素の借りが渡るので、weight は借りの借り（&&f32）になり、** で 2 回たどって f32 の値を取り出す（diff.rs で説明済み）。
            .filter(|(_, weight)| **weight > 0.0)
            // map は、各要素を別の値に変える。ここで、(番号, dx, dy, 濃さ) の 4 つの組にする。
            .map(|(index, weight)| {
                // let (a, b) = 組; は、組を 2 つの変数に分ける。self.offset(..) は、下で定義するメソッドを呼ぶ。
                let (dx, dy) = self.offset(index);
                // 最後の式が、クロージャの戻り値。*weight は、借りた f32 の中身を取り出す。
                (index, dx, dy, *weight)
            })
    }

    // weights の番号の画素の、筆の位置からのずれ (dx, dy)。
    // -> (i64, i64) は、組を返す型。
    fn offset(&self, index: usize) -> (i64, i64) {
        // i64::try_from(x) は、usize を i64 に直す。入りきらなければ Err で、unwrap_or(値) がその代わりの値（ここでは i64 の最大）にする（clone.rs で説明済み）。
        let side = i64::try_from(self.side).unwrap_or(i64::MAX);
        let at = i64::try_from(index).unwrap_or(i64::MAX);
        // % は余り、/ は整数の割り算（切り捨て。golden.rs で説明済み）。番号 at を一辺 side で割った余りが横、商が縦。中心が (0, 0) になるように radius を引く。組が戻り値。
        (at % side - self.radius, at / side - self.radius)
    }

    // 太さから、筆の四角の一辺（画素）。半径（太さの半分）を切り上げた画素数の 2 倍 + 1。
    // &self を取らない関数。Brush::side_of(..) や Self::side_of(..) のように、型の名前で呼ぶ。
    fn side_of(width: f64) -> usize {
        // ceil() は小数の切り上げ。as usize は整数への型の変換で、小数部は捨てる（curve.rs で説明済み）。as は * より先に効くので、2 * ((width / 2.0).ceil() as usize) の順。最後の式が戻り値。
        (2 * (width / 2.0).ceil() as usize) + 1
    }

    // 太さから筆を作る。画素の中心どうしの距離 ρ（半径で割る）から、u = clamp((1 − ρ) / 0.5, 0, 1)、w = u²(3 − 2u)。
    // Self は、impl の対象の型（ここでは Brush。説明済み）。new は、型を作る関数によく付ける名前（決まりではなく慣習）。
    fn new(width: f64) -> Self {
        // 半径は、太さの半分を切り上げた整数。
        let radius = (width / 2.0).ceil() as i64;
        // Self::side_of(..) で、上の関数を呼ぶ。
        let side = Self::side_of(width);
        // -radius..=radius は、-radius から radius まで（含む）の範囲（stroke.rs で説明済み）。範囲は、そのまま並びとして使える。
        let weights = (-radius..=radius)
            // flat_map は、各 dy から並びを作り、全部を 1 本につなぐ（説明済み）。内側の map で、(dx, dy) の組を作る。move は、内側のクロージャに dy を持たせる（stroke.rs で説明済み）。上の行から、左から右の順に、四角の全部の (dx, dy) が並ぶ。
            .flat_map(|dy| (-radius..=radius).map(move |dx| (dx, dy)))
            // |(dx, dy)| で組を分け、画素ごとの濃さ w を作る。
            .map(|(dx, dy)| {
                // (dx * dx + dy * dy) as f64 は、整数の式を小数に変える。libm::sqrt は平方根（region.rs で説明済み）。画素の中心どうしの距離を半径で割った値 ρ。
                let rho = libm::sqrt((dx * dx + dy * dy) as f64) / (width / 2.0);
                // clamp(下限, 上限) は、値を範囲に収める（説明済み）。
                let u = ((1.0 - rho) / FALLOFF).clamp(0.0, 1.0);
                // as f32 は、f64 を f32 にする型の変換。最後の式が、クロージャの戻り値。
                (u * u * (3.0 - 2.0 * u)) as f32
            })
            // collect は、並びを Vec に集める。どの型にするかは、下の Self { weights, .. } で、weights が Vec<f32> の項目として使われることから決まる。
            .collect();
        // Self { a, b, c } は、項目と同じ名前の変数を渡す省略（fs_store.rs で説明済み）。最後の式なので、作った Brush がそのまま戻り値。
        Self {
            radius,
            side,
            weights,
        }
    }
}

// '_ は、長さの名前をコンパイラにまかせる印（説明済み）。ここでは名前を使わないので '_ と書く。
impl Source<'_> {
    // 画素 (x, y) の色。範囲の外は、いちばん近い縁の画素。
    // -> Px は、f32 が 4 つの配列（上の type の別名）を返す。x と y は、負や画像の外の値でもよい（i64）。
    fn at(&self, x: i64, y: i64) -> Px {
        // size は、下で定義するメソッド。組を 2 つの変数に分ける。
        let (width, height) = self.size();
        // 整数の clamp で、範囲の外の座標を、いちばん近い縁に寄せる。(行 * 幅 + 列) が画素の番号で、* 4 がバイトの位置（1 画素は 4 バイト）。as usize は、番号の型の変換。
        let offset = ((y.clamp(0, height - 1) * width + x.clamp(0, width - 1)) as usize) * 4;
        // pixels() は、画素のバイト列を借りて返す。[a..b] は、a 番目から b の手前までの一部（スライス。diff.rs で説明済み）。先頭の & で、そのまま借りる。1 画素の R・G・B・A の 4 バイト。
        let bytes = &self.image.pixels()[offset..offset + 4];
        // f32::from は、u8 を f32 に広げる（color.rs で説明済み）。255 で割って 0.0〜1.0 の透明度にする。
        let alpha = f32::from(bytes[3]) / 255.0;
        // [ ... ] は、4 つの値の配列を作る（戻り値の Px）。self.table[番号] で表を引き、線形の値にする。usize::from(u8) は、番号の型に広げる（exif.rs で説明済み）。色の 3 つに透明度を掛け（premultiplied）、最後の 1 つが透明度。
        [
            self.table[usize::from(bytes[0])] * alpha,
            self.table[usize::from(bytes[1])] * alpha,
            self.table[usize::from(bytes[2])] * alpha,
            alpha,
        ]
    }

    // 画素 (x, y) の範囲の濃さ m。範囲の外は、いちばん近い縁の画素の値。範囲が無ければ 1。
    fn density(&self, x: i64, y: i64) -> f32 {
        let (width, height) = self.size();

        self.region.map_or(1.0, |mask| {
            let near = |value: i64, len: i64| u32::try_from(value.clamp(0, len - 1)).unwrap_or(0);

            mask.get(near(x, width), near(y, height)) as f32
        })
    }

    // 運ぶ値にする、画素 (x, y) の色 × m と m。範囲の外の色は拾わない（m が 0 なら、全部 0）。
    fn weighted(&self, x: i64, y: i64) -> Carry {
        let m = self.density(x, y);
        let [red, green, blue, alpha] = self.at(x, y);

        [red * m, green * m, blue * m, alpha * m, m]
    }

    // 画像の中の画素なら、画素の番号（上の行から、左から右）。
    // Option<usize> は、番号がある（Some）か、無い（None）か（説明済み）。
    fn index(&self, x: i64, y: i64) -> Option<usize> {
        let (width, height) = self.size();
        // || は「または」（stroke.rs で説明済み）。どれかが真なら、画像の外。
        if x < 0 || y < 0 || x >= width || y >= height {
            // return は、ここで関数を抜ける（説明済み）。
            return None;
        }
        // 内側の ( ) は、(式) as usize の変換。外側の Some( ) で包んで、Option として返す。
        Some((y * width + x) as usize)
    }

    // 画像の幅と高さを、i64 の組にして返す。i64::from(u32) は、失敗しない広げ方（patch.rs で説明済み）。
    fn size(&self) -> (i64, i64) {
        (
            i64::from(self.image.width()),
            i64::from(self.image.height()),
        )
    }
}

// これも '_ を使う（説明済み）。
impl Smudger<'_> {
    // 筆を 1 つ進める。to へ、曲線上を d 進んだとして（d は、斜めの線でも刻みの分だけ伸びる）、運んでいる色を操作の前の絵へ strength^(4d/太さ) だけ残して近づけ、
    // できあがりの絵を、運んでいる色へ 1 − (1 − w)^(4d/太さ) だけ近づける。
    // &mut [Px] は、Px の並びを、書き換える形で借りる（region.rs で説明済み）。呼んだ側の並びが書き換わる。to: (i64, i64) は、組を引数で受け取る。
    fn advance(&self, carried: &mut [Carry], result: &mut [Px], to: (i64, i64), distance: f64) {
        // 小数を f32 に変える。self の項目は、self.width のように読む。
        let power = (4.0 * distance / self.width) as f32;
        // libm::powf(底, 指数) は、f32 のべき乗（color.rs で説明済み）。
        let keep = libm::powf(self.strength, power);

        // for 変数 in 並び { } は、並びの要素を 1 つずつ取り出して繰り返す（説明済み）。(index, dx, dy, weight) は、4 つの組を 4 つの変数に分ける。cells は、上で定義した、濃さが 0 より大きい画素の並び。
        for (index, dx, dy, weight) in self.brush.cells() {
            // to.0 と to.1 は、組の 1 つめと 2 つめ（説明済み）。右の ( ) で組を作り、左の ( ) で分ける。
            let (x, y) = (to.0 + dx, to.1 + dy);
            // carried[index] は、並びの index 番目を読む。Px は配列で、コピーできる（Copy）ので、読んでも carried は借りたまま使える。mix は、下で定義する関数。
            let held = mix(self.source.weighted(x, y), carried[index], keep);
            // 画像の外なら None の Option。
            let reach = self.source.index(x, y);
            // 並びの index 番目へ書く（carried は &mut なので、書き換えられる）。
            carried[index] = held;
            // if let 形 = 値 { } は、形が合うときだけ中身を取り出して実行する（説明済み）。画像の中のときだけ、できあがりの絵を更新する。
            if let Some(pixel) = reach {
                // 左の result[pixel] へ書き、右の result[pixel] は読む。covered は、下で定義する関数。
                result[pixel] = lay(result[pixel], held, covered(weight, power));
            }
        }
    }

    // できあがりの絵を、8bit の画素列にする。値が変わらなかった画素は、元のバイトのまま。
    // &[Px] は、書き換えない並びの借り方。Vec<u8> は、バイトの並びを返す。
    fn encode(&self, result: &[Px]) -> Vec<u8> {
        // usize::try_from(u32) は、入りきらなければ Err で、unwrap_or(1) が代わりの値（1）にする（説明済み）。
        let width = usize::try_from(self.source.image.width()).unwrap_or(1);
        // mut は、あとで書き換える変数。to_vec() は、借りたバイト列から Vec を作る（複製。説明済み）。値が変わらなかった画素は、この元のバイトのまま残る。
        let mut bytes = self.source.image.pixels().to_vec();
        // result.iter().enumerate() で、(番号, 値) の組を取り出す。pixel は画素の番号、color は借りた Px。
        for (pixel, color) in result.iter().enumerate() {
            // 番号から、列（幅で割った余り）と行（商）を出す。
            let (x, y) = (pixel % width, pixel / width);
            // as i64 は、usize を i64 に変える型の変換。
            let before = self.source.at(x as i64, y as i64);
            // 最後に、元の色 + (できあがり − 元の色) × m にする。
            let color = fade(before, *color, self.source.density(x as i64, y as i64));
            // != は「等しくない」。配列どうしは、4 つの値が全部同じなら等しい。
            if color != before {
                // bytes[a..b] は、バイト列の一部（スライス）。.. は + より後に効く。copy_from_slice は、同じ長さの別の並びの中身を写す（color_space.rs で説明済み）。&to_bytes(..) は、返ってきた 4 バイトをその場で借りる。
                bytes[pixel * 4..pixel * 4 + 4].copy_from_slice(&to_bytes(color));
            }
        }
        bytes
    }

    // 始まりの位置で、筆の四角の各画素が、その下の（操作の前の絵の）色をそのまま運ぶ色にする。
    fn pickup(&self, at: (i64, i64)) -> Vec<Carry> {
        // 0..n は、0 から n の手前までの範囲（終わりを含まない）。四角の画素の数 side × side だけ、番号を回す。
        (0..self.brush.side * self.brush.side)
            .map(|index| {
                let (dx, dy) = self.brush.offset(index);
                // at.0 と at.1 は、組の 1 つめと 2 つめ。最後の式が、クロージャの戻り値。
                self.source.weighted(at.0 + dx, at.1 + dy)
            })
            // collect の先は、戻り値の型 Vec<Px> から決まる（説明済み）。
            .collect()
    }

    // 筆の位置を順にたどって、できあがりの絵（線形・premultiplied）を作る。位置は 1 つずつ受け取り、溜めない（線が長くても使うメモリは一定）。最初の 1 つで拾い、残りを順に進める。空なら拾わず、元の絵のまま。
    // impl Iterator<Item = Stop> は、Stop を 1 つずつ出す並びなら何でも受け取れる引数の型（Vec や配列の借りた形でなく、brush_positions の戻り値をそのまま渡せる）。mut stops は、引数の変数を書き換えてよくする書き方で、下の next() が並びを 1 つ進める（中身を書き換える）ために要る。
    fn smear(&self, mut stops: impl Iterator<Item = Stop>) -> Vec<Px> {
        let (width, height) = self.source.size();
        // 画像の全画素 (x, y) を、上の行から左から右の順に並べ（flat_map と move は、stroke.rs で説明済み。範囲は i64）、at で色を引いて Vec に集める。: Vec<Px> は、変数の型を書く書き方で、collect の先を決める。できあがりの絵の始まりは、操作の前の絵。
        let mut result: Vec<Px> = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| self.source.at(x, y))
            .collect();
        // 最初の 1 つだけ取り出して拾う。空なら拾わず、運ぶ色は空のまま（元の絵のまま）。
        // next() は、並びの次の要素を取り出して、並びを 1 つ進める。Option で返り、並びが終わっていれば None（first() と同じ形）。map は Some のときだけ中身を変える。pickup の引数 first.0 は、組 Stop の 1 つめ（筆の位置）。unwrap_or_default は、None のとき空の Vec にする（ops_json.rs で説明済み）。
        let mut carried = stops
            .next()
            .map(|first| self.pickup(first.0))
            .unwrap_or_default();
        // 残りを順に進める（最初の位置は取り出し済み）。
        // for は、並びを持ち主ごと受け取り、next() が None を返すまで繰り返す。next() で最初の 1 つを取り出し済みなので、ここは 2 つめから。(at, distance) は、組の 2 つを分けて受け取る（説明済み）。iter() と違い借りないので、&* は要らず、at と distance はそのまま値。
        for (at, distance) in stops {
            self.advance(&mut carried, &mut result, at, distance);
        }
        result
    }
}

// 筆の位置の並び。曲線の折れ線を長さ 0.5px 以下の等間隔に割り、画素に切り下げ、同じ画素が続けば飛ばす。
// 進んだ距離 d は、前に使った位置からの曲線上の長さ（刻みの長さを足したもの。飛ばした刻みの分も足す）。切り下げた位置どうしの距離（1 か √2）にすると、斜めの線が短くしか伸びないため。
// 戻り値は、Stop を 1 つずつ出す並び（cells と同じ書き方）。+ '_ は、引数 curve を借りたまま、という印（説明済み）。
fn brush_positions(curve: &[Point]) -> impl Iterator<Item = Stop> + '_ {
    curve
        // windows(2) は、隣り合う 2 点ずつ、1 つずつずらしながら取り出す（stroke.rs で説明済み）。pair は、長さ 2 のスライス。
        .windows(2)
        // flat_map のクロージャは、1 つの窓から並び（刻みの点の並び）を返す。全部が 1 本につながる。
        .flat_map(|pair| {
            // 2 点を a と b にする。Point は Copy なので、そのまま取り出せる。
            let (a, b) = (pair[0], pair[1]);
            // hypot は √(x² + y²)（gradient.rs で説明済み）。a から b までの長さ。
            let length = libm::hypot(b.0 - a.0, b.1 - a.1);
            // 長さを STEP で割って切り上げ、u64（符号なしの 64 ビット整数）にして、max(1) で少なくとも 1 刻みにする（stroke.rs で説明済み）。
            let steps = ((length / STEP).ceil() as u64).max(1);
            // 刻みの点と、次の刻みの点までの長さ。
            // 0..steps の k ごとに、(刻みの点, 長さ) の組を作る。move は、クロージャに a・b・length・steps を持たせる（クロージャが flat_map の外へ渡るため）。
            (0..steps).map(move |k| {
                // as は / より先に効く（stroke.rs で説明済み）。t は、a から b までの割合（0 以上 1 未満）。
                let t = k as f64 / steps as f64;
                // (点, 長さ) の組が、クロージャの戻り値。点は、a から b へ割合 t だけ進んだ所（線形補間）。長さは、1 刻みの分。
                (
                    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t),
                    length / steps as f64,
                )
            })
        })
        // chain は、並びの後ろに別の並びをつなぐ（説明済み）。last() は、最後の要素（Option）。Option は 0 個か 1 個の並びとして chain に渡せる（pr.rs で説明済み）。Some なら、終点 (点, 0.0) が 1 つ後ろに付く。*end は、借りた点の中身。
        .chain(curve.last().map(|end| (*end, 0.0)))
        // |((x, y), forward)| は、組の中の組も、まとめて分ける。floor() は切り下げ。as i64 で画素の番号にする。(画素, 長さ) の組に変える。
        .map(|((x, y), forward)| ((x.floor() as i64, y.floor() as i64), forward))
        // scan は、状態を持ち回しながら要素を 1 つずつ変える（region.rs で説明済み）。最初の状態は (None, 0.0)。state は、(前の筆の位置, 溜めた長さ) の組を、書き換える形で借りた値（&mut）。引数に型を書いた state: &mut (..) で、None の中身の型が決まる。(at, forward) は、次の要素の組を分けて受け取る。
        .scan(
            (None, 0.0),
            |state: &mut (Option<(i64, i64)>, f64), (at, forward)| {
                // state.0 は前の位置（Option）。Some(at) と == や != で比べられる。違えば、新しい画素（前が None のときも違う）。
                let fresh = state.0 != Some(at);
                // 溜めた長さを、変数に控える。
                let distance = state.1;
                // state は &mut なので、state.0 = 値 で書き換えられる。
                state.0 = Some(at);
                // if は、値を返す式（説明済み）。新しい画素なら、溜めた長さを forward から数え直し、同じ画素なら足していく。
                state.1 = if fresh { forward } else { distance + forward };
                // then_some(値) は、fresh が true なら Some(値)、false なら None（説明済み）。外側の Some は、scan に「並びを続ける」と伝える（None を返すと、並びがそこで終わる）。中の Option が、並びの要素になる。
                Some(fresh.then_some((at, distance)))
            },
        )
        // flatten は、Option の並びから、Some の中身だけを取り出して並べる（None は捨てる）。同じ画素が続いた所の要素が消える。
        .flatten()
}

// 計算の量（筆の位置の数 × 筆の四角の画素数）が上限を超えるなら断る。
// Result<(), SmudgeError> の () は、中身の無い値（説明済み）。通れば Ok(())、断るなら Err。
fn check_work(curve: &[Point], width: f64) -> Result<(), SmudgeError> {
    check_work_with(curve, width, MAX_WORK)
}

// 数えずに足し算だけで断れるか。筆の位置の数は、必ず 1 + 「区間ごとの max(|Δfloor x|, |Δfloor y|) の合計」以上。合計が limit 以上なら 1 + 合計 > limit なので、確実に断れる（1e8 px の線でも、位置を作らずに済む）。
fn exceeds_by_moves(curve: &[Point], limit: usize) -> bool {
    // 画素の番号は brush_positions と同じ as i64 で切り下げる。差は i128 で引き、合計は saturating_add で足す（あふれない）。
    // クロージャの引数に型を書く |point: Point|（説明済み）。点の x と y を切り下げて、画素の番号の組 (i64, i64) にする。as i64 は brush_positions と同じ切り下げ（説明済み）。名前 floor は、f64 の floor() とは別の、この変数の名前。
    let floor = |point: Point| (point.0.floor() as i64, point.1.floor() as i64);
    // fold(初めの値, |積み上げ, 要素| 式) は、要素を 1 つずつ見て、積み上げた値を次へ渡す（diff.rs で説明済み）。0u128 は、数の後ろの型の印（40u32 と同じ）で、128 ビットの符号なしの整数 0 から始める。windows(2) の pair は、隣り合う 2 点（説明済み）。
    let total = curve.windows(2).fold(0u128, |sum, pair| {
        let (a, b) = (floor(pair[0]), floor(pair[1]));
        // i128::from(x) は、i64 を 128 ビットの符号つき整数に、値を変えずに広げる（From は説明済み）。i64 どうしの引き算は、-1e9 と 1e9 のように離れると i64 の範囲を超えうるので、広げてから引く。unsigned_abs() は、符号なしの絶対値（test_jpeg.rs で説明済み）で、型は u128。.max(相手) は、2 つの大きい方。x と y の動きの大きい方が、その区間の筆の位置の増える数。
        let steps = (i128::from(b.0) - i128::from(a.0))
            .unsigned_abs()
            .max((i128::from(b.1) - i128::from(a.1)).unsigned_abs());
        // saturating_add は、あふれたら最大値で止まる足し算（fs_io.rs で説明済み）。クロージャの最後の式が、次へ渡す積み上げの値。
        sum.saturating_add(steps)
    });

    // limit as u128 は、usize を u128 に広げる（値は変わらない）。左の total が u128 なので、型をそろえて比べる。as は >= より先に動く。
    total >= limit as u128
}

// 上限 max_work を引数に取る check_work の本体（テストが小さな上限で境目を確かめるため）。先に exceeds_by_moves で断り、通ったものは、今までどおり limit + 1 個まで数える。
fn check_work_with(curve: &[Point], width: f64, max_work: usize) -> Result<(), SmudgeError> {
    // Brush::side_of は、型に付いた関数を道（::）で呼ぶ形（説明済み）。筆の四角の 1 辺の画素数。
    let side = Brush::side_of(width);
    // usize の割り算（切り捨て）。許される筆の位置の数。
    let limit = max_work / (side * side);
    if exceeds_by_moves(curve, limit) {
        return Err(SmudgeError::TooHeavy);
    }
    // take(n) は先頭の n 個だけ取り、count() は個数を数える（説明済み）。limit + 1 個で止めるので、超えたかどうかだけ分かる。
    if brush_positions(curve).take(limit + 1).count() > limit {
        // return Err(..) は、ここで関数を抜けて失敗を返す（説明済み）。
        return Err(SmudgeError::TooHeavy);
    }
    // 最後の式 Ok(()) が戻り値。上限以下なら成功（値は無い）。
    Ok(())
}

// 点を曲線にする。2 点未満なら誤り（曲線の関数は、1 点ならそのまま 1 点を返す）。
fn checked_curve(points: &[Point]) -> Result<Vec<Point>, SmudgeError> {
    // map_err は、Err の中身だけを変える。SmudgeError::Curve は、中に値を持つ形を作る関数のように、関数として渡せる（patch.rs で説明済み）。? は Err ならここで返る（説明済み）。
    let curve = curve_points(points).map_err(SmudgeError::Curve)?;
    // len() は、要素の数。
    if curve.len() < 2 {
        // 形の中に、別の形を包んで返す。
        return Err(SmudgeError::Curve(CurveError::TooFewPoints));
    }
    Ok(curve)
}

// 画像を作る前の確かめ。通れば、筆が通る曲線（折れ線）を返す。
// 引数 3 つを確かめて、通れば曲線（Vec<Point>）を返す。失敗は SmudgeError。
fn checked_input(points: &[Point], width: f64, strength: f64) -> Result<Vec<Point>, SmudgeError> {
    // a..=b は、a から b まで（含む）の範囲。NaN はどの範囲にも入らないので、ここで断られる。
    if !(MIN_WIDTH..=MAX_WIDTH).contains(&width) {
        return Err(SmudgeError::WidthOutOfRange);
    }
    // NaN は <= や > で比べると、どちらも false になるので、先に is_nan で調べる。
    if strength.is_nan() || strength <= 0.0 || strength > 1.0 {
        return Err(SmudgeError::StrengthOutOfRange);
    }
    // ? は Err ならここで返る（説明済み）。曲線にできないときは、ここで断る。
    let curve = checked_curve(points)?;
    // check_work の成功は () なので、値は受けずに ? だけ付ける（rust-guide の 57 で説明済み）。
    check_work(&curve, width)?;

    // 最後の式。確かめを通った曲線を返す。
    Ok(curve)
}

// 筆の濃さ w が、power = 4d/太さ の間に画素を近づける割合。1 − (1 − w)^power。
fn covered(weight: f32, power: f32) -> f32 {
    // >= は「以上」。return は、ここで関数を抜ける。
    if weight >= 1.0 {
        return 1.0;
    }
    // powf は説明済み。最後の式が戻り値。
    1.0 - libm::powf(1.0 - weight, power)
}

// from から to へ、amount だけ近づけた色。from + (to − from) × amount。
// Px は配列で、コピーして渡される（値渡し）。
// 4 つの色も、5 つの運ぶ値も、同じ式で混ぜるので、長さ N を型の引数にしている（const N: usize は、配列の長さを受け取る書き方）。
fn mix<const N: usize>(from: [f32; N], to: [f32; N], amount: f32) -> [f32; N] {
    // from_fn(|i| 式) は、番号 i（0〜3）から値を作って、長さ 4 の配列にする（color.rs で説明済み。長さは、戻り値の型 Px から決まる）。from[i] は、i 番目の値。4 つの値それぞれを、from から to へ amount の割合だけ近づける。
    from_fn(|i| from[i] + (to[i] - from[i]) * amount)
}

// 運ぶ値の 4 つを 5 つめの q で割った色を、amount × min(q, 1) だけ result へ置く。q が 1e-6 以下なら置かない。
fn lay(result: Px, held: Carry, amount: f32) -> Px {
    let q = held[4];

    if q <= MIN_DENSITY {
        return result;
    }

    mix(result, from_fn(|i| held[i] / q), amount * q.min(1.0))
}

// 元の色 + (できあがり − 元の色) × m。m が 1 以上なら、できあがりのまま（範囲が無いときと、バイトまで同じにする）。
fn fade(before: Px, result: Px, m: f32) -> Px {
    if m >= 1.0 {
        return result;
    }

    mix(before, result, m)
}

// 線形・premultiplied の色を、straight alpha の sRGB 8bit にする。透明度が 0 に丸まる色は、0 のバイトにする。
// [u8; 4] は、u8 が 4 つの配列（R・G・B・A）。
fn to_bytes(color: Px) -> [u8; 4] {
    // color[3] は、4 つめ（透明度）。f32 にも clamp がある。
    let alpha = color[3].clamp(0.0, 1.0);
    // round() は四捨五入（color.rs で説明済み）。as u8 は、0〜255 の整数に変える型の変換（範囲の外は端に寄る）。
    let alpha8 = (alpha * 255.0).round() as u8;
    if alpha8 == 0 {
        // 4 つの 0 の配列を返して、ここで関数を抜ける。
        return [0, 0, 0, 0];
    }
    // |value: f32| 式 は、引数の型を書いたクロージャ（その場で書く無名関数）。外の変数 alpha を使える。変数 channel に入れて、下で 3 回呼ぶ。透明度で割って straight に戻し、0〜1 に収めて、8bit の sRGB にする。
    let channel = |value: f32| linear_to_srgb((value / alpha).clamp(0.0, 1.0));
    // 4 つの配列を作って返す。3 つは channel で変えた色、最後は 8bit の透明度。
    [
        channel(color[0]),
        channel(color[1]),
        channel(color[2]),
        alpha8,
    ]
}

// 筆の位置（曲線の点を画素に切り下げたもの）の最小と最大に、筆の半径を足して、[0, len) に切る。(始まり, 長さ)。
// 引数が長いので、1 行に 1 つずつ並べている（説明済み）。
// values: impl Iterator<Item = f64> + Clone は、f64 を 1 つずつ出す並びなら何でも受け取る型（説明済み）。+ Clone は「複製できる並び」という条件を足す。最小と最大を取るために、同じ並びを 2 回たどるので要る。
// radius は筆の半径、len は画像の幅か高さ。戻り値の Option<(u32, u32)> は、(始まり, 長さ) の組が「ある」か、画像に届かず「無い」か。
fn reach_axis(
    values: impl Iterator<Item = f64> + Clone,
    radius: i64,
    len: u32,
) -> Option<(u32, u32)> {
    // map は、並びの要素を 1 つずつ変える（まだ動かない並びを作る）。value.floor() は切り下げで、as i64 で整数にする（説明済み）。floors は、切り下げた位置の並び。
    let floors = values.map(|value| value.floor() as i64);
    // floors.clone() で並びを複製して、min() で最小を取る。min() は Option を返す（空なら None）ので、? で None ならここで関数ごと None を返す（Option にも ? が使える）。最小から半径を引くと四角の左（上）端。.max(0) は、大きい方を取るので、0 未満を 0 に切る。
    let from = (floors.clone().min()? - radius).max(0);
    // max() は並びを使い切るので、clone しない（min は clone した方で済ませてある）。最大に半径と 1 を足して、.min(i64::from(len)) で画像の幅（高さ）以下に切る。i64::from は広げる変換（説明済み）。1 を足すのは、終わりを「含まない」位置にするため。
    let to = (floors.max()? + radius + 1).min(i64::from(len));
    // 始まりが終わり以上なら、四角が空（画像に届かない）。
    if from >= to {
        // None を返す。画像に届かない印。
        return None;
    }

    // Some((a, b)) は、「ある」の中に組（始まり, 長さ）を入れて返す。u32::try_from(x).ok()? は、u32 に入りきらなければ None で抜ける（説明済み）。
    Some((u32::try_from(from).ok()?, u32::try_from(to - from).ok()?))
}

// 筆が触れうる画素の四角。曲線の点を囲む四角に、筆の半径を足し、画像に切ったもの。
// 引数の (cols, rows): (u32, u32) は、組（タプル）で受け取って、その場で 2 つの名前に分ける書き方（説明済みの [a, b] と同じ考え方）。cols は画像の幅、rows は高さ。戻り値の Option<Bounds> は、四角か、画像に届かない None。
fn reach_bounds(curve: &[Point], width: f64, (cols, rows): (u32, u32)) -> Option<Bounds> {
    // 半径は、筆の四角の 1 辺の半分。i64::try_from は、入りきらなければ Err（説明済み）。ok()? で None にして抜ける。
    let radius = i64::try_from(Brush::side_of(width) / 2).ok()?;
    // curve.iter().map(|point| point.0) は、点の x だけの並び（.0 は組の 1 つ目。説明済み）。(x, across) は、組を 2 つの名前に分けて受け取る。x は始まり、across は横の長さ。
    let (x, across) = reach_axis(curve.iter().map(|point| point.0), radius, cols)?;
    // y も同じ形。.1 は組の 2 つ目。down は縦の長さ。
    let (y, down) = reach_axis(curve.iter().map(|point| point.1), radius, rows)?;

    // Bounds { 項目: 値, ... } で struct の値を作る（説明済み）。最後の式なので、Some(..) に包んで返す。
    Some(Bounds {
        height: down,
        width: across,
        x,
        y,
    })
}

/// `smudge_image` と同じ入力の確かめをして（画像は作らない）、変わりうる画素の四角（bbox）を返す。曲線を囲む四角に筆の半径を足し、画像（`size` = 幅と高さ）に切ったもの。画像に届かなければ `None`。
/// # Errors
/// `smudge_image` の、画像を作る前の誤りと同じ（曲線にできないとき、`width` か `strength` が範囲の外か NaN のとき、計算の量が上限を超えるとき）。
pub fn smudge_reach(
    points: &[Point],
    width: f64,
    strength: f64,
    size: (u32, u32),
) -> Result<Option<Bounds>, SmudgeError> {
    // 画像を作る前の確かめは、smudge_image と同じ関数 checked_input を通る。? は、Err ならここで返る。
    let curve = checked_input(points, width, strength)?;

    // Ok(..) で成功を返す。reach_bounds の Option<Bounds> を、そのまま Ok の中に入れる（戻り値の Result<Option<Bounds>, _> と同じ形）。&curve は Vec を借りる。
    Ok(reach_bounds(&curve, width, size))
}

/// 曲線に沿って筆を 1 回なでて、色を引きのばす。`points` は 2 つ以上（`curve_points` で曲線にする）。`width` は筆の直径（1〜500 px）、`strength` は 0 より大きく 1 以下。
/// 筆の半径の外の画素は、元のバイトのまま。`region` はマスク（範囲の濃さ m）で、`Some` なら範囲の外の色を拾わず、できあがりを元の色から m だけ近づける。`None` は、どこも m = 1。
/// # Errors
/// 曲線にできないとき、`width` か `strength` が範囲の外か NaN のとき、計算の量が上限（筆の位置の数 × 筆の四角の画素数が 2^30）を超えるとき、画像を作れないとき。
// pub fn は、外のファイルからも呼べる関数。&Image と &[Point] は、借りた値（読むだけ）。Result<Image, SmudgeError> は、成功なら新しい Image、失敗なら SmudgeError。
pub fn smudge_image(
    image: &Image,
    points: &[Point],
    width: f64,
    strength: f64,
    region: Option<&Mask>,
) -> Result<Image, SmudgeError> {
    // 画像を作る前の確かめ（太さ・濃さ・曲線・計算の量）は、画像の無い smudge_reach と同じ関数。
    let curve = checked_input(points, width, strength)?;
    // Brush::new は、筆の濃さの表を作る。check_work（checked_input の中）は、表を作る前に断るだけで、作るのはここ。
    let brush = Brush::new(width);
    // Smudger { 項目: 値, ... } で、struct の値を作る。brush と image は、項目と同じ名前の変数を渡す省略。Source { .. } は、入れ子で作る。strength as f32 は、f64 を f32 にする型の変換。
    let smudger = Smudger {
        brush,
        source: Source {
            image,
            region,
            table: linear_table(),
        },
        strength: strength as f32,
        width,
    };
    // 筆の位置は Vec に集めず、並びのまま smear に渡す（長い線でもメモリが増えない）。smear の結果（Vec<Px>）を、その場で借りて encode に渡す。内側から順に動く。
    let bytes = smudger.encode(&smudger.smear(brush_positions(&curve)));

    // 最後の式が戻り値。Image::new は Result を返すので、map_err で SmudgeError の形に包む（Err のときだけ変わる）。
    Image::new(image.width(), image.height(), bytes).map_err(SmudgeError::Image)
}

// #[cfg(test)] は、テストのときだけ組み込む印（gradient.rs で説明済み）。
#[cfg(test)]
// mod 名前 { } は、まとまり（説明済み）。テストをここに集める。
mod tests {
    // use super::{..} は、1 つ上（このファイルの本体）の名前をまとめて使う（region.rs で説明済み）。
    // smudge_reach は、画像を作らずに四角（bbox）だけを返す関数。テストで使うので足した。
    use super::{
        MAX_WORK, SmudgeError, brush_positions, check_work_with, exceeds_by_moves, smudge_image,
        smudge_reach,
    };
    use crate::curve::CurveError;
    use crate::image::Image;
    use crate::region::{Point, coverage_mask};

    // const は、テストの中でも書ける。[u8; 4] は、4 バイトの配列（R・G・B・A）。BLUE も同じ形。
    const RED: [u8; 4] = [200, 30, 30, 255];
    const BLUE: [u8; 4] = [30, 30, 200, 255];

    // 左の left_width 列が左の色、残りが右の色の画像。
    // u32 は、符号なしの 32 ビット整数。#[test] の無い関数は、テストの補助で、呼ばれたときだけ動く。
    fn split(width: u32, height: u32, left_width: u32, left: [u8; 4], right: [u8; 4]) -> Image {
        // Vec::new() は、空の Vec（説明済み）。型は、下の extend_from_slice から Vec<u8> と決まる。
        let mut pixels = Vec::new();
        // for _ in 範囲 は、取り出した値を使わずに、回数だけ繰り返す（clone.rs で説明済み）。高さの回数だけ、行を作る。
        for _ in 0..height {
            for x in 0..width {
                // if は値を返す式なので、そのまま引数に書ける（説明済み）。左の列なら left、そうでなければ right を借りて、並びの終わりに足す（4 バイト）。
                pixels.extend_from_slice(if x < left_width { &left } else { &right });
            }
        }
        // expect("文") は、Err なら文を出してテストを落とし、Ok なら中の値を返す（failure.rs で説明済み）。最後の式が戻り値。
        Image::new(width, height, pixels).expect("作れる")
    }

    // 画素ごとに色と透明度が違う画像。
    fn patterned(width: u32, height: u32) -> Image {
        let mut pixels = Vec::new();
        // 画素の数だけ回す。
        for index in 0..(width * height) {
            // u8::try_from は、入りきるときだけ Ok（test_jpeg.rs で説明済み）。* と % は同じ強さで、左から順に (index * 37) % 251。0〜250 になるので入りきる。unwrap_or(0) は、入らないときの代わりの値。
            let value = u8::try_from(index * 37 % 251).unwrap_or(0);
            // [a, b, c, d][番号] は、配列を作って、すぐ番号で 1 つ取り出す。番号は、index を 4 で割った余り。4 つの透明度が順にくり返される。
            let alpha = [255, 255, 128, 255][usize::try_from(index % 4).unwrap_or(0)];
            // &[ ... ] は、その場で作った配列を借りる。1 画素の 4 バイト。
            pixels.extend_from_slice(&[value, 255 - value, 90, alpha]);
        }
        Image::new(width, height, pixels).expect("作れる")
    }

    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        // 画素 (x, y) の最初のバイトの位置。as usize は、u32 を usize に変える。
        let at = ((y * image.width() + x) * 4) as usize;
        // 4 つのバイトを順に読んで、配列にして返す。
        [
            image.pixels()[at],
            image.pixels()[at + 1],
            image.pixels()[at + 2],
            image.pixels()[at + 3],
        ]
    }

    // 変わった画素の (x, y) の一覧。
    // Vec<(u32, u32)> は、組の並び。
    fn changed(before: &Image, after: &Image) -> Vec<(u32, u32)> {
        let mut found = Vec::new();
        for y in 0..before.height() {
            for x in 0..before.width() {
                // 配列どうしの != は、4 バイトのどれかが違えば true。
                if pixel(before, x, y) != pixel(after, x, y) {
                    // push は、並びの終わりに 1 つ足す。(x, y) は組。
                    found.push((x, y));
                }
            }
        }
        found
    }

    // 始まり (10.5, 20.5) から、元の色との差（赤・緑・青・透明度のバイトの差の最大）が threshold 以上残る画素までの距離の最大。
    fn farthest(before: &Image, after: &Image, threshold: f64) -> f64 {
        changed(before, after)
            .iter()
            // iter() で借り、filter には借りの借りが渡るので、|&&(x, y)| で外して組を分ける（exif.rs で説明済み）。
            .filter(|&&(x, y)| {
                // 組を作って、すぐ 2 つの変数に分ける。old と new は、4 バイトの配列。
                let (old, new) = (pixel(before, x, y), pixel(after, x, y));
                // 0..4 の番号 i ごとに、バイトの差の絶対値（abs_diff。説明済み）を出し、max() で最大を取る。max() は Option を返す（空なら None）ので、unwrap_or(0) で代わりの値を決める。4 チャンネルの差の最大が gap。
                let gap = (0..4).map(|i| old[i].abs_diff(new[i])).max().unwrap_or(0);
                // f64::from は、u8 を f64 に広げる。比べた結果（bool）が、filter の戻り値。
                f64::from(gap) >= threshold
            })
            // |&(x, y)| は、借りた組から中身を取り出す（api.rs で説明済み）。始まり (10, 20) からの距離を出す。
            .map(|&(x, y)| libm::hypot(f64::from(x) - 10.0, f64::from(y) - 20.0))
            // fold(初めの値, 関数) は、積み上げて 1 つの値にする。f64::max を渡して、最大を取る（stroke.rs で説明済み）。この値が戻り値。
            .fold(0.0, f64::max)
    }

    // #[test] は、テストの関数の印。関数の名前は日本語で書く（決まり。project_json.rs で説明済み）。
    #[test]
    fn 一色の上では何も変わらない() {
        // 配列の配列。RED は、上で作った定数。
        let colors = [
            RED,
            [10, 200, 90, 128],
            [0, 0, 0, 0],
            [50, 60, 70, 0],
            [255, 255, 255, 255],
            [77, 77, 77, 64],
            [255, 0, 128, 1],
        ];
        // 配列を 1 つずつ取り出して繰り返す。
        for color in colors {
            // 左の幅が全体の幅なので、全体が 1 色の画像。
            let image = split(30, 30, 30, color, color);
            // (f64, f64) の組の配列。曲線が通る点。
            let line = [(2.0, 3.0), (15.5, 20.0), (28.0, 9.0)];
            // &line は、配列を &[Point] として借りる。
            let out = smudge_image(&image, &line, 9.0, 0.7, None).expect("できる");
            // assert_eq!(左, 右) は、等しくなければテストを落とす（説明済み）。Image どうしを == で比べられる。
            assert_eq!(out, image);
        }
    }

    #[test]
    fn strengthが大きいほど遠くまで伸びる() {
        // 左の 12 列が赤、残りが青。
        let image = split(128, 41, 12, RED, BLUE);
        let line = [(10.5, 20.5), (120.5, 20.5)];
        let weak = smudge_image(&image, &line, 9.0, 0.3, None).expect("できる");
        let strong = smudge_image(&image, &line, 9.0, 0.9, None).expect("できる");
        // 赤と青の差は最大 170。その 5% 以上、元の色との差が残る最も遠い画素で比べる。
        // 小数の割り算（8.5）。
        let threshold = 170.0 / 20.0;
        let near = farthest(&image, &weak, threshold);
        // assert!(条件, 文) は、条件が false なら文を出して落ちる。{near} は、変数を埋める（説明済み）。
        assert!(near > 3.0, "{near}");
        // 文を付けない形。
        assert!(farthest(&image, &strong, threshold) > near + 20.0);
    }

    #[test]
    fn strengthが1なら始まりの色を最後まで運ぶ() {
        let image = split(80, 41, 20, RED, BLUE);
        let line = [(8.5, 20.5), (70.5, 20.5)];
        let out = smudge_image(&image, &line, 5.0, 1.0, None).expect("できる");
        // 配列と配列を、assert_eq! で比べる。
        assert_eq!(pixel(&out, 70, 20), RED);
        assert_eq!(pixel(&out, 45, 20), RED);
        assert_eq!(pixel(&out, 75, 20), BLUE);
    }

    #[test]
    fn 筆の半径の外は変化0() {
        let image = patterned(60, 40);
        let line = [(20.5, 20.5), (40.5, 20.5)];
        let out = smudge_image(&image, &line, 6.0, 0.8, None).expect("できる");
        let moved = changed(&image, &out);
        // ! は「でない」。is_empty() は、空か。つまり、何か変わった画素がある。
        assert!(!moved.is_empty());
        // 組の並びを、1 つずつ (x, y) に分けて取り出す。moved は、ここで使い切る。
        for (x, y) in moved {
            // 線の芯（画素の中心 (20.5, 20.5)〜(40.5, 20.5)）から、半径 3 未満。
            // abs() は絶対値。f64::from(u32) は、小数に広げる変換。
            let dx = (f64::from(x) + 0.5 - 30.5).abs() - 10.0;
            let dy = f64::from(y) - 20.0;
            // dx.max(0.0) は、f64 の大きいほう（負なら 0）。最後の文字列は、落ちたときに出す文で、( ) は文字としての括弧。
            assert!(libm::hypot(dx.max(0.0), dy) < 3.0, "({x}, {y})");
        }
    }

    #[test]
    fn 始まりで色が変わらない() {
        let image = patterned(30, 30);
        // 2 点とも同じ画素（10, 10）の中なので、筆の位置は 1 つだけ。拾うだけで、何も塗らない。
        // &[ ... ] は、その場で作った配列を借りる（点が 2 つ）。
        let out =
            smudge_image(&image, &[(10.2, 10.2), (10.4, 10.3)], 9.0, 0.5, None).expect("できる");
        assert_eq!(out, image);
    }

    #[test]
    fn 画像の外に出る線でも縁の色で計算する() {
        let image = patterned(40, 10);
        let out =
            smudge_image(&image, &[(-20.0, 5.0), (60.0, 5.0)], 7.0, 0.8, None).expect("できる");
        let moved = changed(&image, &out);
        assert!(!moved.is_empty());
        // all(条件) は、全部が条件を満たすか（説明済み）。|&(_, y)| は、借りた組から y だけ取り出す（x は使わない _）。(2..=8) は、2 から 8 まで（含む）。
        assert!(moved.iter().all(|&(_, y)| (2..=8).contains(&y)));
        // expect を付けずに、Result のまま変数に入れる。
        let outside = smudge_image(&image, &[(-100.0, -100.0), (-50.0, -100.0)], 7.0, 0.8, None);
        // ここで expect で中身を取り出して比べる。
        assert_eq!(outside.expect("できる"), image);
    }

    #[test]
    fn 誤りは種類ごとに返す() {
        let image = patterned(20, 20);
        let line = [(1.0, 1.0), (15.0, 15.0)];
        // 引数の型を書いたクロージャ（stroke.rs で説明済み）。外の変数 image を借りて、smudge_image を呼ぶ。同じ呼び方を何度も使うので、変数 run にまとめた。
        let run = |points: &[(f64, f64)], width: f64, strength: f64| {
            smudge_image(&image, points, width, strength, None)
        };
        // Result どうしを assert_eq! で比べる（Ok の中の Image と、Err の中の SmudgeError が、どちらも比べられる型なので書ける）。点が 1 つなので、曲線にできない誤り。
        assert_eq!(
            run(&[(1.0, 1.0)], 5.0, 0.5),
            Err(SmudgeError::Curve(CurveError::TooFewPoints))
        );
        // 配列を 1 つずつ取り出して繰り返す。f64::NAN は「数でない値」（gradient.rs で説明済み）。太さの下限より小さい値・上限より大きい値・NaN は、どれも範囲の外。
        for width in [0.0, 0.9, 501.0, f64::NAN] {
            assert_eq!(run(&line, width, 0.5), Err(SmudgeError::WidthOutOfRange));
        }
        // 濃さは、0 以下・1 より大きい値・NaN が誤り。
        for strength in [0.0, -0.5, 1.1, f64::NAN] {
            assert_eq!(
                run(&line, 5.0, strength),
                Err(SmudgeError::StrengthOutOfRange)
            );
        }
        // is_ok() は、Ok かどうか。境目の値（太さ 1・濃さ 1）は通る。
        assert!(run(&line, 1.0, 1.0).is_ok());
        // 上の境目（太さ 500）も通る。
        assert!(run(&line, 500.0, 0.001).is_ok());
    }

    #[test]
    fn 計算の量が上限を超えたら誤り() {
        let image = patterned(10, 10);
        // 太さ 500 の四角は 501×501 画素。筆の位置が 4,277 を超えると 2^30 を超える。
        let long = [(0.0, 5.0), (5000.0, 5.0)];
        // 形（TooHeavy）まで比べる。
        assert_eq!(
            smudge_image(&image, &long, 500.0, 0.5, None),
            Err(SmudgeError::TooHeavy)
        );
        let short = [(0.0, 5.0), (20.0, 5.0)];
        // 短い線なら、同じ太さでも通る。
        assert!(smudge_image(&image, &short, 500.0, 0.5, None).is_ok());
    }

    #[test]
    fn 変わる画素は全部_reach_の四角の中にある() {
        // patterned は、画素ごとに色と透明度が違う画像を作る補助（このファイルの上のほうで定義）。
        let image = patterned(60, 40);
        // 筆の通り道の例を 3 つ、配列に入れる。要素は vec! の Vec で、(x, y) の組の並び。直線・折れ線・画像の左の外から入る線。
        let lines = [
            vec![(20.5, 20.5), (40.5, 20.5)],
            vec![(3.2, 35.9), (30.0, 5.5), (58.0, 30.0)],
            vec![(-10.0, 10.0), (20.0, 12.0)],
        ];
        // for line in lines は、配列の要素（Vec）を 1 つずつ取り出して回す（説明済み）。
        for line in lines {
            // smudge_image で画像を作る。&line は Vec を借りて、スライス &[Point] として渡す。expect("できる") は、Err ならテストを落とす（説明済み）。
            let out = smudge_image(&image, &line, 7.0, 0.8, None).expect("できる");
            // 同じ入力で四角だけを求める。(60, 40) は画像の (幅, 高さ) の組。1 つめの expect が Result を開き、2 つめの expect が Option を開く（Option の expect は、None なら文を出して落ちる）。
            let reach = smudge_reach(&line, 7.0, 0.8, (60, 40))
                .expect("できる")
                .expect("画像に届く");
            // changed は、変わった画素の (x, y) の一覧を返す補助。(x, y) は、組を 2 つの名前に分けて受け取る for の書き方。
            for (x, y) in changed(&image, &out) {
                // assert!(条件, メッセージ) は、落ちたときにメッセージも出す（説明済み）。(a..b).contains(&x) は、x が a 以上 b 未満か（..= と違って b を含まない）。&& は「かつ」。x の範囲は、四角の左端から右端の手前まで。
                assert!(
                    (reach.x..reach.x + reach.width).contains(&x)
                        && (reach.y..reach.y + reach.height).contains(&y),
                    // メッセージの {x} は、変数 x をそのまま埋める（説明済み）。落ちたとき、どの画素かが分かる。
                    "({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn reach_は線を囲む四角に筆の半径を足して画像に切る() {
        // 線は 2 点の配列。(20.5, 20.5) の組が 1 点。
        let line = [(20.5, 20.5), (40.5, 22.5)];
        // 太さ 6 の半径は 3。x は 20〜40、y は 20〜22 に切り下がるので、x 17〜43、y 17〜25。
        // (100, 100) は画像の大きさ。expect で Result を開くと、Option<Bounds> が残る。
        let bounds = smudge_reach(&line, 6.0, 0.8, (100, 100)).expect("できる");
        // bounds.map(|b| (...)) は、Some の中だけを組に変える（None なら None のまま）。Some((17, 17, 27, 9)) と比べる。組は (x, y, 幅, 高さ) の順。
        assert_eq!(
            bounds.map(|b| (b.x, b.y, b.width, b.height)),
            Some((17, 17, 27, 9))
        );
        // 画像の縁で切る。
        let edge = smudge_reach(&line, 6.0, 0.8, (30, 20)).expect("できる");
        assert_eq!(
            edge.map(|b| (b.x, b.y, b.width, b.height)),
            Some((17, 17, 13, 3))
        );
    }

    #[test]
    fn 筆が画像に届かなければ_reach_は_none() {
        let far = [(-100.0, -100.0), (-50.0, -100.0)];
        // far は画像の左上の外にある線。Ok(None) は「成功で、四角は無い」。assert_eq! は、Result<Option<Bounds>, SmudgeError> どうしを == で比べる（PartialEq の derive は説明済み）。
        assert_eq!(smudge_reach(&far, 7.0, 0.8, (40, 10)), Ok(None));
        // 半径の分だけ届くなら、四角はある。
        let near = [(-3.0, 5.0), (-2.0, 5.0)];
        // matches!(値, 形) は、値が形に合うかを bool にする（説明済み）。Ok(Some(_)) の _ は、中身は何でもよいという意味。
        assert!(matches!(
            smudge_reach(&near, 7.0, 0.8, (40, 10)),
            Ok(Some(_))
        ));
    }

    #[test]
    fn reach_も_smudge_image_と同じ入力の誤りを返す() {
        // 有効な線（2 点）。下の 4 つの確かめで、smudge_image と同じ誤りが返ることを比べる。
        let line = [(1.0, 1.0), (15.0, 15.0)];
        assert_eq!(
            // &[(1.0, 1.0)] は、1 点だけの配列を借りて、スライスとして渡す。1 点では曲線にできない。Err(..) の中に、形を二重に包んだ値を比べる。
            smudge_reach(&[(1.0, 1.0)], 5.0, 0.5, (20, 20)),
            Err(SmudgeError::Curve(CurveError::TooFewPoints))
        );
        assert_eq!(
            smudge_reach(&line, 0.5, 0.5, (20, 20)),
            Err(SmudgeError::WidthOutOfRange)
        );
        assert_eq!(
            // f64::NAN は、「数でない値」の定数。
            smudge_reach(&line, 5.0, f64::NAN, (20, 20)),
            Err(SmudgeError::StrengthOutOfRange)
        );
        assert_eq!(
            // 太さ 500 で 5000 px の長い線は、計算の量が上限を超える。
            smudge_reach(&[(0.0, 5.0), (5000.0, 5.0)], 500.0, 0.5, (10, 10)),
            Err(SmudgeError::TooHeavy)
        );
    }

    // 線形合同法の乱数（種を固定するので、毎回同じ折れ線ができる）。state を進めて、上の 31 ビットを返す。
    // state: &mut u64 は、u64 を書き換える形で借りた引数（説明済み）。*state = 式 は、借りた先の値を書き換える（* で中身を指す）。
    // wrapping_mul と wrapping_add は、あふれたら最大値の先で 0 に戻って続ける掛け算・足し算（2^64 で割った余り）。普通の * と + は、デバッグ版ではあふれると止まる（パニック）ので、乱数では wrapping_ を使う。数の中の _ は、桁の区切りで、値は変わらない。
    fn draw(state: &mut u64) -> u64 {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        // >> 33 は、ビットを右に 33 個ずらす（上の 31 ビットだけが残る）。下の桁は偏りやすいので、上を使う。
        *state >> 33
    }

    // base の近くの座標。整数ちょうど、その 1 つ隣（f64 で 1 つ上か下）、小数のどれか。
    fn near(state: &mut u64, base: f64) -> f64 {
        // % は割った余り。as f64 は u64 を小数にする。as は % や + より先に動く（stroke.rs の as f64 と同じ）。state は借りた &mut u64 なので、そのまま draw に渡せる（借りたまま貸し直す）。
        let whole = base + (draw(state) % 31) as f64 - 15.0;
        // match は、整数の値でも分けられる。0 => ... のように値そのものを書き、_ は、残りのどれでも（説明済み）。腕は 4 つで、余りは 0〜3 のどれか。
        match draw(state) % 4 {
            0 => whole,
            1 => whole + (draw(state) % 1000) as f64 / 1000.0,
            // to_bits() は、f64 を 64 ビットのビット列（u64）にする。+ 1 して from_bits で f64 に戻すと、並びで 1 つ隣の f64 になる（curve.rs の below で説明済み）。正の数なら 1 つ上、負の数なら 0 から遠い向き。
            2 => f64::from_bits(whole.to_bits() + 1),
            // saturating_sub は、0 より小さくなるなら 0 で止まる引き算（0.0 のビット列は 0 なので、引き算であふれないため）。
            _ => f64::from_bits(whole.to_bits().saturating_sub(1)),
        }
    }

    #[test]
    fn 筆の位置の数は区間ごとの画素の移動の合計より多い() {
        // 種。let mut は、書き換える変数（説明済み）。型は、draw に渡す &mut state から u64 に決まる。
        let mut state = 12345;
        // 軸ごとの基準。負の座標と、±1e9 のすぐ近くを含む。点どうしは近く置くので、区間は短い。
        let bases = [0.0, -37.0, 123_456_789.0, 1e9 - 15.0, -1e9 + 15.0];
        // for _ in 0..5000 は、値を使わずに 5000 回繰り返す（clone.rs で説明済み）。
        for _ in 0..5000 {
            // &mut state は、書き換える形で貸す（説明済み）。bases[番号] で配列から取り出し、番号は usize にする（as usize）。% 5 で 0〜4 にそろえる。
            let (base_x, base_y) = (
                bases[draw(&mut state) as usize % 5],
                bases[draw(&mut state) as usize % 5],
            );
            let count = 2 + draw(&mut state) % 13;
            // (0..count) は u64 の範囲。|_| は、引数を使わないクロージャ（説明済み）。点を count 個作り、Vec<Point> に集める。
            let line: Vec<Point> = (0..count)
                .map(|_| (near(&mut state, base_x), near(&mut state, base_y)))
                .collect();
            // 区間ごとに、画素の番号（切り下げ）の移動の大きい方を足す。check_work の見積もりと同じ式を、別に書いたもの。
            // sum() は、並びの要素を全部足す。足した結果の型は、変数の型 i64 から決まる。abs() は絶対値。fl は、小数を切り下げて i64 にするクロージャ（上の floor と同じ）。
            let moves: i64 = line
                .windows(2)
                .map(|pair| {
                    let fl = |v: f64| v.floor() as i64;
                    (fl(pair[1].0) - fl(pair[0].0))
                        .abs()
                        .max((fl(pair[1].1) - fl(pair[0].1)).abs())
                })
                .sum();

            // 位置の数（usize）を as i64 にして比べる。メッセージの {line:?} は、Debug の形で埋める（説明済み）。
            assert!(brush_positions(&line).count() as i64 > moves, "{line:?}");
        }
    }

    #[test]
    fn 足し算の判定は合計が上限ちょうどで断り_1つ少なければ通す() {
        // クロージャが配列 [Point; 2] を返す。x が end まで伸びる、2 点の線。呼ぶたびに新しい配列ができる。
        let line = |end: f64| [(0.0, 0.0), (end, 0.0)];
        // 太さ 1 の四角は 3×3 画素。上限 90 なら、筆の位置は 10 個まで（limit = 10）。移動の合計が 10 なら断り、9 なら通す。
        // &line(10.0) は、返った配列を借りて &[Point] として渡す（配列は、この式の間だけ生きる）。
        assert!(exceeds_by_moves(&line(10.0), 10));
        assert!(!exceeds_by_moves(&line(9.0), 10));
        // 区間をまたぐ合計（5 + 5）も同じ。
        assert!(exceeds_by_moves(&[(0.0, 0.0), (5.0, 0.0), (5.0, 5.0)], 10));
        assert_eq!(check_work_with(&line(9.0), 1.0, 90), Ok(()));
        assert_eq!(
            check_work_with(&line(10.0), 1.0, 90),
            Err(SmudgeError::TooHeavy)
        );
        // 本物の上限（太さ 1）でも同じ。数えずに足し算だけで判るので、重い走査はしない。長さ 1e9 の線も断る。
        // usize の割り算（切り捨て）。1e9 は小数のリテラルで、1 × 10^9（f64）。
        let limit = MAX_WORK / 9;
        // limit as f64 は、usize を小数にする（説明済み）。as は - より先に動くので、limit as f64 - 1.0 は、小数にしてから 1 を引く。
        assert!(exceeds_by_moves(&line(limit as f64), limit));
        assert!(!exceeds_by_moves(&line(limit as f64 - 1.0), limit));
        assert!(exceeds_by_moves(&line(1e9), limit));
    }

    #[test]
    fn 合計が上限に届かなくても位置を数えて上限を超えたら断る() {
        // 太さ 1、上限 18 なら位置は 2 個まで。x が 1 に変わる所と y が 1 に変わる所がずれるので、位置は 3 個になる。合計は 1 で、足し算だけでは断れない。
        let line = [(0.9, 0.0), (1.1, 1.8)];
        assert!(brush_positions(&line).count() > 2);
        assert_eq!(check_work_with(&line, 1.0, 18), Err(SmudgeError::TooHeavy));
    }

    #[test]
    fn 折り返した点が端と同じになる線でも絵は透明に欠けない() {
        // 1 つ下の f64。2×端 − 隣 が端と同じ点に丸められ、曲線の制御点が NaN になっていた入力。
        // 1.0f64 は、数の後ろの型の印（説明済み）。to_bits() - 1 と from_bits は、curve.rs の below と同じ。
        let below = f64::from_bits(1.0f64.to_bits() - 1);
        let line = [(1.0, 0.0), (below, 0.0), (5.0, 5.0)];
        // 全部不透明の絵。透明度は、どの画素でも 255 のまま。
        let image = split(20, 20, 10, RED, BLUE);
        let out = smudge_image(&image, &line, 5.0, 0.8, None).expect("できる");

        assert!(out.pixels().chunks(4).all(|px| px[3] == 255));
    }

    #[test]
    fn 全部1の範囲なら範囲なしと同じ絵になる() {
        let image = patterned(40, 30);
        let line = [(3.0, 8.0), (14.0, 20.0), (30.0, 10.0), (37.0, 22.0)];
        let whole = [(-5.0, -5.0), (45.0, -5.0), (45.0, 35.0), (-5.0, 35.0)];
        let mask = coverage_mask(&whole, 40, 30).expect("作れる");

        let plain = smudge_image(&image, &line, 9.0, 0.7, None).expect("できる");
        let scoped = smudge_image(&image, &line, 9.0, 0.7, Some(&mask)).expect("できる");

        assert_eq!(plain, scoped);
        assert!(!changed(&image, &plain).is_empty());
    }

    #[test]
    fn 範囲の外の色は拾わず中の色が変わらない() {
        // 左 10 列が赤、右が青。範囲は x 14 から右（全部青）。線は赤から青をまたいで、範囲の中まで通る。
        let image = split(30, 20, 10, RED, BLUE);
        let line = [(2.0, 10.0), (28.0, 10.0)];
        let right = [(14.0, 0.0), (30.0, 0.0), (30.0, 20.0), (14.0, 20.0)];
        let mask = coverage_mask(&right, 30, 20).expect("作れる");

        let plain = smudge_image(&image, &line, 8.0, 0.9, None).expect("できる");
        let scoped = smudge_image(&image, &line, 8.0, 0.9, Some(&mask)).expect("できる");

        // 範囲なしなら、赤が青い側へ伸びる。範囲ありなら、赤は範囲の中へ伸びず、絵は 1 画素も変わらない。
        assert!(changed(&image, &plain).iter().any(|(x, _)| *x >= 14));
        assert_eq!(changed(&image, &scoped), Vec::new());
    }

    #[test]
    fn 範囲の外の画素は変わらず中は運んだ色で変わる() {
        // 左 20 列が赤、右が青。範囲は x 8 から 28。中で赤と青の境目をなでる。
        let image = split(36, 20, 20, RED, BLUE);
        let line = [(10.0, 10.0), (26.0, 10.0)];
        let inner = [(8.0, 0.0), (28.0, 0.0), (28.0, 20.0), (8.0, 20.0)];
        let mask = coverage_mask(&inner, 36, 20).expect("作れる");

        let out = smudge_image(&image, &line, 8.0, 0.9, Some(&mask)).expect("できる");

        let moved = changed(&image, &out);
        assert!(!moved.is_empty());
        assert!(moved.iter().all(|(x, _)| (8..28).contains(x)));
    }
}
