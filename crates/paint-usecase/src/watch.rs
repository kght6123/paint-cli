// watch は、project.json の変更を知る約束。paint serve の SSE が使う。実装（ファイルの更新時刻を見る）は paint-infra にあり、usecase は中身を知らない。
use crate::error::Error;
use std::time::Duration;

// project.json の「変わったかどうか」を比べる目印。同じ目印なら、変わっていない。中身は、実装が決める（更新時刻と大きさ）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stamp {
    pub len: u64,
    pub modified_nanos: u128,
}

// project.json の変更を見る約束。読むだけで、何も書かない。複数のスレッドから同時に呼べる。
pub trait ProjectWatcher: Send + Sync {
    /// いまの project_revision。project.json の置き換えは一瞬なので、書く paint のロックを待たずに読む。
    /// # Errors
    /// project.json が無い・読めない・壊れているとき。
    fn revision(&self) -> Result<u64, Error>;

    /// いまの目印。
    /// # Errors
    /// project.json が無い・調べられないとき。
    fn stamp(&self) -> Result<Stamp, Error>;

    /// since から変わるのを、最長 timeout まで待つ。変わったら新しい目印、変わらなければ since と同じ目印を返す。
    /// # Errors
    /// project.json が無い・調べられないとき。
    fn wait(&self, since: Stamp, timeout: Duration) -> Result<Stamp, Error>;
}
