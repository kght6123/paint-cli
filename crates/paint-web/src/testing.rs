// テスト用の部品。保存をメモリに差し替える（paint-infra は使わない）。
#![cfg(test)]

use crate::http::Request;
use paint_usecase::codec::ImageCodec;
use paint_usecase::error::Error;
use paint_usecase::store::{Checkpoint, ImageRef, Project, ProjectReader, Region};
use paint_usecase::{Image, blake3_hex};
use std::collections::BTreeMap;

// 偽物の PNG。幅と高さの下位 1 バイトのあとに、画素をそのまま並べる。
pub struct FakeCodec;

// メモリ上の保存。blob は、名前（画素のハッシュ）から画素を引く表。
#[derive(Clone)]
pub struct MemorySource {
    blobs: BTreeMap<String, Vec<u8>>,
    project: Project,
}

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

// 2×1 の画像の参照。
fn reference(pixels: &[u8]) -> ImageRef {
    ImageRef {
        blob: blake3_hex(pixels),
        height: 1,
        width: 2,
    }
}

// GET のリクエスト。query は ? の後ろ。
#[must_use]
pub fn get(path: &str, query: &str) -> Request {
    Request {
        hosts: vec!["127.0.0.1:1".to_string()],
        method: "GET".to_string(),
        path: path.to_string(),
        query: query.to_string(),
    }
}
