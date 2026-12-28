use crate::error::Error;
use crate::record::ensure_current;
use crate::store::{LogLine, Project, ProjectReader, Store};
// BTreeMap は、キー順に並ぶ「キー → 値」の表。
use std::collections::BTreeMap;

// const は、実行前に値が決まる定数。usize は大きさや個数の整数の型。1024 を 3 回掛けると 1 GiB のバイト数。
pub(crate) const MAX_STAGED_BYTES: usize = 2 * 1024 * 1024 * 1024;

// Changes は、まだ書いていない変更。blob は名前（ハッシュ）ごとに 1 つ。
pub(crate) struct Changes {
    blobs: BTreeMap<String, Vec<u8>>,
    lines: Vec<LogLine>,
    project: Option<Project>,
}

// Staging は、本物の保存先の手前に置く層。書いたつもりの中身をメモリにためて、本物には何も書かない。
// <'a, S: ProjectReader> は、借りる長さの名前 'a と、「ProjectReader を満たす型 S」という型の引数。
pub(crate) struct Staging<'a, S: ProjectReader> {
    // &'a S は、S を 'a の間だけ借りる。読むだけなので、読み取り専用の保存先（--dry-run）でも使える。
    base: &'a S,
    changes: Changes,
    // bool は true か false の 2 値の型。フィールドと同じ名前のメソッドを持ってもよい（呼び方が違う）。
    // true のときは、project.json を書き換えるたびに、もう参照されない blob をメモリから捨てる（--dry-run の再生用）。
    discarding: bool,
    // limit はためてよい合計、staged はいまの合計（どちらもバイト数）。
    limit: usize,
    staged: usize,
}

// Changes のメソッド。
impl Changes {
    /// ためた変更を、blob → ログ → project.json（1回）の順で書く。途中で止まっても project.json は前のままで、足したログ行は次の書き込みの前に切り詰められる。
    /// # Errors
    /// project.json が `before` から変わっているとき（4）、保存に失敗したとき。
    pub(crate) fn write(
        // self（& なし）は、値を持ち去って受け取る。書いたら、この Changes はもう使えない。
        self,
        store: &mut (impl Store + ProjectReader),
        before: &Project,
    ) -> Result<(), Error> {
        // let 形 = 値 else { } は、形が合わなければ else の中で抜ける。何もためていなければ（操作が無い）、何も書かない。
        let Some(project) = self.project else {
            return Ok(());
        };

        ensure_current(store, before)?;
        // 前の操作の残り（未確定のログ行）を切り詰めてから、足していく。
        store.discard_unconfirmed(before.last_seq)?;
        // &表 を for で回すと、(キー, 値) の組が順に出る。
        for (hash, pixels) in &self.blobs {
            store.put_blob(hash, pixels)?;
        }
        for line in &self.lines {
            store.append_log(line)?;
        }
        // project.json を書くのは最後の 1 回だけ。ここまで来て初めて、全部の操作が反映される。
        store.write_project(&project)
    }
}

// impl<型の引数> 型<型の引数> { } は、型の引数を持つ型のメソッド。
impl<'a, S: ProjectReader> Staging<'a, S> {
    pub(crate) fn new(base: &'a S) -> Self {
        let changes = Changes {
            blobs: BTreeMap::new(),
            lines: Vec::new(),
            project: None,
        };

        Self {
            base,
            changes,
            // 初期値は false。捨てたいときだけ、メソッドの discarding で true に変える。
            discarding: false,
            limit: MAX_STAGED_BYTES,
            staged: 0,
        }
    }

    // 上限だけを変えた値を作って返す。..self は「残りのフィールドは self から持ってくる」。テストで小さい上限を使う。
    pub(crate) fn limited(self, limit: usize) -> Self {
        Self { limit, ..self }
    }

    // 捨てるモードだけを変えた値を返す。本番は blob を全部書くので使わない。書かない --dry-run の再生だけが使う。
    pub(crate) fn discarding(self) -> Self {
        // limited と同じ。フィールドを 1 つだけ書き換え、残りを ..self から持ってくる。
        Self {
            discarding: true,
            ..self
        }
    }

    // いまの画像とチェックポイントの画像のどれからも参照されない blob を捨てて、ためた合計を数え直す。
    fn discard_unreferenced(&mut self, project: &Project) {
        // &mut は書き換える借り方。blobs の借用は、下の self.staged とは別のフィールドなので同時に使える。
        let blobs = &mut self.changes.blobs;
        // retain は、クロージャが true を返した要素だけを残す。引数は (キーの借用, 値の借用)。値は使わないので _。
        blobs.retain(|hash, _| {
            // *hash は、借りているキーの中身（String）。|| は「どちらか」。いまの画像か、どれかのチェックポイントの画像なら残す。
            *hash == project.image.blob
                || project
                    .checkpoints
                    .iter()
                    // any は、1 つでも条件に合えば true。
                    .any(|checkpoint| checkpoint.image.blob == *hash)
        });
        // values は値だけの並び。Vec::len は、関数の名前をそのままクロージャの代わりに渡す書き方。sum は足し合わせる（型は staged から決まる）。
        self.staged = blobs.values().map(Vec::len).sum();
    }

    // 借りている base を手放して、ためた変更だけを取り出す。このあと本物の保存先を書き換えられる。
    pub(crate) fn into_changes(self) -> Changes {
        self.changes
    }
}

// impl 約束 for 型 は、型に約束（trait）を実装する。'_ は、借りる長さをコンパイラに任せる書き方。
// 読むときは、ためた中身を先に見て、無ければ本物を読む。
impl<S: ProjectReader> ProjectReader for Staging<'_, S> {
    fn read_blob(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
        // get は、あれば Some(値の借用)。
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
        // この実行で書き換えていれば、書き換えた後の project を返す。
        match &self.changes.project {
            Some(project) => Ok(project.clone()),
            None => self.base.read_project(),
        }
    }
}

// 書くほうは、全部メモリに足すだけ。
impl<S: ProjectReader> Store for Staging<'_, S> {
    // 切り詰めは、本物に書くとき（write）にまとめて行う。先頭の _ は「使わない」印。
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
        // contains_key は、表にそのキーがあるかを bool で返す。! は否定。同じ名前の blob は 1 回だけ数える。
        let new = !self.changes.blobs.contains_key(hash);
        // if は値を返せるので、足し算の右側にそのまま書ける。
        let total = self.staged + if new { pixels.len() } else { 0 };
        if total > self.limit {
            return Err(Error::InvalidInput(format!(
                "まとめて書く画像の合計が上限（{} バイト）を超えます。操作を分けてください",
                self.limit
            )));
        }
        self.staged = total;
        self.changes.blobs.insert(hash.to_string(), pixels.to_vec());
        Ok(())
    }

    fn write_project(&mut self, project: &Project) -> Result<(), Error> {
        self.changes.project = Some(project.clone());
        // 捨てるモードのときだけ、いまの project から参照されない blob を捨てる。
        if self.discarding {
            self.discard_unreferenced(project);
        }
        Ok(())
    }
}
