use crate::error::Error;
use crate::{Place, Point};

// view の画像の座標を、絵の座標に直す。記録（.paint/views/vp-XXXX.json）の原点と倍率だけを持ち、絵の中身は見ない。
// 直すのは位置だけ。太さ・ぼかし・σ は、絵の画素のまま書くので、ここでは扱わない。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewMap {
    origin: Point,
    scale: Point,
}

impl ViewMap {
    // --view を付けないとき。何も変えない。原点の -0.0 は、x + (-0.0) が -0.0 を含めてどんな x もそのまま返すため（0.0 だと、-0.0 が 0.0 に変わる）。
    #[must_use]
    pub fn identity() -> Self {
        Self {
            origin: (-0.0, -0.0),
            scale: (1.0, 1.0),
        }
    }

    // 原点も倍率も有限で、倍率が 0 より大きいときだけ作れる。記録が壊れていないかの確かめに使う。
    #[must_use]
    pub fn new(origin: Point, scale: Point) -> Option<Self> {
        let finite = [origin.0, origin.1, scale.0, scale.1]
            .iter()
            .all(|value| value.is_finite());

        (finite && scale.0 > 0.0 && scale.1 > 0.0).then_some(Self { origin, scale })
    }

    /// patch --from self の --offset。差なので、倍率で割って四捨五入するだけ（原点は使わない）。
    /// # Errors
    /// 割った値が i32 に入らないとき（2）。
    pub fn offset(&self, (dx, dy): (i32, i32)) -> Result<(i32, i32), Error> {
        let x = rounded_i32(f64::from(dx) / self.scale.0)?;
        let y = rounded_i32(f64::from(dy) / self.scale.1)?;

        Ok((x, y))
    }

    /// pick の点。絵の座標に直して、切り下げる。
    #[must_use]
    pub fn pixel(&self, (x, y): (u32, u32)) -> (u32, u32) {
        let (canvas_x, canvas_y) = self.point((f64::from(x), f64::from(y)));

        // as u32 は、0 以上の値を切り下げて u32 にする（大きすぎれば最大値で止まり、あとで絵の外として断られる）。
        (canvas_x.floor() as u32, canvas_y.floor() as u32)
    }

    /// patch --from external の --place。左上の点は絵の座標に直して四捨五入し、幅と高さは倍率で割って四捨五入する。
    /// # Errors
    /// 値が整数に入らないとき、四捨五入した幅か高さが 0 のとき（2）。
    pub fn place(&self, place: Place) -> Result<Place, Error> {
        let (x, y) = self.point((f64::from(place.x), f64::from(place.y)));
        let w = rounded_u32(f64::from(place.w) / self.scale.0)?;
        let h = rounded_u32(f64::from(place.h) / self.scale.1)?;
        if w == 0 || h == 0 {
            return Err(Error::InvalidInput(format!(
                "--place の幅と高さを view の倍率（{}, {}）で割ると、{w}×{h} になります。絵の座標で 1 以上になるように、大きく書いてください",
                self.scale.0, self.scale.1
            )));
        }

        Ok(Place {
            h,
            w,
            x: rounded_i32(x)?,
            y: rounded_i32(y)?,
        })
    }

    /// 点（region add・stroke・smudge・gradient・clone の座標）を、絵の座標に直す。絵の座標 = 原点 + view の座標 ÷ 倍率。
    #[must_use]
    pub fn point(&self, (x, y): Point) -> Point {
        (
            self.origin.0 + x / self.scale.0,
            self.origin.1 + y / self.scale.1,
        )
    }

    /// 点の並びを、全部絵の座標に直す。
    #[must_use]
    pub fn points(&self, points: Vec<Point>) -> Vec<Point> {
        points.into_iter().map(|point| self.point(point)).collect()
    }
}

// 四捨五入して i32 にする。入らない値（NaN と無限大を含む）は入力の誤り。
fn rounded_i32(value: f64) -> Result<i32, Error> {
    let rounded = value.round();
    if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&rounded) {
        return Err(out_of_range(value));
    }

    // as i32 は、範囲に入ると確かめた値を整数にする。
    Ok(rounded as i32)
}

// 四捨五入して u32 にする。
fn rounded_u32(value: f64) -> Result<u32, Error> {
    let rounded = value.round();
    if !(0.0..=f64::from(u32::MAX)).contains(&rounded) {
        return Err(out_of_range(value));
    }

    Ok(rounded as u32)
}

fn out_of_range(value: f64) -> Error {
    Error::InvalidInput(format!(
        "view の倍率で直した値 {value} が、整数に入りません。--view を付けずに絵の座標で書くか、値を小さくしてください"
    ))
}

#[cfg(test)]
mod tests {
    use super::ViewMap;
    use crate::Place;
    use crate::error::Error;

    // 原点 (10, 20)、倍率 (2, 4)。
    fn map() -> ViewMap {
        ViewMap::new((10.0, 20.0), (2.0, 4.0)).expect("作れる")
    }

    #[test]
    fn 点は原点に倍率で割った値を足した絵の座標になる() {
        assert_eq!(map().point((6.0, 8.0)), (13.0, 22.0));
        assert_eq!(
            map().points(vec![(0.0, 0.0), (2.0, 4.0)]),
            vec![(10.0, 20.0), (11.0, 21.0)]
        );
    }

    #[test]
    fn view_を付けないときは符号つきのゼロも含めて座標が変わらない() {
        let same = ViewMap::identity().point((-0.0, 1.5));

        assert_eq!((same.0.to_bits(), same.1), ((-0.0_f64).to_bits(), 1.5));
    }

    #[test]
    fn offset_は倍率で割って四捨五入し原点は使わない() {
        assert_eq!(map().offset((5, -6)), Ok((3, -2)));
        assert_eq!(map().offset((-5, 1)), Ok((-3, 0)));
    }

    #[test]
    fn place_は左上の点を直し幅と高さを倍率で割って四捨五入する() {
        let place = Place {
            h: 10,
            w: 5,
            x: -4,
            y: 8,
        };

        assert_eq!(
            map().place(place),
            Ok(Place {
                h: 3,
                w: 3,
                x: 8,
                y: 22
            })
        );
    }

    #[test]
    fn place_の幅か高さが四捨五入で_0_になれば入力の誤りになる() {
        // 高さ 1 は、縦の倍率 4 で割ると 0.25（四捨五入で 0）。幅 1 は 0.5（四捨五入で 1）。
        let place = Place {
            h: 1,
            w: 1,
            x: 0,
            y: 0,
        };

        assert!(matches!(map().place(place), Err(Error::InvalidInput(_))));
    }

    #[test]
    fn pixel_は絵の座標に直して切り下げる() {
        assert_eq!(map().pixel((3, 7)), (11, 21));
        assert_eq!(map().pixel((0, 0)), (10, 20));
    }

    #[test]
    fn 整数に入らない値は入力の誤りになる() {
        let tiny = ViewMap::new((0.0, 0.0), (1e-12, 1.0)).expect("作れる");

        assert!(matches!(tiny.offset((100, 0)), Err(Error::InvalidInput(_))));
        assert!(matches!(
            tiny.place(Place {
                h: 1,
                w: 1,
                x: 1,
                y: 0
            }),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn 倍率が_0_以下か有限でなければ作れない() {
        assert_eq!(ViewMap::new((0.0, 0.0), (0.0, 1.0)), None);
        assert_eq!(ViewMap::new((0.0, 0.0), (1.0, -1.0)), None);
        assert_eq!(ViewMap::new((f64::NAN, 0.0), (1.0, 1.0)), None);
        assert_eq!(ViewMap::new((0.0, 0.0), (f64::INFINITY, 1.0)), None);
    }
}
