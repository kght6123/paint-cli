use crate::error::Error;

pub const FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImageRef {
    pub blob: String,
    pub height: u32,
    pub width: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LogLine {
    Header {
        app_version: String,
        format: u32,
        input_blake3: String,
    },
    Init {
        image: ImageRef,
        seq: u64,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Project {
    pub image: ImageRef,
    pub last_seq: u64,
    pub project_revision: u64,
}

pub trait Store {
    fn append_log(&mut self, line: &LogLine) -> Result<(), Error>;

    fn put_blob(&mut self, hash: &str, pixels: &[u8]) -> Result<(), Error>;

    fn write_project(&mut self, project: &Project) -> Result<(), Error>;
}
