// crate は、このクレートの一番上。effect.rs の stmt_writes（文が外を変えるか）を使う。
use crate::effect::stmt_writes;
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
use syn::{Attribute, Block, Expr, ImplItemFn, ItemFn, ItemMod, Local, Meta, Pat, Stmt};

// const は定数。[型; 個数] は、個数が決まった配列。
// let mut x = a.clone() のように、新しい値を作るメソッド。x を変えても、もとの a は変わらない。
const OWNED_METHODS: [&str; 5] = ["clone", "collect", "to_owned", "to_string", "to_vec"];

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

// 関数の中の let を探して、locals に入れる名前を集める。
// derive(Default) は、既定の値（空の HashSet）で作れるようにする。LocalFinder::default() で作る。
#[derive(Default)]
struct LocalFinder {
    names: HashSet<String>,
}

// Checker にメソッドを足す。
impl Checker {
    // &mut self は、自分を書き換える借り方。1つの { } の文を、上から順に見る。
    fn check_block(&mut self, block: &Block) {
        // usize は 0 以上の整数（個数や番号に使う）。saturating_sub は、引き算して 0 より下には行かない。
        let last = block.stmts.len().saturating_sub(1);
        // 最初の「実行」の行番号。Option<usize> は、値がある（Some）か、まだ無い（None）か。
        let mut executed: Option<usize> = None;

        // enumerate は (番号, 値) の組にして出す。
        for (index, stmt) in block.stmts.iter().enumerate() {
            // 最後の文で、; が無い式なら「返す」部分。matches! は、形が合えば true を返すマクロ。
            let tail = index == last && matches!(stmt, Stmt::Expr(_, None));
            // if let は、形が合うときだけ中身を取り出して実行する。Stmt::Local は let の文。
            if let Stmt::Local(local) = stmt {
                self.check_local(local, executed);
            }
            // ! は「でない」。まだ実行が無く、この文が外を変えるなら、ここが最初の実行。
            // `let _ = 呼び出し();` も、stmt_writes が実行に数える。そのため、上の if let とは別の if にしている。
            if !tail && executed.is_none() && stmt_writes(stmt, &self.locals) {
                executed = Some(stmt.span().start().line);
            }
        }
    }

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

    // 関数に入るとき、その関数の locals を作って入れ替える。古い locals を返すので、出るときに戻せる。
    fn enter(&mut self, block: &Block) -> HashSet<String> {
        let mut finder = LocalFinder::default();

        finder.visit_block(block);

        // replace は、中身を新しい値に入れ替えて、古い値を返す。
        mem::replace(&mut self.locals, finder.names)
    }
}

// Visit は syn の「木をたどる」トレイト。メソッドを書き換えたところだけ動きが変わり、ほかは既定どおりたどる。
// <'ast> はライフタイム（読んでいる木がいつまで生きるか）の名前。
impl<'ast> Visit<'ast> for Checker {
    // { } のまとまりに来たときの処理。まず検査し、そのあと中をたどる。
    fn visit_block(&mut self, node: &'ast Block) {
        self.check_block(node);
        // 既定のたどり方を呼ぶ。これを呼ばないと、中の { } を見ない。
        visit::visit_block(self, node);
    }

    // impl の中のメソッド。テストなら飛ばす。
    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        if is_test(&node.attrs) {
            // return は関数を抜ける。
            return;
        }
        let saved = self.enter(&node.block);
        visit::visit_impl_item_fn(self, node);
        self.locals = saved;
    }

    // ふつうの関数。上と同じ形。
    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        if is_test(&node.attrs) {
            return;
        }
        let saved = self.enter(&node.block);
        visit::visit_item_fn(self, node);
        self.locals = saved;
    }

    // mod の中。#[cfg(test)] のモジュールなら、中を見ない。
    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        if !is_test(&node.attrs) {
            visit::visit_item_mod(self, node);
        }
    }
}

// こちらは let だけを見て、名前を集める。
impl<'ast> Visit<'ast> for LocalFinder {
    fn visit_local(&mut self, node: &'ast Local) {
        // let mut v: Vec<u8> = ...; のように型を書くと、let の左は Pat::Type で包まれる。
        // 包みを外して、中の名前の形（Pat）を取り出す。if は式なので、値を let に入れられる。
        let pat = if let Pat::Type(typed) = &node.pat {
            &*typed.pat
        } else {
            &node.pat
        };
        // let の左が mut の1つの名前で、右（値）があるとき。
        // if let に && で条件を続けて書ける（let chains。edition 2024 で使える）。
        if let (Pat::Ident(ident), Some(init)) = (pat, &node.init)
            && ident.mutability.is_some()
            // 右の値が、この関数の中で新しく作る値のときだけ。
            && is_owned(&init.expr)
        {
            self.names.insert(ident.ident.to_string());
        }
        visit::visit_local(self, node);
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

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "syn::Expr は non_exhaustive で _ が必須。判定に関係する形だけを名前で書く"
)]
// bool は true か false。「新しく作る値」の形かを調べる。参照（&mut ...）や、引数をそのまま受けた変数は、false にして保守的に実行扱いにする。
fn is_owned(expr: &Expr) -> bool {
    match expr {
        // | は「どれかに当てはまれば」。リテラル、関数呼び出し、マクロ、構造体、配列。
        Expr::Lit(_) | Expr::Call(_) | Expr::Macro(_) | Expr::Struct(_) | Expr::Array(_) => true,
        Expr::Tuple(_) | Expr::Repeat(_) | Expr::Cast(_) | Expr::Binary(_) => true,
        Expr::MethodCall(call) => OWNED_METHODS.contains(&call.method.to_string().as_str()),
        // None や i32::MAX のような決まった値（名前が :: で続くもの）。
        // 1つだけの名前（let mut w = out; の out など）は、引数かもしれないので含めない。
        Expr::Path(path) => path.path.segments.len() > 1 || path.path.is_ident("None"),
        Expr::Try(inner) => is_owned(&inner.expr),
        // _ は「それ以外」。
        _ => false,
    }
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
