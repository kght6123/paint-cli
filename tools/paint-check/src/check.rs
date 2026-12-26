// crate は、このクレートの一番上。effect.rs の stmt_writes（文が外を変えるか）を使う。
use crate::effect::{declare, stmt_writes};
// HashSet は、重複しない値の集まり。「この名前はあるか」を速く調べられる。
use std::collections::HashSet;
use std::fmt;
// mem は、メモリ上の値を入れ替える道具のモジュール。
use std::mem;
// parse_file は、ファイルの文字を Rust の構造（木）に読む。
use syn::parse_file;
// Spanned を使うと、構造の各部分に .span()（コード上の場所）が使える。
use syn::spanned::Spanned;
// self は、syn::visit そのものを visit という名前で使う。Visit は「木を順にたどる」ためのトレイト。
use syn::visit::{self, Visit};
// syn の構造の型。Block は { } のまとまり、Stmt は文、Expr は式、Local は let の文、Pat は let の左側の形。
use syn::{
    Attribute, Block, ImplItemFn, ItemFn, ItemImpl, ItemMod, Local, Meta, Stmt, TraitItemFn,
};

// 違反1件。file と line と message を持つ。pub のフィールドは外から読める。
pub struct Violation {
    pub file: String,
    pub line: usize,
    pub message: String,
}

// Display を実装すると、{} で ファイル:行: 説明 の形に出せる。
impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // write! は、書き出し先 f に整形して書くマクロ。{} の位置に、後ろの値が順に入る。
        write!(f, "{}:{}: {}", self.file, self.line, self.message)
    }
}

// 検査の途中の状態。locals は、この関数の中で作った、中だけで使う変数の名前。
struct Checker {
    file: String,
    locals: HashSet<String>,
    violations: Vec<Violation>,
}

// Checker にメソッドを足す。
impl Checker {
    // let の文を見る。let は実行より前にそろえる。値を入れない let は禁止。
    fn check_local(&mut self, local: &Local, executed: Option<usize>) {
        let line = local.let_token.span.start().line;
        // ( , ) のタプルで、2つの値を同時に match する。init は let の右側（値）で、無いことがある。
        let message = match (&local.init, executed) {
            (None, _) => "値を入れずに名前だけ作る let があります（`let x = if … { … } else { … };` のように、値を入れて作ってください）".to_string(),
            (Some(_), Some(at)) => format!("実行（{at} 行目）のあとに let があります（let は実行より前にそろえるか、関数を分けてください）"),
            // 違反ではないので、何もせず関数を抜ける。
            (Some(_), None) => return,
        };

        // push は並びの最後に足す。line, は line: line, の省略形。
        self.violations.push(Violation {
            file: self.file.clone(),
            line,
            message,
        });
    }

    // 関数に入るとき、その関数の locals を空にして入れ替える。入れ子の関数が外の locals を引き継がないため。
    // mem::take は、中身を空（既定の値）に入れ替えて、古い値を返す。出るときに戻す。テストの関数は入らない。
    // impl FnOnce(&mut Self) は「1回だけ呼べる、Checker を受け取る処理」。関数ごとの違いは、この処理で渡す。
    fn in_fn(&mut self, attrs: &[Attribute], walk: impl FnOnce(&mut Self)) {
        if is_test(attrs) {
            return;
        }
        let saved = mem::take(&mut self.locals);
        walk(self);
        self.locals = saved;
    }
}

// Visit は syn の「木をたどる」トレイト。メソッドを書き換えたところだけ動きが変わり、ほかは既定どおりたどる。
// <'ast> はライフタイム（読んでいる木がいつまで生きるか）の名前。
impl<'ast> Visit<'ast> for Checker {
    // { } のまとまりに来たときの処理。上から文を見て、実行のあとの let を探し、そのまま中をたどる。
    // 中の let が足した locals は { } を出たら捨てるので、最初に clone して控え、最後に戻す。
    fn visit_block(&mut self, node: &'ast Block) {
        let saved = self.locals.clone();
        let last = node.stmts.len().saturating_sub(1);
        let mut executed: Option<usize> = None;

        for (index, stmt) in node.stmts.iter().enumerate() {
            // 最後の文が、; の無い式（返す部分）かを tail に入れる。matches! は、形が合えば true を返すマクロ。
            let tail = index == last && matches!(stmt, Stmt::Expr(_, None));
            // let の文なら、実行のあとに置かれていないか検査する。
            if let Stmt::Local(local) = stmt {
                self.check_local(local, executed);
            }
            // `let _ = 呼び出し();` も stmt_writes が実行に数えるので、上の if let とは別の if にしている。
            // 返す式（tail）は実行に数えない。まだ実行が無く、この文が外を変えるなら、ここが最初の実行。
            if !tail && executed.is_none() && stmt_writes(stmt, &self.locals) {
                executed = Some(stmt.span().start().line);
            }
            // この文の中をたどる。let の右側の中の { } は、この文より前の locals で判定する。
            self.visit_stmt(stmt);
            // let を見終えたあとで locals に反映する。これ以降の文から、新しい名前で判定される。
            if let Stmt::Local(local) = stmt {
                declare(&mut self.locals, local);
            }
        }
        self.locals = saved;
    }

    // impl の中のメソッド。テストなら飛ばす。
    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.in_fn(&node.attrs, |this| visit::visit_impl_item_fn(this, node));
    }

    // ふつうの関数。上と同じ形。
    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.in_fn(&node.attrs, |this| visit::visit_item_fn(this, node));
    }

    // impl のまとまり。#[cfg(test)] が付いていれば、中のメソッドも見ない。
    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        if !is_test(&node.attrs) {
            visit::visit_item_impl(self, node);
        }
    }

    // mod の中。#[cfg(test)] のモジュールなら、中を見ない。
    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        if !is_test(&node.attrs) {
            visit::visit_item_mod(self, node);
        }
    }

    // トレイトの中のメソッド。既定の本体（{ } があるもの）だけが対象。上と同じ形。
    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        self.in_fn(&node.attrs, |this| visit::visit_trait_item_fn(this, node));
    }
}

// （# Errors の意味は、lib.rs の check_dir の上に書いた。）
/// # Errors
/// 構文として読めなかったときに返す。
// 文字（ソース）を読んで、違反を返す。テストでもこの関数を使う。
pub fn check_source(file: &str, source: &str) -> Result<Vec<Violation>, syn::Error> {
    // ? は、読めなければここで Err を返す。
    let syntax = parse_file(source)?;
    let mut checker = Checker {
        file: file.to_string(),
        locals: HashSet::new(),
        violations: Vec::new(),
    };

    // visit_file で、ファイル全体をたどり始める。
    checker.visit_file(&syntax);

    Ok(checker.violations)
}

// &[T] は、T の並びを借りたもの。#[test] か #[cfg(test)] が付いているかを見る。
fn is_test(attrs: &[Attribute]) -> bool {
    // any は、1つでも条件に合えば true。
    attrs.iter().any(|attr| match &attr.meta {
        // Meta は属性の中身の形。Path は #[test]、List は #[cfg(test)] のように ( ) が付くもの、NameValue は #[名前 = 値]。
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) => list.path.is_ident("cfg") && list.tokens.to_string() == "test",
        Meta::NameValue(_) => false,
    })
}
