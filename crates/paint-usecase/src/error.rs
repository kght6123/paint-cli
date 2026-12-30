// use は他のモジュールの名前を使えるようにする。std は標準ライブラリ。fmt は「文字への書き出し」の部品。
// :: は「の中の」。std::fmt は「std の中の fmt」。use のあとは、fmt::Display のように前半を省いて書ける。
// 曲線の誤りの型と、点の数の上限（メッセージに入れる）。
// { } の中の MAX_SEGMENTS は、割った直線の数の上限の定数。メッセージの文に埋め込むために取り込む。
use paint_domain::curve::{CurveError, MAX_POINTS, MAX_SEGMENTS};
use paint_domain::image::ImageError;
// メッセージに上限の値を入れるので、定数も取り込む。
use paint_domain::region::{MAX_COORD, MAX_FEATHER, RegionError};
// 線の誤りの型と、太さの上限（メッセージに入れる）。
// MAX_WIDTH_COUNT は、太さの個数の上限の定数。MAX_WIDTH と同じく、メッセージの文に埋め込むために取り込む。
use paint_domain::stroke::{MAX_WIDTH, MAX_WIDTH_COUNT, StrokeError};
use paint_domain::view::ViewError;
use std::fmt;

// #[...] は属性。すぐ下の項目（ここでは enum）に付ける、コンパイラへの指示。derive(...) はその1つ。
// derive は、決まった機能を自動で作る。Debug は {:?} で中身を表示できる。PartialEq と Eq は == で比べられる。Clone は .clone() で複製できる。
#[derive(Clone, Debug, Eq, PartialEq)]
// enum は列挙型。「いくつかの形のうちどれか」を表す。pub は外のクレートからも使える。
// Conflict(String) のように ( ) があると、その形は値（ここでは説明の文字列 String）を1つ持つ。
// 形ごとに終了コードが決まる（対応は paint-cli に置く）。ここは外のライブラリに依存しない。
pub enum Error {
    Conflict(String),
    HashMismatch(String),
    Internal(String),
    InvalidInput(String),
    NotFound(String),
}

// impl 型 { } は、その型にメソッド（型に結びついた関数）を足す。
impl Error {
    // must_use は、戻り値を使わずに捨てると警告を出す指示。
    #[must_use]
    // fn は関数の定義。&self は「自分を借りる（読むだけ）」。-> の後ろが戻り値の型。
    // &str は文字列を借りたもの。借りるだけなのでコピーしない。
    pub fn message(&self) -> &str {
        // match は値の形ごとに処理を分ける。全部の形を書かないとコンパイルできない（書き忘れが赤になる）。
        // Self は impl の対象の型（ここでは Error）。| は「どれかに当てはまれば」。
        // Self::Conflict(message) は、中の String を message という名前で借りる。
        match self {
            Self::Conflict(message)
            | Self::HashMismatch(message)
            | Self::Internal(message)
            | Self::InvalidInput(message)
            | Self::NotFound(message) => message,
        }
    }
}

// impl トレイト for 型 は、型にトレイト（決まったメソッドの組）を実装する。
// Display を実装すると {} や .to_string() で文字にできる。
impl fmt::Display for Error {
    // &mut は「書き換えもする借り方」。f は書き出し先。'_ はライフタイム（借りた値がいつまで使えるか）を、コンパイラにおまかせする印。
    // fmt::Result は、成功か失敗かを返す型。
    // fmt::Result の :: も同じ意味で、fmt の中の Result 型のこと。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // 最後の式に ; が無いと、その値がそのまま戻り値になる。
        f.write_str(self.message())
    }
}

// 標準の「エラー」のトレイトを実装する。決まったメソッドは既定のものを使うので、中身は空。
// std::error::Error は、自作の Error と名前が同じ。:: を付けて、標準ライブラリのほうだと区別している。
impl std::error::Error for Error {}

// From<A> for B は、A から B へ変える約束。? のときに自動で使われ、ImageError を Error に変えられる。
// 画像の型の誤り（paint-domain）を、入力の誤り（終了コード2）にそろえる。
impl From<ImageError> for Error {
    // Self は Error のこと。
    fn from(error: ImageError) -> Self {
        // match は、値の形ごとに分ける。_ を使わず全部の形を書くので、RegionError に形が増えたらここでコンパイルが通らなくなる。
        match error {
            // 0 画素の画像は、PNG としても project.json としても成り立たないので、入力の誤りにする。
            ImageError::Empty => {
                Self::InvalidInput("画像の幅と高さは1以上にしてください".to_string())
            }
            // match の腕が1行で入りきらないときは { } で囲む。ImageError の形は3つとも書いている。
            ImageError::LengthMismatch => {
                Self::InvalidInput("画素列の長さが 幅×高さ×4 と合いません".to_string())
            }
            ImageError::TooLarge => Self::InvalidInput("画像が大きすぎます".to_string()),
        }
    }
}

// view の誤りも、頼み方の誤り（入力の誤り、終了コード2）にそろえる。Image の中身は、画像の型の変換に任せる。
impl From<ViewError> for Error {
    fn from(error: ViewError) -> Self {
        match error {
            ViewError::EmptyBbox => {
                Self::InvalidInput("bbox の幅と高さは1以上にしてください".to_string())
            }
            ViewError::Image(inner) => Self::from(inner),
            ViewError::InvalidMaxSide => Self::InvalidInput(format!(
                "--max-side は 1 以上 {} 以下にしてください",
                paint_domain::view::MAX_SIDE_LIMIT
            )),
            ViewError::InvalidScale => {
                Self::InvalidInput("--scale は 0 より大きい有限の数にしてください".to_string())
            }
            ViewError::OutsideImage => Self::InvalidInput(
                "bbox が画像の外です（左上が画像の中に入る範囲を指定してください）".to_string(),
            ),
        }
    }
}

// region の誤りも、頼み方の誤り（入力の誤り、終了コード2）にそろえる。
// From を実装すると、? や Error::from(x) で、RegionError を Error に直せる（ViewError と同じ形）。
impl From<RegionError> for Error {
    fn from(error: RegionError) -> Self {
        match error {
            // format! は、{ } の中に値を入れた String を作る。MAX_FEATHER のように定数も { } に書ける。
            RegionError::InvalidFeather => Self::InvalidInput(format!(
                "--feather は 0 以上 {MAX_FEATHER} 以下の数にしてください"
            )),
            RegionError::NotFinite => {
                Self::InvalidInput("多角形の座標は有限の数にしてください".to_string())
            }
            RegionError::OutOfRange => Self::InvalidInput(format!(
                "多角形の座標は絶対値 {MAX_COORD} 以下にしてください"
            )),
            RegionError::TooFewPoints => {
                Self::InvalidInput("多角形の点は 3 つ以上にしてください".to_string())
            }
            RegionError::TooLarge => {
                Self::InvalidInput("範囲が大きすぎます（ぼかしの分も含めて数えます）".to_string())
            }
            RegionError::ZeroArea => {
                Self::InvalidInput("多角形の面積が 0 です（点が一直線に並んでいます）".to_string())
            }
        }
    }
}

// 曲線の誤りも、頼み方の誤り（入力の誤り、終了コード2）にそろえる。
// RegionError と同じ形の From。CurveError を Error に直す。
impl From<CurveError> for Error {
    // Self は、いま実装している型（Error）のこと。
    fn from(error: CurveError) -> Self {
        match error {
            // 5 つの形は、どれも InvalidInput に包んで、人が読む文を付ける。
            CurveError::DuplicatePoint => Self::InvalidInput("同じ点が続いています".to_string()),
            CurveError::NotFinite => Self::InvalidInput("点は有限の数にしてください".to_string()),
            // {MAX_COORD} のように、定数を { } に書いて文に埋め込める（region と同じ）。
            CurveError::OutOfRange => Self::InvalidInput(format!("点は絶対値 {MAX_COORD} 以下")),
            CurveError::TooFewPoints => Self::InvalidInput("点が足りません".to_string()),
            CurveError::TooManyPoints => Self::InvalidInput(format!("点は {MAX_POINTS} 個まで")),
            // 割った直線の数の上限。点を作る前に数えて断る。
            // format!("... {MAX_SEGMENTS} ...") は、定数 MAX_SEGMENTS の値を文に埋め込む（上の {MAX_COORD} と同じ）。文が長いので、format!( のあとで改行して、文を次の行に書く（rustfmt の形）。
            // 腕の終わりの )), は、format!( を閉じる ) と、Self::InvalidInput( を閉じる ) と、腕の区切りの , 。
            CurveError::TooManySegments => Self::InvalidInput(format!(
                "曲線を割った直線が {MAX_SEGMENTS} 本を超えます（点の間を近づけるか、点を減らしてください）"
            )),
        }
    }
}

// 線の誤りも、同じく入力の誤り（終了コード2）。範囲の誤り（ぼかし・大きさ）は、region と同じ文にする。
// StrokeError も同じ。
impl From<StrokeError> for Error {
    fn from(error: StrokeError) -> Self {
        match error {
            // 右が長い腕は { } で包む（rustfmt がそう整える）。
            StrokeError::InvalidPoints => {
                Self::InvalidInput("点は 1 つ以上にしてください".to_string())
            }
            // {MAX_WIDTH} は、太さの上限の定数。
            StrokeError::InvalidWidth => Self::InvalidInput(format!(
                "--width は 0 以上 {MAX_WIDTH} 以下で、全部 0 は不可"
            )),
            // Region(inner) は、中の RegionError を inner に取り出す。Self::from(inner) は、上の From<RegionError> を呼ぶ（region と同じ文になる）。
            StrokeError::Region(inner) => Self::from(inner),
            StrokeError::TooHeavy => Self::InvalidInput("線の計算が大きすぎます".to_string()),
            // 右が長い腕は { } で包む（上の InvalidPoints と同じ）。format!("--width は {MAX_WIDTH_COUNT} 個まで") は、定数の値を文に埋め込む。
            StrokeError::TooManyWidths => {
                Self::InvalidInput(format!("--width は {MAX_WIDTH_COUNT} 個まで"))
            }
        }
    }
}

// cfg(test) は「テストを動かすときだけ」の指示。mod は、まとまり（モジュール）を作る。
#[cfg(test)]
mod tests {
    // super は1つ上のモジュール。ここでは、上のファイルの Error を使う。
    use super::Error;
    // テストで、誤りの値を作るために使う。
    use paint_domain::curve::CurveError;
    use paint_domain::image::ImageError;
    use paint_domain::region::RegionError;
    use paint_domain::stroke::StrokeError;
    use paint_domain::view::ViewError;

    // test は、テスト関数の印。cargo test が動かす。
    #[test]
    fn 表示はメッセージだけになる() {
        // let は変数を作る。"..." は &str で、.to_string() で持ち主のある String にする。
        let error = Error::NotFound("blob がありません".to_string());

        // 名前!(...) はマクロ。assert_eq! は2つの値が等しいか確かめ、違えばテストを落とす。
        assert_eq!(error.to_string(), "blob がありません");
    }

    #[test]
    fn どの種類でもメッセージを取り出せる() {
        // [a, b, c] は配列（同じ型の値を並べたもの）。
        let errors = [
            Error::Conflict("a".to_string()),
            Error::HashMismatch("b".to_string()),
            Error::Internal("c".to_string()),
            Error::InvalidInput("e".to_string()),
            Error::NotFound("d".to_string()),
        ];

        // Vec<T> は伸びる配列。: の後ろは変数の型。
        // iter() は1つずつ取り出す。map(f) は各要素に f を当てる。collect() は結果を集めて Vec にする。
        let messages: Vec<&str> = errors.iter().map(Error::message).collect();

        assert_eq!(messages, ["a", "b", "c", "e", "d"]);
    }

    #[test]
    fn viewの誤りはどれも入力の誤りになる() {
        let errors = [
            ViewError::EmptyBbox,
            ViewError::Image(ImageError::TooLarge),
            ViewError::InvalidMaxSide,
            ViewError::InvalidScale,
            ViewError::OutsideImage,
        ];

        // for は、配列の値を順に取り出して、繰り返す。
        for error in errors {
            // Error::from(error) で変換して、InvalidInput の形かを matches! で確かめる。_ は中身は見ない。
            assert!(matches!(Error::from(error), Error::InvalidInput(_)));
        }
    }

    #[test]
    // テスト名は日本語。
    fn regionの誤りはどれも入力の誤りになる() {
        let errors = [
            RegionError::InvalidFeather,
            RegionError::NotFinite,
            RegionError::OutOfRange,
            RegionError::TooFewPoints,
            RegionError::TooLarge,
            RegionError::ZeroArea,
        ];

        for error in errors {
            // 同じ確かめ。
            assert!(matches!(Error::from(error), Error::InvalidInput(_)));
        }
    }

    #[test]
    // 配列と for で、全部の形を 1 つずつ確かめる。
    fn 曲線と線の誤りはどれも入力の誤りになる() {
        // [ , ] は配列。CurveError の全部の形を 1 つずつ並べる。
        let curves = [
            CurveError::DuplicatePoint,
            CurveError::NotFinite,
            CurveError::OutOfRange,
            CurveError::TooFewPoints,
            CurveError::TooManyPoints,
            CurveError::TooManySegments,
        ];
        // 線の誤りも同じ。Region(...) は、中に RegionError を持つ形。
        let strokes = [
            StrokeError::InvalidPoints,
            StrokeError::InvalidWidth,
            StrokeError::Region(RegionError::TooLarge),
            StrokeError::TooHeavy,
            StrokeError::TooManyWidths,
        ];

        // for は、配列の要素を 1 つずつ（持ち主ごと）取り出して繰り返す。
        for error in curves {
            assert!(matches!(Error::from(error), Error::InvalidInput(_)));
        }
        for error in strokes {
            assert!(matches!(Error::from(error), Error::InvalidInput(_)));
        }
    }

    #[test]
    // matches!(値, 形) は、値がその形かを true / false で返す。_ は中身は見ないという意味。
    fn 画像の長さの誤りは入力の誤りになる() {
        let mismatch = Error::from(ImageError::LengthMismatch);
        let too_large = Error::from(ImageError::TooLarge);
        let empty = Error::from(ImageError::Empty);

        assert!(matches!(empty, Error::InvalidInput(_)));
        assert!(matches!(mismatch, Error::InvalidInput(_)));
        assert!(matches!(too_large, Error::InvalidInput(_)));
    }
}
