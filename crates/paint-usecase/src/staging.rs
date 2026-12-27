use crate::error::Error;
use crate::record::ensure_current;
use crate::store::{LogLine, Project, ProjectReader, Store};
use std::collections::BTreeMap;

pub(crate) struct Changes {
    blobs: BTreeMap<String, Vec<u8>>,
    lines: Vec<LogLine>,
    project: Option<Project>,
}

pub(crate) struct Staging<'a, S: ProjectReader> {
    base: &'a S,
    changes: Changes,
}

impl Changes {
    pub(crate) fn write(
        self,
        store: &mut (impl Store + ProjectReader),
        before: &Project,
    ) -> Result<(), Error> {
        let Some(project) = self.project else {
            return Ok(());
        };

        ensure_current(store, before)?;
        store.discard_unconfirmed(before.last_seq)?;
        for (hash, pixels) in &self.blobs {
            store.put_blob(hash, pixels)?;
        }
        for line in &self.lines {
            store.append_log(line)?;
        }
        store.write_project(&project)
    }
}

impl<'a, S: ProjectReader> Staging<'a, S> {
    pub(crate) fn new(base: &'a S) -> Self {
        let changes = Changes {
            blobs: BTreeMap::new(),
            lines: Vec::new(),
            project: None,
        };

        Self { base, changes }
    }

    pub(crate) fn into_changes(self) -> Changes {
        self.changes
    }
}

impl<S: ProjectReader> ProjectReader for Staging<'_, S> {
    fn read_blob(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
        let Some(pixels) = self.changes.blobs.get(hash) else {
            return self.base.read_blob(hash, expected_len);
        };
        if pixels.len() != expected_len {
            return Err(Error::HashMismatch(format!(
                "blob の長さが合いません（期待 {expected_len} バイト、実際 {} バイト）",
                pixels.len()
            )));
        }

        Ok(pixels.clone())
    }

    fn read_project(&self) -> Result<Project, Error> {
        match &self.changes.project {
            Some(project) => Ok(project.clone()),
            None => self.base.read_project(),
        }
    }
}

impl<S: ProjectReader> Store for Staging<'_, S> {
    fn discard_unconfirmed(&mut self, _last_seq: u64) -> Result<(), Error> {
        Ok(())
    }

    fn append_log(&mut self, line: &LogLine) -> Result<(), Error> {
        self.changes.lines.push(line.clone());
        Ok(())
    }

    fn commit(&mut self) -> Result<(), Error> {
        Ok(())
    }

    fn put_blob(&mut self, hash: &str, pixels: &[u8]) -> Result<(), Error> {
        self.changes.blobs.insert(hash.to_string(), pixels.to_vec());
        Ok(())
    }

    fn write_project(&mut self, project: &Project) -> Result<(), Error> {
        self.changes.project = Some(project.clone());
        Ok(())
    }
}
