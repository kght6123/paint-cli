// paint patch の計算（DESIGN §4・§5）。範囲の被覆率マスクを使って、画像のほかの場所（self）か外部の画像（external）の画素を、画像に重ねる。ここは計算だけ。
// 重ね方は fill と同じ（fill.rs の composite）。強さ = マスクの値 × 元の画素の透明度。

// use は、別のモジュールの名前を取り込む。crate:: は、このクレートの先頭から。{ } で 2 つ同時に取り込む。
use crate::fill::{Rgba, composite};
// 画像の型と、画像を作れないときの誤りの型。
use crate::image::{Image, ImageError, MAX_BYTES};
// 範囲の被覆率マスク。
// Bounds は、画像の中の長方形（範囲の窓）。
use crate::region::{Bounds, Mask};
// 拡大・縮小の部品は、view と同じものを使う（Lanczos の resample と、その計画 ViewPlan・切り出し範囲 Bbox）。
use crate::view::{Bbox, ViewError, ViewPlan, resample_window_bounded};

// 外部の画像の大きさ（復号したあとの画素列、幅×高さ×4）の上限。64MiB（4096×4096 画素）。これより大きい画像は、貼る前に断る。
pub const MAX_EXTERNAL_BYTES: usize = 64 * 1024 * 1024;
// 縮小の倍率の上限。外部の画像の幅（高さ）が、place の幅（高さ）の 64 倍までなら通す。Lanczos は、縮小するほど窓が倍率に比例して広がり、画素ごとに混ぜる数が増えるので、極端な縮小を断る。
pub const MAX_SHRINK: u32 = 64;

// 外部の画像を貼る長方形（コピー先）。x, y は左上（画像からはみ出す負の値もよい）、w, h は幅と高さ（1 以上）。
// Copy は、代入しても元の値がそのまま使える印。小さい値の型に付ける。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
// pub は、外から使える印。struct は、いくつかの値をまとめる型。フィールドは名前順。
pub struct Place {
    pub h: u32,
    pub w: u32,
    // i32 は符号つきの整数。x, y は負の値もよい（画像の左や上にはみ出す）。w, h は u32（符号なし）で、負にならない。
    pub x: i32,
    pub y: i32,
}

// patch を作れなかった理由。place の 3 つ・外部の画像の 2 つ・OutsideSource（コピー元が画像の外）は頼み方の誤り（入力の誤り）、Image と View は、できた画像を作れなかった内部の誤り。
#[derive(Debug, Eq, PartialEq)]
// enum は、「どれか 1 つ」を表す型。形（バリアント）ごとに、理由を分ける。
pub enum PatchError {
    EmptyPlace,
    // 外部の画像が、MAX_EXTERNAL_BYTES より大きい。
    ExternalTooLarge,
    // Image(ImageError) のように、中に値を持つ形もある。画像を作れなかったときの誤りを包む。
    Image(ImageError),
    OutsidePlace,
    // patch self のコピー元（窓を offset だけずらした長方形）が、画像と 1 画素も重ならない。
    OutsideSource,
    TooLargePlace,
    // 縮小の倍率が、MAX_SHRINK より大きい。
    TooMuchShrink,
    // 拡大・縮小（resample）が返す誤りを包む。
    View(ViewError),
}

/// 画像のほかの場所の画素を、範囲のコピー先に重ねる。コピー元 = コピー先 + offset（整数）。
/// コピー元は、いつも重ねる前の画像から読む（コピー元とコピー先が重なっても、先に書いた画素は読まない）。
/// コピー元が画像の外の画素は、透明として扱う（強さ 0 で、触れない）。ただし、窓を offset だけずらした長方形が、画像と 1 画素も重ならないときは、コピー元が無いので Err。offset が (0, 0) のときは、何も変えない。
/// # Errors
/// コピー元が画像とまったく重ならないとき、画像を作れないとき（元の画像と同じ大きさなので、ふつうは起きない）。
pub fn patch_self(image: &Image, mask: &Mask, offset: (i32, i32)) -> Result<Image, PatchError> {
    // 自分自身を自分に重ねても、不透明な画素は変わらないが、半透明な画素は透明度が上がってしまう。何も変えない約束にするため、offset (0, 0) は、そのまま複製する。
    if offset == (0, 0) {
        // return は、関数をここで終える。clone() は、画像の複製。Ok(...) は、成功の値。
        return Ok(image.clone());
    }

    // 窓があるとき（画像の中に値が無いマスクなら、貼る先が無い）、コピー元の長方形が画像と重なるかを確かめる。if let は、Some のときだけ中に入る。? は、Err ならここで関数を終える。
    if let Some(window) = mask.bounds() {
        // 窓と画像の大きさと offset から、コピー元が画像と重なるかを確かめる。
        check_source(window, image.width(), image.height(), offset)?;
    }

    // |x, y| ... はクロージャ（その場で書く無名関数）。外の image と offset をそのまま使える。最後の式に ; が無いので、これが関数の戻り値。map_err(PatchError::Image) は、ImageError を PatchError::Image に包む（形の名前を関数として渡せる）。
    composite(image, mask, |x, y| source_pixel(image, x, y, offset)).map_err(PatchError::Image)
}

// コピー元の長方形（窓 window を offset だけずらしたもの）が、幅 width・高さ height の画像と 1 画素でも重なるかを確かめる。重ならなければ OutsideSource。dry-run も本番も、これを通る。
/// # Errors
/// 窓を offset だけずらした長方形が、画像と 1 画素も重ならないとき。
pub fn check_source(
    // 貼る先の窓（範囲の bbox、ぼかしを含む）。
    window: Bounds,
    // 画像の幅。
    width: u32,
    // 画像の高さ。
    height: u32,
    // コピー元 = コピー先 + offset。
    offset: (i32, i32),
) -> Result<(), PatchError> {
    // i64 に広げて足す（u32 の窓の位置に i32 の offset を足しても、あふれない）。左端と上端。
    let left = i64::from(window.x) + i64::from(offset.0);
    // 上端も同じ。offset.1 は組の 2 つめ。
    let top = i64::from(window.y) + i64::from(offset.1);
    // 重なりの条件は、右端が 0 より大きく、かつ左端が画像の幅より小さい（縦も同じ）。窓は半開区間 [左, 左+幅) なので、右端ちょうどが 0 なら重ならない。&& は「かつ」。
    let across = left + i64::from(window.width) > 0 && left < i64::from(width);
    // 縦の重なり。
    let down = top + i64::from(window.height) > 0 && top < i64::from(height);

    // 横か縦のどちらかが重ならなければ、画像の外。! は反転。
    if !(across && down) {
        // コピー元が画像の外、という誤りで終える。
        return Err(PatchError::OutsideSource);
    }

    // 重なっている。値の無い成功。
    Ok(())
}

// コピー先の画素 (x, y) に重ねる、コピー元の画素。画像の外なら None。
fn source_pixel(image: &Image, x: u32, y: u32, offset: (i32, i32)) -> Option<Rgba> {
    // i64 に広げて足すので、あふれない。u32::try_from は、負の値を弾く。
    let sx = u32::try_from(i64::from(x) + i64::from(offset.0)).ok()?;
    // y も x と同じ。offset.1 は、組（タプル）の 2 つめ。
    let sy = u32::try_from(i64::from(y) + i64::from(offset.1)).ok()?;

    // 画像の中の画素を取り出す部分は、pixel_at に分けた（placed_pixel と共有する）。
    pixel_at(image, sx, sy)
}

// 画像の (x, y) の画素（4 バイト）。画像の外なら None。source_pixel と placed_pixel が使う。
fn pixel_at(image: &Image, x: u32, y: u32) -> Option<Rgba> {
    // || は「または」。幅・高さ以上なら、画像の外。
    if x >= image.width() || y >= image.height() {
        // None は「コピー元が無い」。
        return None;
    }
    // as usize は、配列の番号に使える整数への型の変換。1 画素が 4 バイトなので、画素の番号に 4 を掛ける。
    let at = (y as usize * image.width() as usize + x as usize) * 4;
    // get(a..b) は、範囲が収まれば Some(スライス)、はみ出せば None。? は、None ならその場で None を返す。
    let pixel = image.pixels().get(at..at + 4)?;

    // スライスの 4 バイトを、4 つの u8 の配列（Rgba）にして、Some で包む。
    Some([pixel[0], pixel[1], pixel[2], pixel[3]])
}

/// 外部の画像を place の大きさに拡大・縮小（Lanczos、view の resample と同じ）して、範囲の窓に重ねる。拡大・縮小は、place と画像とマスクの窓が重なる長方形の分だけ作る（全体を作って切り出した結果と、画素が完全に同じ）。強さ = マスクの値 × 外部の画素の透明度。place の外の画素は、マスクが 1 でも触れない。
/// place が画像と 1 画素も重ならないときは、貼る先が無いので Err。
/// # Errors
/// place が不正なとき、外部の画像が大きすぎる・縮小の倍率が大きすぎるとき、拡大・縮小か画像を作れないとき。
pub fn patch_external(
    // 貼られる画像。& は借りる（読むだけ）。
    image: &Image,
    // 範囲の被覆率マスク。
    mask: &Mask,
    // 外部の画像（復号したもの）。借りるだけで、変えない。
    external: &Image,
    // Place は Copy なので、借りずにそのまま渡せる。
    place: Place,
) -> Result<Image, PatchError> {
    // place・外部の画像の大きさ・縮小の倍率を確かめる（dry-run と同じ確かめ）。
    let place = check_patch_external(external, place, image.width(), image.height())?;
    // 外部の画像全体を place の大きさにする計画。
    let plan = plan_for(external, place);
    // 作る窓。place と、画像と、マスクの窓の 3 つが重なる長方形。重なりが無ければ（マスクが画像の外など）、何も貼らず、画像をそのまま返す。
    let Some((window, output)) = window_of(image, mask, place) else {
        // 窓が無いときは、画像をそのまま返す（clone は複製）。
        return Ok(image.clone());
    };
    // 拡大・縮小した外部の画像のうち、窓の分だけを作る（Lanczos に固定。view の --sampling のような選択肢は無い）。place が巨大でも、窓の分しか確保しない。map_err(PatchError::View) は、ViewError を PatchError::View に包む（形の名前を関数として渡せる）。
    let scaled = resample_window_bounded(external, &plan, output).map_err(PatchError::View)?;

    // |x, y| ... は、位置から重ねる画素を返すクロージャ。窓の外は None を返すので、マスクが 1 でも触れない。最後の式なので、これが戻り値。
    composite(image, mask, |x, y| placed_pixel(&scaled, window, x, y)).map_err(PatchError::Image)
}

/// place が、幅 1 以上・高さ 1 以上で、画素列が上限（MAX_BYTES）に収まり、画像と 1 画素でも重なるかを確かめる。確かめた place を返す（dry-run も本番も、同じ確かめを通る）。
/// # Errors
/// 幅か高さが 0（EmptyPlace）、大きすぎる（TooLargePlace）、画像と重ならない（OutsidePlace）。
pub fn check_place(place: Place, width: u32, height: u32) -> Result<Place, PatchError> {
    // 左上と右下は、i64 に広げて足す（負の値や u32 の上限でも、あふれない）。
    let left = i64::from(place.x);
    // top は上の端、bottom は下の端（含まない）。
    let top = i64::from(place.y);
    // i64::from(u32) は、失敗しない型の広げ方。
    let right = left + i64::from(place.w);
    let bottom = top + i64::from(place.h);
    // 画像は [0, width) × [0, height)。place の [left, right) × [top, bottom) と、1 画素でも重なるか。
    let overlaps = right > 0 && bottom > 0 && left < i64::from(width) && top < i64::from(height);
    // byte_len は、0 なら Empty、あふれたら TooLarge。.ok() で Option にして、上限を超えるものも None にする。
    let bytes = Image::byte_len(place.w, place.h)
        // ok() は、Result を Option にする（Err は None になる）。
        .ok()
        // filter は、Some の中身が条件に合うときだけ残す。|&len| は、借りた値から len を取り出すパターン付きの引数。
        .filter(|&len| len <= MAX_BYTES);

    // || は「または」。幅か高さが 0 なら、貼るものが無い。
    if place.w == 0 || place.h == 0 {
        // return は、関数をここで終える。Err(...) は、失敗の値。
        return Err(PatchError::EmptyPlace);
    }
    // is_none() は、None なら true。上限を超えるか、あふれた。
    if bytes.is_none() {
        return Err(PatchError::TooLargePlace);
    }
    // ! は「でない」。画像と 1 画素も重ならない。
    if !overlaps {
        return Err(PatchError::OutsidePlace);
    }

    // 確かめた place を、そのまま返す。
    Ok(place)
}

// place（check_place）と、外部の画像の大きさと縮小の倍率を確かめる。確かめた place を返す。dry-run も本番も、これを通る。
/// # Errors
/// `check_place` の誤りに加えて、外部の画像が `MAX_EXTERNAL_BYTES` より大きい（ExternalTooLarge）、縮小の倍率が `MAX_SHRINK` より大きい（TooMuchShrink）。
pub fn check_patch_external(
    // 外部の画像（借りる）。
    external: &Image,
    place: Place,
    // 画像の幅。
    width: u32,
    // 画像の高さ。
    height: u32,
) -> Result<Place, PatchError> {
    let place = check_place(place, width, height)?;
    // 外部の画像の大きさ（バイト）。上限を超えていれば、倍率の計算より前に断る。
    let too_large = external.pixels().len() > MAX_EXTERNAL_BYTES;
    // 縮小の倍率。外部の幅（高さ）が、place の幅（高さ）の MAX_SHRINK 倍を超えるか。u64 に広げて掛ける（あふれない）。
    let too_wide = u64::from(external.width()) > u64::from(place.w) * u64::from(MAX_SHRINK);
    // 高さも同じ。
    let too_tall = u64::from(external.height()) > u64::from(place.h) * u64::from(MAX_SHRINK);

    // if は、条件が true のときだけ中を実行する。大きすぎれば、誤りを返して終わる。
    if too_large {
        // return は、関数をここで終える。Err は失敗を表す。
        return Err(PatchError::ExternalTooLarge);
    }
    // || は「または」。幅か高さのどちらかが倍率を超えたとき。
    if too_wide || too_tall {
        // 縮小しすぎの誤りを返す。
        return Err(PatchError::TooMuchShrink);
    }

    // 確かめた place を、成功として返す（最後の式なので ; は付けない）。
    Ok(place)
}

// place と、画像と、マスクの窓の 3 つが重なる長方形を、(画像の座標, place の左上が原点の座標) の 2 通りで返す。重なりが無ければ None。i64 に広げて比べる（place の x, y は負もある）。
fn window_of(image: &Image, mask: &Mask, place: Place) -> Option<(Bbox, Bbox)> {
    // マスクの 0 でない範囲。? は、None（範囲が無い）ならこの関数も None で終える。
    let bounds = mask.bounds()?;
    // i64 に広げて計算する（place.x は負もあり、足してもあふれない）。max は大きい方で、窓の左端は place とマスクの範囲の右寄りの方。
    let left = i64::from(place.x).max(i64::from(bounds.x));
    // 上端も同じ。
    let top = i64::from(place.y).max(i64::from(bounds.y));
    // min は小さい方。右と下は、place の端・マスクの窓の端・画像の端のうち、一番内側。
    let right = (i64::from(place.x) + i64::from(place.w))
        // min は小さい方。右端は、マスクの範囲の右端より内側。
        .min(i64::from(bounds.x) + i64::from(bounds.width))
        // 画像の右端より内側。
        .min(i64::from(image.width()));
    // 下端も同じ。place の下端と、
    let bottom = (i64::from(place.y) + i64::from(place.h))
        // マスクの範囲の下端と、
        .min(i64::from(bounds.y) + i64::from(bounds.height))
        // 画像の下端の、いちばん小さいもの。
        .min(i64::from(image.height()));
    // try_from は、負だと失敗する変換。ok() で失敗を None にし、filter で 0 以下も None にする。? で None なら重なりなしとして終える。
    let width = u32::try_from(right - left).ok().filter(|&w| w > 0)?;
    // 高さも同じ。
    let height = u32::try_from(bottom - top).ok().filter(|&h| h > 0)?;
    // 窓を、画像の座標で表したもの。
    let on_image = Bbox {
        h: height,
        w: width,
        x: u32::try_from(left).ok()?,
        y: u32::try_from(top).ok()?,
    };
    // 窓を、place の左上を原点にした座標で表したもの（外部の画像を作る範囲）。
    let on_place = Bbox {
        h: height,
        w: width,
        x: u32::try_from(left - i64::from(place.x)).ok()?,
        y: u32::try_from(top - i64::from(place.y)).ok()?,
    };

    // 2 つの窓を、組にして返す。
    Some((on_image, on_place))
}

// 外部の画像全体（左上が原点）を、place の大きさに拡大・縮小する計画。倍率は、出力の大きさ ÷ 外部の大きさ。
fn plan_for(external: &Image, place: Place) -> ViewPlan {
    // view の計画の型。拡大・縮小の出力の大きさ・倍率・切り出し範囲を持つ。
    ViewPlan {
        out_h: place.h,
        out_w: place.w,
        // f64::from(u32) は、小数への広げ（失敗しない）。倍率は、出力の幅 ÷ 元の幅。resample の画素の計算には使わない（座標の変換用）が、view と同じ意味で入れる。
        scale_x: f64::from(place.w) / f64::from(external.width()),
        scale_y: f64::from(place.h) / f64::from(external.height()),
        // 切り出す範囲は、外部の画像の全体（左上が原点）。
        src: Bbox {
            h: external.height(),
            w: external.width(),
            x: 0,
            y: 0,
        },
    }
}

// 画像の画素 (x, y) に重ねる、拡大・縮小した外部の画素。scaled は、窓（画像の座標の長方形）の分だけの画像。窓の外なら None。
fn placed_pixel(scaled: &Image, window: Bbox, x: u32, y: u32) -> Option<Rgba> {
    // checked_sub は、引き算が負になるときは None（u32 は負にならない）。画像の座標から窓の左上を引くと、scaled の中の座標になる。
    let px = x.checked_sub(window.x)?;
    // y も同じ。
    let py = y.checked_sub(window.y)?;

    // scaled の外（窓の右か下の外）は、pixel_at が None にする。
    pixel_at(scaled, px, py)
}

// テストのときだけコンパイルする印。
#[cfg(test)]
// tests は、テストをまとめる中のモジュール。
mod tests {
    // super は、ひとつ上（このファイル）のモジュール。
    use super::{
        MAX_EXTERNAL_BYTES, MAX_SHRINK, PatchError, Place, check_patch_external, check_place,
        check_source, patch_external, patch_self,
    };
    use crate::fill::composite;
    use crate::image::Image;
    use crate::region::{Bounds, Mask, Point, region_mask};
    // テストでは、収める拡大・縮小を直接呼んで、結果を比べる。
    use crate::view::{Bbox, ViewPlan, resample_window_bounded};

    // 幅 w・高さ h の画像。画素ごとに色が違い、透明度は 4 つ（不透明・半透明・ほぼ透明・透明）の繰り返し。
    // [u8; 4] は、u8 が 4 つの配列。
    fn patterned(width: u32, height: u32, alphas: [u8; 4]) -> Image {
        // Vec は、後ろに足せる並び。mut は、あとで書き換える印。
        let mut pixels = Vec::new();
        // 0..n は、0 から n の手前まで。for は、順に取り出して繰り返す。
        for index in 0..(width * height) {
            // % は余り。try_from は、u8 に入りきらなければ Err。unwrap_or(0) は、Err のとき 0 にする（テストの部品なので、落とさない書き方）。
            let value = u8::try_from(index % 251).unwrap_or(0);
            // alphas[n] は、配列の n 番めの要素。
            let alpha = alphas[usize::try_from(index % 4).unwrap_or(0)];
            // extend_from_slice は、スライスの中身を後ろに足す。&[ ... ] は、4 つの値の配列を借りる。
            pixels.extend_from_slice(&[value, 255 - value, 90, alpha]);
        }
        // expect は、Err ならメッセージつきで落とす（テストの中だけで使う）。
        Image::new(width, height, pixels).expect("作れる")
    }

    // 全部不透明な画像。
    fn opaque(width: u32, height: u32) -> Image {
        // 透明度が全部 255 の画像。
        patterned(width, height, [255, 255, 255, 255])
    }

    // (x, y) の画素の 4 バイトを返す。
    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        // as usize は、番号に使える整数への型の変換。
        let at = ((y * image.width() + x) * 4) as usize;
        [
            // [at] は、番号で取り出す。
            image.pixels()[at],
            image.pixels()[at + 1],
            image.pixels()[at + 2],
            image.pixels()[at + 3],
        ]
    }

    // 左上 (x0, y0)、右下 (x1, y1) の四角形のマスク（ぼかしあり・なし）。
    fn square(x0: f64, y0: f64, x1: f64, y1: f64, feather: f64, width: u32, height: u32) -> Mask {
        // vec![ ... ] は、Vec を書く記法。Point は (f64, f64) の組。四角形の 4 つの角。
        let polygon: Vec<Point> = vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        // 多角形・ぼかし・画像の大きさから、被覆率のマスクを作る。
        region_mask(&polygon, feather, width, height).expect("作れる")
    }

    #[test]
    fn コピー元はコピー先に_offset_を足した位置の画素になる() {
        let image = opaque(10, 8);
        let mask = square(2.0, 2.0, 5.0, 4.0, 0.0, 10, 8);

        // (3, 2) は、offset の組。
        let patched = patch_self(&image, &mask, (3, 2)).expect("貼れる");

        // コピー先 (2, 2) には、(2+3, 2+2) = (5, 4) の画素が入る。
        for y in 2..4 {
            // 範囲の窓の中の x（2 から 4）。
            for x in 2..5 {
                assert_eq!(
                    pixel(&patched, x, y),
                    pixel(&image, x + 3, y + 2),
                    // assert_eq! の最後の引数は、失敗したときに出すメッセージ。{x} は、変数を埋める。
                    "({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn 負の_offset_は左上のコピー元を指す() {
        let image = opaque(10, 8);
        let mask = square(4.0, 4.0, 6.0, 6.0, 0.0, 10, 8);

        let patched = patch_self(&image, &mask, (-3, -2)).expect("貼れる");

        assert_eq!(pixel(&patched, 4, 4), pixel(&image, 1, 2));
        assert_eq!(pixel(&patched, 5, 5), pixel(&image, 2, 3));
    }

    #[test]
    fn コピー元とコピー先が重なっても重ねる前の画素から読む() {
        let image = opaque(10, 2);
        let mask = square(1.0, 0.0, 9.0, 1.0, 0.0, 10, 2);

        let patched = patch_self(&image, &mask, (-1, 0)).expect("貼れる");

        // 1 画素ずつ左へずらしてコピーする。先に書いた画素を読むと、同じ色が右へ連なる。重ねる前から読めば、元の画像が 1 画素左へずれる。
        for x in 1..9 {
            assert_eq!(pixel(&patched, x, 0), pixel(&image, x - 1, 0), "{x}");
        }
        assert_eq!(pixel(&patched, 0, 0), pixel(&image, 0, 0));
        assert_eq!(pixel(&patched, 9, 0), pixel(&image, 9, 0));
    }

    #[test]
    fn コピー元が画像の外の画素は触らない() {
        let image = opaque(6, 4);
        let mask = square(0.0, 0.0, 6.0, 4.0, 0.0, 6, 4);

        let patched = patch_self(&image, &mask, (4, 3)).expect("貼れる");

        // offset (4, 3) のコピー元は、x が 4 以上・y が 3 以上でないと画像の中に入らない。コピー先で触れるのは、x 0〜1・y 0 だけ。
        for y in 0..4 {
            for x in 0..6 {
                // && は「かつ」。コピー元が画像の中に入るか。
                let source_inside = x + 4 < 6 && y + 3 < 4;
                // if は式。値を返せるので、let にそのまま入れられる。
                let expected = if source_inside {
                    pixel(&image, x + 4, y + 3)
                } else {
                    pixel(&image, x, y)
                };
                assert_eq!(pixel(&patched, x, y), expected, "({x}, {y})");
            }
        }
        // コピー元が画像とまったく重ならない offset (-9, 0) は、触れずに成功するのではなく、断る（下の専用のテストで確かめる）。
        assert_eq!(
            // offset (-9, 0) の結果。
            patch_self(&image, &mask, (-9, 0)),
            // 期待する誤り。
            Err(PatchError::OutsideSource)
        );
        // 右端のちょうど外（コピー元の x が幅と同じ）は、次の行の左端に回り込まず、触らない。offset (4, 1) では、コピー先 x が 2 と 3 のコピー元が幅の外になる。
        let edge = patch_self(&image, &mask, (4, 1)).expect("貼れる");
        assert_eq!(pixel(&edge, 2, 0), pixel(&image, 2, 0));
        assert_eq!(pixel(&edge, 3, 1), pixel(&image, 3, 1));
        // 下端のちょうど外（コピー元の y が高さと同じ）も触らない。
        let bottom = patch_self(&image, &mask, (0, 1)).expect("貼れる");
        assert_eq!(pixel(&bottom, 5, 3), pixel(&image, 5, 3));
    }

    #[test]
    fn コピー元の透明度が強さになり透明なコピー元は触れない() {
        let image = patterned(8, 2, [255, 0, 255, 0]);
        let mask = square(0.0, 0.0, 4.0, 1.0, 0.0, 8, 2);

        let patched = patch_self(&image, &mask, (4, 0)).expect("貼れる");

        // コピー先 (0, 0)・(2, 0) のコピー元 (4, 0)・(6, 0) は不透明（そのまま写る）。(1, 0)・(3, 0) のコピー元は透明（触れない）。
        assert_eq!(pixel(&patched, 0, 0), pixel(&image, 4, 0));
        assert_eq!(pixel(&patched, 2, 0), pixel(&image, 6, 0));
        // 重ならない画素は、元のまま。
        assert_eq!(pixel(&patched, 1, 0), pixel(&image, 1, 0));
        assert_eq!(pixel(&patched, 3, 0), pixel(&image, 3, 0));
    }

    #[test]
    fn 半透明のコピー元は線形で混ざる() {
        // 白の不透明の 1 画素。
        let mut pixels = vec![255, 255, 255, 255];
        pixels.extend_from_slice(&[255, 0, 0, 128]);
        let image = Image::new(2, 1, pixels).expect("作れる");
        let mask = square(0.0, 0.0, 1.0, 1.0, 0.0, 2, 1);

        let patched = patch_self(&image, &mask, (1, 0)).expect("貼れる");

        // 白の上に、透明度 128 の赤。fill の例と同じ (255, 187, 187, 255)。
        assert_eq!(pixel(&patched, 0, 0), [255, 187, 187, 255]);
    }

    #[test]
    fn 範囲の外とぼかしの外の画素は_8bit_で1つも変わらない() {
        let image = patterned(40, 30, [255, 128, 1, 0]);
        let mask = square(10.0, 8.0, 22.5, 19.5, 2.0, 40, 30);
        // マスクの値を持つ窓。bounds() は Option なので、expect で取り出す。
        let bounds = mask.bounds().expect("範囲がある");

        let patched = patch_self(&image, &mask, (-7, 5)).expect("貼れる");

        // 変わった画素の数を数える変数。
        let mut changed = 0;
        for y in 0..30 {
            for x in 0..40 {
                // 窓の中か。ぼかしを含む窓の外は、1 つも変わってはいけない。
                let inside = x >= bounds.x
                    && x < bounds.x + bounds.width
                    && y >= bounds.y
                    && y < bounds.y + bounds.height;
                if !inside {
                    assert_eq!(pixel(&patched, x, y), pixel(&image, x, y), "({x}, {y})");
                } else if pixel(&patched, x, y) != pixel(&image, x, y) {
                    // += は、足して入れ直す。
                    changed += 1;
                }
            }
        }
        assert!(changed > 100, "範囲の中は貼られている: {changed}");
    }

    #[test]
    fn offset_が0_0なら半透明の画素も含めて何も変わらない() {
        let image = patterned(12, 8, [255, 128, 1, 0]);
        let mask = square(2.0, 1.0, 10.0, 7.0, 1.5, 12, 8);

        let patched = patch_self(&image, &mask, (0, 0)).expect("貼れる");

        assert_eq!(patched, image);
    }

    #[test]
    fn ぼかしの縁は元の画素とコピー元が混ざる() {
        let image = opaque(40, 24);
        let mask = square(10.0, 4.0, 30.0, 20.0, 2.0, 40, 24);

        let patched = patch_self(&image, &mask, (6, 0)).expect("貼れる");

        // 範囲の中ほど（被覆率が 1）はコピー元そのもの。縁（被覆率が 0〜1 の間）は、元の画素とコピー元の間の色になる。
        assert_eq!(pixel(&patched, 20, 12), pixel(&image, 26, 12));
        let edge = pixel(&patched, 9, 12);
        // assert_ne! は、2 つが違うことを確かめる。
        assert_ne!(edge, pixel(&image, 9, 12));
        assert_ne!(edge, pixel(&image, 15, 12));
        // 範囲からぼかしの半径（6）より遠い画素は、元のまま。
        assert_eq!(pixel(&patched, 2, 12), pixel(&image, 2, 12));
    }

    // ここから patch external のテスト。
    // 幅 w・高さ h の外部の画像。色は位置で決まる（赤は x、緑は y）。透明度は a。
    // alpha は、全部の画素の透明度。
    fn external_image(width: u32, height: u32, alpha: u8) -> Image {
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                pixels.extend_from_slice(&[
                    // x と y で色が変わる。同じ色の画素が無いので、どこから貼られたかが分かる。
                    u8::try_from(x * 40 % 256).unwrap_or(0),
                    u8::try_from(y * 40 % 256).unwrap_or(0),
                    200,
                    alpha,
                ]);
            }
        }
        Image::new(width, height, pixels).expect("作れる")
    }

    // 外部の画像を、place の大きさに Lanczos で拡大・縮小して、読んだ画素の最小〜最大に収めた画像。place と同じ計画で、出力の全体を窓にして直接呼ぶ（期待する値の作り方）。
    fn scaled(external: &Image, w: u32, h: u32) -> Image {
        let plan = ViewPlan {
            out_h: h,
            out_w: w,
            scale_x: f64::from(w) / f64::from(external.width()),
            scale_y: f64::from(h) / f64::from(external.height()),
            src: Bbox {
                h: external.height(),
                w: external.width(),
                x: 0,
                y: 0,
            },
        };
        let whole = Bbox { h, w, x: 0, y: 0 };
        resample_window_bounded(external, &plan, whole).expect("作れる")
    }

    #[test]
    fn 同じ大きさの_place_は外部の画素がそのまま入り_place_の外は触らない() {
        let image = opaque(20, 12);
        let mask = square(0.0, 0.0, 20.0, 12.0, 0.0, 20, 12);
        let external = external_image(5, 4, 255);
        // Place { h, w, x, y } のように、名前つきで作る。
        let place = Place {
            h: 4,
            w: 5,
            x: 6,
            y: 3,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        // 1 倍の Lanczos は、元の画素と同じ（整数の位置の sinc は 0）。place の中は外部の画素、外は元のまま。
        for y in 0..12 {
            for x in 0..20 {
                let inside = (6..11).contains(&x) && (3..7).contains(&y);
                let expected = if inside {
                    pixel(&external, x - 6, y - 3)
                } else {
                    pixel(&image, x, y)
                };
                assert_eq!(pixel(&patched, x, y), expected, "({x}, {y})");
            }
        }
    }

    #[test]
    fn 拡大と縮小は収めた_lanczos_と同じ画素になる() {
        let image = opaque(20, 12);
        let mask = square(0.0, 0.0, 20.0, 12.0, 0.0, 20, 12);
        let external = external_image(5, 4, 255);

        // [(10, 8), (3, 2)] は、組の配列。拡大と縮小の 2 通りを、順に確かめる。(w, h) は、組を 2 つの変数に分ける。
        for (w, h) in [(10, 8), (3, 2)] {
            // h, w は、同じ名前の変数がそのまま入る（省略記法）。
            let place = Place { h, w, x: 4, y: 2 };

            let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

            let expected = scaled(&external, w, h);
            for y in 0..h {
                for x in 0..w {
                    assert_eq!(
                        pixel(&patched, 4 + x, 2 + y),
                        pixel(&expected, x, y),
                        // 失敗したときのメッセージに、大きさと位置を埋める。
                        "{w}x{h} ({x}, {y})"
                    );
                }
            }
        }
    }

    #[test]
    fn 外部の画素の透明度が強さになり透明な画素は触れない() {
        let image = opaque(6, 2);
        let mask = square(0.0, 0.0, 6.0, 2.0, 0.0, 6, 2);
        // 左の画素は不透明な赤、右の画素は透明。1 倍で貼る。
        let external = Image::new(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 0]).expect("作れる");
        let place = Place {
            h: 1,
            w: 2,
            x: 1,
            y: 0,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        assert_eq!(pixel(&patched, 1, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&patched, 2, 0), pixel(&image, 2, 0));
    }

    #[test]
    fn 半透明の外部の画素は線形で混ざる() {
        // 白の上に、不透明度 128 の赤を 1 倍で貼ると、fill と同じ混ざり方（255, 187, 187, 255）になる。
        let image = Image::new(1, 1, vec![255, 255, 255, 255]).expect("作れる");
        let mask = square(0.0, 0.0, 1.0, 1.0, 0.0, 1, 1);
        let external = Image::new(1, 1, vec![255, 0, 0, 128]).expect("作れる");
        let place = Place {
            h: 1,
            w: 1,
            x: 0,
            y: 0,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        assert_eq!(pixel(&patched, 0, 0), [255, 187, 187, 255]);
    }

    #[test]
    fn 画像からはみ出す_place_は画像の中の部分だけ貼る() {
        let image = opaque(8, 6);
        let mask = square(0.0, 0.0, 8.0, 6.0, 0.0, 8, 6);
        let external = external_image(5, 4, 255);
        let place = Place {
            h: 4,
            w: 5,
            x: -3,
            y: -2,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        // place の左上は画像の外。画像の (0, 0) には、外部の (3, 2) が入る。右下の外 (2, 2) 以降は、元のまま。
        assert_eq!(pixel(&patched, 0, 0), pixel(&external, 3, 2));
        assert_eq!(pixel(&patched, 1, 1), pixel(&external, 4, 3));
        assert_eq!(pixel(&patched, 2, 0), pixel(&image, 2, 0));
        assert_eq!(pixel(&patched, 0, 2), pixel(&image, 0, 2));
    }

    #[test]
    fn 範囲の外とぼかしの外の画素は_place_の中でも_8bit_で1つも変わらない() {
        let image = patterned(40, 30, [255, 128, 1, 0]);
        let mask = square(10.0, 8.0, 22.5, 19.5, 2.0, 40, 30);
        let bounds = mask.bounds().expect("範囲がある");
        let external = external_image(7, 5, 255);
        // place は、画像の大半をおおう（窓の外も、place の中にある）。
        let place = Place {
            h: 26,
            w: 36,
            x: 2,
            y: 2,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        let mut changed = 0;
        for y in 0..30 {
            for x in 0..40 {
                let inside = x >= bounds.x
                    && x < bounds.x + bounds.width
                    && y >= bounds.y
                    && y < bounds.y + bounds.height;
                if !inside {
                    assert_eq!(pixel(&patched, x, y), pixel(&image, x, y), "({x}, {y})");
                } else if pixel(&patched, x, y) != pixel(&image, x, y) {
                    changed += 1;
                }
            }
        }
        assert!(changed > 100, "範囲の中は貼られている: {changed}");
    }

    #[test]
    fn ぼかしの縁は元の画素と外部の画素が混ざる() {
        let image = opaque(40, 24);
        let mask = square(10.0, 4.0, 30.0, 20.0, 2.0, 40, 24);
        let external = external_image(40, 24, 255);
        let place = Place {
            h: 24,
            w: 40,
            x: 0,
            y: 0,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        // 縁（x=9）は、被覆率が 0 と 1 の間。元の画素とも、外部の画素とも違う。
        let edge = pixel(&patched, 9, 12);
        assert_ne!(edge, pixel(&image, 9, 12));
        assert_ne!(edge, pixel(&external, 9, 12));
    }

    #[test]
    fn place_が画像と重ならなければ貼れない() {
        let image = opaque(8, 6);
        let mask = square(0.0, 0.0, 8.0, 6.0, 0.0, 8, 6);
        let external = external_image(2, 2, 255);

        // ちょうど外と、遠い外の位置。
        for (x, y) in [(8, 0), (0, 6), (-4, 0), (0, -4), (100, 100)] {
            let place = Place { h: 4, w: 4, x, y };

            let result = patch_external(&image, &mask, &external, place);

            assert_eq!(result, Err(PatchError::OutsidePlace), "({x}, {y})");
        }
    }

    #[test]
    fn check_place_は幅高さ_0_と重ならない_place_と大きすぎる_place_を断る() {
        // クロージャで、8×6 の画像に対する check_place の呼び方を短くする。
        let at = |w, h, x, y| check_place(Place { h, w, x, y }, 8, 6);

        // Err(...) の中身も比べるので、PatchError は PartialEq と Debug を持つ。
        assert_eq!(at(0, 3, 0, 0), Err(PatchError::EmptyPlace));
        assert_eq!(at(3, 0, 0, 0), Err(PatchError::EmptyPlace));
        // 1 画素でも重なれば通る（右下の端と、左上の端）。
        assert!(at(1, 1, 7, 5).is_ok());
        // is_ok() は、Ok なら true。
        assert!(at(1, 1, 0, 0).is_ok());
        assert!(at(4, 4, -3, -3).is_ok());
        // 重ならない（ちょうど外）。
        assert_eq!(at(1, 1, 8, 0), Err(PatchError::OutsidePlace));
        assert_eq!(at(1, 1, 0, 6), Err(PatchError::OutsidePlace));
        assert_eq!(at(4, 4, -4, 0), Err(PatchError::OutsidePlace));
        assert_eq!(at(4, 4, 0, -4), Err(PatchError::OutsidePlace));
        // 画素列が MAX_BYTES を超える（幅×高さ×4 > 上限）、掛け算があふれる大きさも断る。
        assert_eq!(at(16_385, 8_192, 0, 0), Err(PatchError::TooLargePlace));
        // u32::MAX は u32 の最大値。掛け算があふれる大きさも、TooLarge になる。
        assert_eq!(at(u32::MAX, u32::MAX, 0, 0), Err(PatchError::TooLargePlace));
        // 上限ちょうどは通る。
        assert!(at(16_384, 8_192, 0, 0).is_ok());
    }

    // 拡大・縮小を全体で作ってから、画像の座標に合わせて切り出す、もとのやり方。窓だけ作る patch_external の期待値にする。
    // テスト用の、昔の作り方（place 全体を作ってから、窓を切り出す）。窓だけの作り方と、画素が同じになるかの比べに使う。
    fn patch_with_full_resample(
        image: &Image,
        mask: &Mask,
        external: &Image,
        place: Place,
    ) -> Image {
        // place 全体の大きさの外部の画像を作る。
        let full = scaled(external, place.w, place.h);
        composite(image, mask, |x, y| {
            // 画像の座標から place の左上を引く。負なら None（place の外）。
            let px = u32::try_from(i64::from(x) - i64::from(place.x)).ok()?;
            // y も同じ。
            let py = u32::try_from(i64::from(y) - i64::from(place.y)).ok()?;
            // place の中だけ、画素を Some にする（then は、true のときだけ値を作る）。
            (px < place.w && py < place.h).then(|| pixel(&full, px, py))
        })
        .expect("作れる")
    }

    #[test]
    fn 窓だけ作った結果は全体を作って切り出した結果と画素が完全に同じになる() {
        // 半透明の画素を含む画像・外部の画像と、ぼかしのある範囲。place は、拡大・縮小・等倍・横だけ縮小、画像の内側・左上にはみ出す・右下にはみ出す、窓より小さい・大きい、を組み合わせる。
        let image = patterned(30, 20, [255, 128, 1, 200]);
        let mask = square(6.0, 4.0, 22.5, 15.5, 1.5, 30, 20);
        let external = patterned(9, 7, [255, 90, 255, 30]);
        let places = [
            Place {
                h: 14,
                w: 20,
                x: 5,
                y: 3,
            },
            Place {
                h: 7,
                w: 9,
                x: 10,
                y: 8,
            },
            Place {
                h: 3,
                w: 4,
                x: 12,
                y: 9,
            },
            Place {
                h: 11,
                w: 25,
                x: -8,
                y: -3,
            },
            Place {
                h: 18,
                w: 30,
                x: 15,
                y: 10,
            },
            Place {
                h: 40,
                w: 60,
                x: -20,
                y: -15,
            },
            Place {
                h: 5,
                w: 28,
                x: 0,
                y: 6,
            },
        ];

        // for は、places の要素を 1 つずつ place に入れて繰り返す。
        for place in places {
            let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

            // 全体を作って切り出した結果（期待）。
            let expected = patch_with_full_resample(&image, &mask, &external, place);
            // 窓だけ作った結果と、全体を作った結果が、画素まで等しい。失敗したときは place を表示する。
            assert_eq!(patched, expected, "{place:?}");
        }
    }

    #[test]
    fn 巨大な_place_が_1_画素しか重ならなくても貼れる() {
        let image = opaque(8, 6);
        let mask = square(0.0, 0.0, 8.0, 6.0, 0.0, 8, 6);
        let external = external_image(2, 2, 255);
        // place は 16384×8192（上限ちょうど、画素列 512MiB）。画像とは左上の 1 画素だけが重なる。全体を作れば、512MiB を確保して何秒もかかる。
        let place = Place {
            h: 8_192,
            w: 16_384,
            x: -16_383,
            y: -8_191,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        // 重なった 1 画素だけが外部の画素になる（place の右下の角なので、外部の右下の画素 (40, 40, 200) にほぼ等しい。端の画素の混ざり方で、数だけずれる）。残りは元のまま。
        let corner = pixel(&patched, 0, 0);
        // abs_diff は差の絶対値。許す誤差は 4。
        assert!(corner[0].abs_diff(40) <= 4 && corner[1].abs_diff(40) <= 4);
        assert_eq!((corner[2], corner[3]), (200, 255));
        assert_eq!(pixel(&patched, 1, 0), pixel(&image, 1, 0));
        // 縦の隣も、元のまま。
        assert_eq!(pixel(&patched, 0, 1), pixel(&image, 0, 1));
    }

    #[test]
    fn 外部の画像の大きさと縮小の倍率の上限() {
        let place = |w, h| Place { h, w, x: 0, y: 0 };
        // check は、外部の画像と place の大きさを、8×6 の画像に対して確かめるクロージャ。
        let check = |external: &Image, w, h| check_patch_external(external, place(w, h), 8, 6);
        // flat は、全部 0 の w×h の画像を作るクロージャ。
        let flat = |w, h| Image::new(w, h, vec![0; (w * h * 4) as usize]).expect("作れる");

        // 縮小は、幅も高さも MAX_SHRINK（64）倍まで。ちょうど 64 倍は通り、65 倍は断る。
        assert!(check(&flat(64, 64), 1, 1).is_ok());
        // 幅が 65 倍なら断る（上限は 64 倍）。
        assert_eq!(check(&flat(65, 1), 1, 1), Err(PatchError::TooMuchShrink));
        // 高さが 65 倍でも断る。
        assert_eq!(check(&flat(1, 65), 1, 1), Err(PatchError::TooMuchShrink));
        // 幅が 65 倍（130÷2）なら、高さが 2 倍でも断る。
        assert_eq!(check(&flat(130, 10), 2, 5), Err(PatchError::TooMuchShrink));
        // 幅がちょうど 64 倍（128÷2）なら通る。
        assert!(check(&flat(128, 10), 2, 5).is_ok());
        // 上限の値そのものも固定する。
        assert_eq!(MAX_SHRINK, 64);
        // 外部の画像は、画素列 64MiB（4096×4096）まで。ちょうどは通り、1 列増えると断る（倍率より先に見る）。
        assert_eq!(MAX_EXTERNAL_BYTES, 4096 * 4096 * 4);
        // 4096×4096（ちょうど 64MiB）は通る。
        assert!(check(&flat(4096, 4096), 4096, 4096).is_ok());
        // 4097×4096 は 64MiB を 1 行ぶん超えるので、倍率が小さくても大きさで断る。
        assert_eq!(
            check(&flat(4097, 4096), 1, 1),
            Err(PatchError::ExternalTooLarge)
        );
    }

    #[test]
    fn 上限ちょうどの大きさの外部の画像も貼れる() {
        let image = opaque(4, 4);
        let mask = square(0.0, 0.0, 4.0, 4.0, 0.0, 4, 4);
        let external =
            Image::new(4_096, 4_096, [200, 100, 50, 255].repeat(4_096 * 4_096)).expect("作れる");
        let place = Place {
            h: 4_096,
            w: 4_096,
            x: 0,
            y: 0,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        // 全部同じ色の画像は、拡大・縮小しても同じ色（重みの合計が 1）。
        assert_eq!(pixel(&patched, 1, 1), [200, 100, 50, 255]);
    }

    #[test]
    fn 透明な画素の色は混ざらない_透明度で重みづけして線形で混ぜる() {
        // 左は透明な赤、右は透明度 204（0.8）の青。2 画素を 1 画素に縮小すると、2 つの画素の重みは同じ（0.5 ずつ）。
        // 透明度 = 0.5 × 0 + 0.5 × 0.8 = 0.4 → 255 × 0.4 = 102。色は、透明な赤は 0 の重みで混ざらないので、青だけ。0.5 × 0.8 × 1.0（青の線形値）÷ 0.4 = 1.0 → 255。straight に混ぜると赤が混ざるので、この値にならない。
        let mask = square(0.0, 0.0, 1.0, 1.0, 0.0, 1, 1);
        let external = Image::new(2, 1, vec![255, 0, 0, 0, 0, 0, 255, 204]).expect("作れる");
        let place = Place {
            h: 1,
            w: 1,
            x: 0,
            y: 0,
        };

        // 白の上に、縮小で混ざった画素（青、透明度 0.4）を重ねる。
        let white = Image::new(1, 1, vec![255, 255, 255, 255]).expect("作れる");
        let solid = patch_external(&white, &mask, &external, place).expect("貼れる");
        // 白の上に 0.4 の青（0, 0, 255）。線形で、赤 = 緑 = 1.0 × 0.6 = 0.6 → sRGB で 203、青 = 1.0。
        assert_eq!(pixel(&solid, 0, 0), [203, 203, 255, 255]);
    }

    #[test]
    fn 拡大でのはみ出しは_0_から_1_に収めてから_srgb_に戻す() {
        // 黒と白の 2 画素を、4 画素に拡大する。Lanczos は境目で、黒の側が 0 を下回り、白の側が 1 を上回る（負の重み）。収めなければ、黒でも白でもない値になる。
        let image = opaque(4, 1);
        let mask = square(0.0, 0.0, 4.0, 1.0, 0.0, 4, 1);
        let external = Image::new(2, 1, vec![0, 0, 0, 255, 255, 255, 255, 255]).expect("作れる");
        let place = Place {
            h: 1,
            w: 4,
            x: 0,
            y: 0,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        // 一番左は黒（0 に収まる）、一番右は白（255 に収まる）。透明度は 255。
        assert_eq!(pixel(&patched, 0, 0), [0, 0, 0, 255]);
        assert_eq!(pixel(&patched, 3, 0), [255, 255, 255, 255]);
        // 内側の 2 画素は、黒と白の間（線形で混ぜてから sRGB に戻すので、真ん中の 0.5 ではなく、sRGB では明るい側にずれる）。
        assert!(pixel(&patched, 1, 0)[0] > 0 && pixel(&patched, 1, 0)[0] < 128);
        assert!(pixel(&patched, 2, 0)[0] > 127 && pixel(&patched, 2, 0)[0] < 255);
    }

    #[test]
    fn 窓をずらした先が画像と1画素も重ならなければ断り_1画素でも重なれば通る() {
        // 窓は x 2〜5（幅 3）・y 1〜3（高さ 2）。画像は 10×8。
        // 全部不透明な 10×8 の画像。
        let image = opaque(10, 8);
        // 窓のマスク（ぼかしなし）。
        let mask = square(2.0, 1.0, 5.0, 3.0, 0.0, 10, 8);
        // 断られたときの期待値（比べるたびに使い回す）。
        let outside = Err(PatchError::OutsideSource);

        // 左へ ずらして、右端ちょうどが 0 になる（x 2+(-5) = -3 から -3+3 = 0）と、重ならない。1 つ手前（-4）なら、コピー元の x 0 の 1 列が重なる。
        assert_eq!(patch_self(&image, &mask, (-5, 0)), outside);
        // 1 列重なるので通る。
        assert!(patch_self(&image, &mask, (-4, 0)).is_ok());
        // 右へずらして、左端がちょうど幅（10）になる（2+8）と、重ならない。1 つ手前（7、左端 9）なら、x 9 の 1 列が重なる。
        assert_eq!(patch_self(&image, &mask, (8, 0)), outside);
        // x 9 の 1 列が重なるので通る。
        assert!(patch_self(&image, &mask, (7, 0)).is_ok());
        // 縦も同じ。窓は y 1〜3（高さ 2）、画像の高さは 8。上は -3（1-3 = -2、-2+2 = 0）で重ならず、-2 で重なる。下は 7（1+7 = 8）で重ならず、6 で重なる。
        assert_eq!(patch_self(&image, &mask, (0, -3)), outside);
        // 上は 1 行重なる。
        assert!(patch_self(&image, &mask, (0, -2)).is_ok());
        // 下は、ちょうど外。
        assert_eq!(patch_self(&image, &mask, (0, 7)), outside);
        // 下は 1 行重なる。
        assert!(patch_self(&image, &mask, (0, 6)).is_ok());
        // 斜めにずれて、横だけ重なっても、縦が重ならなければ断る（横も縦も重なる必要がある）。
        assert_eq!(patch_self(&image, &mask, (0, 20)), outside);
        // 遠い右。
        assert_eq!(patch_self(&image, &mask, (20, 0)), outside);
        // 1 画素でも重なって通ったときは、重ならない側の画素は触らない（透明扱い）。重なる 1 列（コピー元 x 0）だけが、コピー先 x 4 に入る。
        // 1 列だけ重なる貼り付け。
        let partial = patch_self(&image, &mask, (-4, 0)).expect("貼れる");
        // コピー先 x 4 に、コピー元 x 0 の画素が入る。
        assert_eq!(pixel(&partial, 4, 1), pixel(&image, 0, 1));
        // コピー元が画像の外の画素（x 3）は、元のまま。
        assert_eq!(pixel(&partial, 3, 1), pixel(&image, 3, 1));
    }

    #[test]
    fn コピー元の確かめは窓と画像の大きさだけで決まり_offset_が極端でもあふれない() {
        // 貼る先の窓（x 3・y 3・幅 4・高さ 4）。
        let window = Bounds {
            height: 4,
            width: 4,
            x: 3,
            y: 3,
        };

        // 窓 (3, 3, 4, 4) を、画像 10×10 に対して確かめる。offset が 0 なら重なる。i32 の端でも、i64 で足すのであふれず、重ならないと答える。
        assert_eq!(check_source(window, 10, 10, (0, 0)), Ok(()));
        assert_eq!(
            // i32 の最大の offset。
            check_source(window, 10, 10, (i32::MAX, 0)),
            Err(PatchError::OutsideSource)
        );
        assert_eq!(
            // i32 の最小の offset。
            check_source(window, 10, 10, (0, i32::MIN)),
            Err(PatchError::OutsideSource)
        );
    }

    #[test]
    fn 値を持つ範囲が無いマスクは_offset_がどこでも何も変えず成功する() {
        // 画像の外にある多角形のマスク（値を持つ範囲が無い）。貼る先が無いので、コピー元の確かめもしない。
        // 6×4 の画像。
        let image = opaque(6, 4);
        // 画像の外の四角（値を持つ範囲が無いマスク）。
        let mask = square(100.0, 100.0, 105.0, 105.0, 0.0, 6, 4);

        // offset が画像の外を指しても、窓が無いので断らない。
        let patched = patch_self(&image, &mask, (-50, 0)).expect("貼れる");

        // 画像はそのまま。
        assert_eq!(patched, image);
    }

    // 幅 40・高さ 8 の外部の画像。左の 20 列は、境目（x = 10）のあるくっきりした 2 色（lo と hi）。右の 20 列は、透明と白の市松で、左の画素の最小〜最大を広げるための、読まれない画素。
    fn edged(lo: [u8; 4], hi: [u8; 4]) -> Image {
        let mut pixels = Vec::new();
        for y in 0..8_u32 {
            for x in 0..40_u32 {
                // 左の 10 列は lo、次の 10 列は hi、右は市松（透明な黒と、不透明な白）。
                let color = match x {
                    0..10 => lo,
                    10..20 => hi,
                    _ if (x + y) % 2 == 0 => [0, 0, 0, 0],
                    _ => [255, 255, 255, 255],
                };
                pixels.extend_from_slice(&color);
            }
        }
        Image::new(40, 8, pixels).expect("作れる")
    }

    // edged を幅 out_w に拡大・縮小して貼り、左の 2 色の画素だけを読む出力の画素について、チャンネル channel が lo と hi の間に収まるかを確かめる。読んだ画素は、中心から Lanczos の窓（片側 3 × 縮小の倍率）に 1 画素の余裕を足した列のうち、全部が左の 20 列に入るものだけ。調べた画素の数を返す。
    fn checked_inside_range(
        canvas: &Image,
        lo: [u8; 4],
        hi: [u8; 4],
        out_w: u32,
        channel: usize,
    ) -> u32 {
        let mask = square(0.0, 0.0, f64::from(out_w), 8.0, 0.0, out_w, 8);
        let place = Place {
            h: 8,
            w: out_w,
            x: 0,
            y: 0,
        };
        let patched = patch_external(canvas, &mask, &edged(lo, hi), place).expect("貼れる");
        let ratio = 40.0 / f64::from(out_w);
        let reach = 3.0 * ratio.max(1.0);
        let mut checked = 0;
        for x in 0..out_w {
            let center = (f64::from(x) + 0.5) * ratio;
            // 読む最後の列（余裕つき）。左の 20 列より右へ出る画素は、調べない。
            if center + reach + 1.5 >= 20.0 {
                continue;
            }
            let value = pixel(&patched, x, 0)[channel];
            let (low, high) = (lo[channel].min(hi[channel]), lo[channel].max(hi[channel]));
            assert!(
                (low..=high).contains(&value),
                "{out_w} 幅 x={x} ch={channel}: {value}"
            );
            checked += 1;
        }
        checked
    }

    #[test]
    fn 境目のある外部の画像を縮小しても拡大しても読んだ画素の色の範囲を超えない() {
        // 暗い灰色 60 と明るい灰色 180 の境目。Lanczos は境目の両側で 60 を下回り 180 を上回る。キャンバスは不透明。
        let canvas = opaque(80, 8);
        let (lo, hi) = ([60, 60, 60, 255], [180, 180, 180, 255]);

        // 20 幅は縮小（2 倍）、80 幅は拡大（2 倍）。赤・緑・青のどれも、60〜180 に収まる。
        for out_w in [20, 80] {
            for channel in 0..3 {
                let checked = checked_inside_range(&canvas, lo, hi, out_w, channel);
                assert!(checked >= 5, "{out_w} 幅で調べた画素が少ない: {checked}");
            }
        }
    }

    #[test]
    fn 透明度に境目のある外部の画像を縮小しても拡大しても透明度が読んだ画素の範囲を超えない() {
        // 透明度 100 と 200 の境目。透明なキャンバスに貼ると、出力の透明度がそのまま見える。
        let canvas = Image::new(80, 8, vec![0; 80 * 8 * 4]).expect("作れる");
        let (lo, hi) = ([128, 128, 128, 100], [128, 128, 128, 200]);

        for out_w in [20, 80] {
            let checked = checked_inside_range(&canvas, lo, hi, out_w, 3);
            assert!(checked >= 5, "{out_w} 幅で調べた画素が少ない: {checked}");
        }
    }
}
