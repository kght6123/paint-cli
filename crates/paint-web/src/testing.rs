// テスト用の部品。保存をメモリに差し替える（paint-infra は使わない）。
// #![...] は、ファイル全体に付ける属性。cfg(test) は、テストのときだけ組み込む。このファイルは、全部がテスト用。
#![cfg(test)]

use crate::events::Events;
use crate::http::Request;
use paint_usecase::codec::ImageCodec;
use paint_usecase::error::Error;
use paint_usecase::store::{Checkpoint, ImageRef, Project, ProjectReader, Region};
use paint_usecase::watch::{ProjectWatcher, Stamp};
use paint_usecase::{Image, blake3_hex};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

// 偽物の監視。メモリ上の版が変わると（bump）、目印が変わる。ファイルは見ない。
// Mutex は、複数のスレッドから 1 つずつ順番に使える入れ物（lock() で借りる）。偽物の版を持つ。
// Mutex は、複数のスレッドから 1 つずつ順番に使える入れ物（lock() で借りる）。偽物の版を持つ。
pub struct FakeWatcher {
    revision: Mutex<u64>,
}

// 偽物の PNG。幅と高さの下位 1 バイトのあとに、画素をそのまま並べる。
// 中身の無い構造体。ImageCodec の約束を満たすためだけの偽物。
pub struct FakeCodec;

// メモリ上の保存。blob は、名前（画素のハッシュ）から画素を引く表。
// Clone を付けると .clone() で複製できる。
#[derive(Clone)]
// BTreeMap<String, Vec<u8>> は、名前（キー）から値を引く表。キーの順に並ぶ。
pub struct MemorySource {
    blobs: BTreeMap<String, Vec<u8>>,
    project: Project,
}

// 約束（trait）を、偽物で実装する。encode は、幅と高さの下位 1 バイトのあとに画素を並べただけのバイト列を返す。
impl ImageCodec for FakeCodec {
    fn decode(&self, _bytes: &[u8]) -> Result<Image, Error> {
        Err(Error::Internal("使わない".to_string()))
    }

    fn encode(&self, image: &Image) -> Result<Vec<u8>, Error> {
        let mut bytes = vec![
            image.width().to_le_bytes()[0],
            image.height().to_le_bytes()[0],
        ];
        bytes.extend_from_slice(image.pixels());

        Ok(bytes)
    }
}

// 保存の読み取りを、メモリ上の表で実装する。get(hash) は Option を返し、cloned() で複製し、ok_or_else で、無ければ NotFound のエラーにする。
impl ProjectReader for MemorySource {
    fn read_blob(&self, hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
        self.blobs
            .get(hash)
            .cloned()
            .ok_or_else(|| Error::NotFound("blob".to_string()))
    }

    fn read_project(&self) -> Result<Project, Error> {
        Ok(self.project.clone())
    }
}

impl MemorySource {
    // 2×1 の画像。cp-0001（名前「赤」）は赤、cp-0002 といまの画像は緑。範囲 r1 が 1 つ。
    #[must_use]
    // 2×1 の画像の見本。クロージャ checkpoint は、チェックポイントを 1 つ作る小さな関数（外の変数は使わない）。BTreeMap::from([...]) は、(キー, 値) の組の配列から表を作る。
    pub fn sample() -> Self {
        let red = [255, 0, 0, 255, 255, 0, 0, 255];
        let green = [0, 255, 0, 255, 0, 255, 0, 255];
        let checkpoint = |id: &str, name: Option<&str>, pixels: &[u8], revision: u64| Checkpoint {
            id: id.to_string(),
            image: reference(pixels),
            name: name.map(ToString::to_string),
            project_revision: revision,
            regions: Vec::new(),
            restored_from: None,
            seq: revision,
        };

        Self {
            blobs: BTreeMap::from([
                (blake3_hex(&red), red.to_vec()),
                (blake3_hex(&green), green.to_vec()),
            ]),
            project: Project {
                checkpoints: vec![
                    checkpoint("cp-0001", Some("赤"), &red, 2),
                    checkpoint("cp-0002", None, &green, 4),
                ],
                image: reference(&green),
                last_seq: 4,
                next_region: 2,
                project_revision: 4,
                regions: vec![Region {
                    feather: 1.5,
                    id: "r1".to_string(),
                    polygon: vec![(0.0, 0.0), (2.0, 0.0), (2.0, 1.0)],
                }],
            },
        }
    }
}

// new は Arc に入れて返す（複数のスレッドで持ち合うため）。bump は版を 1 つ進める。
// new は Arc に入れて返す（複数のスレッドで持ち合うため）。bump は版を 1 つ進める。
impl FakeWatcher {
    #[must_use]
    pub fn new(revision: u64) -> Arc<Self> {
        Arc::new(Self {
            revision: Mutex::new(revision),
        })
    }

    // 版を 1 つ進める（project.json が書き換わったことにする）。
    // if let Ok(mut revision) = self.revision.lock() は、借りられたときだけ中に入る。*revision += 1 は、借りた値の中身を 1 増やす（* で、借りた先の値を指す）。
    // if let Ok(mut revision) = self.revision.lock() は、借りられたときだけ中に入る。*revision += 1 は、借りた値の中身を 1 増やす（* で、借りた先の値を指す）。
    pub fn bump(&self) {
        if let Ok(mut revision) = self.revision.lock() {
            *revision += 1;
        }
    }

    // map_or(0, |revision| *revision) は、借りられなければ 0、借りられれば中身。
    // map_or(0, |revision| *revision) は、借りられなければ 0、借りられれば中身。
    fn current(&self) -> u64 {
        self.revision.lock().map_or(0, |revision| *revision)
    }
}

// 本物の監視（ファイルの更新時刻）の代わりに、メモリ上の版を目印にする。wait は、2 ミリ秒ごとに確かめる。
// 本物の監視（ファイルの更新時刻）の代わりに、メモリ上の版を目印にする。wait は、2 ミリ秒ごとに確かめる。
impl ProjectWatcher for FakeWatcher {
    fn revision(&self) -> Result<u64, Error> {
        Ok(self.current())
    }

    fn stamp(&self) -> Result<Stamp, Error> {
        Ok(Stamp {
            len: 0,
            modified_nanos: u128::from(self.current()),
        })
    }

    fn wait(&self, since: Stamp, timeout: Duration) -> Result<Stamp, Error> {
        let deadline = Instant::now() + timeout;
        loop {
            let now = self.stamp()?;
            if now != since || Instant::now() >= deadline {
                return Ok(now);
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}

// 2×1 の画像の参照。
// 画像の参照（blob の名前は、画素の BLAKE3 ハッシュ）。
fn reference(pixels: &[u8]) -> ImageRef {
    ImageRef {
        blob: blake3_hex(pixels),
        height: 1,
        width: 2,
    }
}

// GET のリクエスト。query は ? の後ろ。
#[must_use]
// GET のリクエストを作るテスト用の関数。
pub fn get(path: &str, query: &str) -> Request {
    Request {
        fetch_sites: Vec::new(),
        hosts: vec!["127.0.0.1:1".to_string()],
        method: "GET".to_string(),
        origins: Vec::new(),
        path: path.to_string(),
        query: query.to_string(),
    }
}

// 設定の見本（版 4 の偽物の監視）。
#[must_use]
// 偽物の監視を持つ Events（既定の間隔）。
// 偽物の監視を持つ Events（既定の間隔）。
pub fn events() -> Events {
    Events::new(FakeWatcher::new(4))
}
