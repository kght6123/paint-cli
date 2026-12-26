use std::collections::HashSet;
// BinOp は二項演算（+= など）、Macro は マクロの呼び出し。
// self は syn::visit そのもの、Visit は「木を順にたどる」トレイト（check.rs で説明済み）。
use syn::visit::{self, Visit};
use syn::{BinOp, Block, Expr, Local, Macro, Pat, PatIdent, Stmt, UnOp};

// 自分で作った Vec や String の中身を変えるだけのメソッド名（空白で区切る）。
// ここに無い名前（write_all など）は、外に書くかもしれないので「実行」と数える。
const LOCAL_MUTATORS: &str = "append clear dedup extend extend_from_slice insert pop push push_back push_front push_str remove resize retain reverse sort sort_by sort_by_key swap_remove truncate";

// let mut x = a.clone() のように、新しい値を作るメソッド。x を変えても、もとの a は変わらない。
const OWNED_METHODS: &str = "clone collect to_owned to_string to_vec";

// 外を変えないマクロ。検証や、止めるだけのもの。println! や write! などは入れない（実行と数える）。
const PURE_MACROS: &str = "assert assert_eq assert_ne debug_assert debug_assert_eq debug_assert_ne format matches panic todo unimplemented unreachable vec";

// let の左側が作る名前を集める。(mut a, b) のような組や、Some(x) の中の名前もすべて拾う。
// derive(Default) は、既定の値（空の Vec）で Bound::default() と作れるようにする。
#[derive(Default)]
struct Bound {
    names: Vec<String>,
}

// 名前（Pat::Ident）に来るたびに、その名前を足す。そのあと既定どおり、中もたどる。
impl<'ast> Visit<'ast> for Bound {
    fn visit_pat_ident(&mut self, node: &'ast PatIdent) {
        self.names.push(node.ident.to_string());
        visit::visit_pat_ident(self, node);
    }
}

// 文が「関数の外を変える」なら true（＝実行）。locals は、この関数の中で作った変数の名前。
#[must_use]
pub fn stmt_writes(stmt: &Stmt, locals: &HashSet<String>) -> bool {
    match stmt {
        Stmt::Expr(expr, _) => expr_writes(expr, locals),
        Stmt::Macro(item) => macro_writes(&item.mac),
        // let _ = 式; は、値を捨てて動かすだけの文なので、式の文と同じに数える。
        // let x = ...; のように名前に入れる let は、実行ではない（matches! が false になる）。
        Stmt::Local(local) => {
            let init = local.init.as_ref();
            matches!(without_type(&local.pat), Pat::Wild(_))
                && init.is_some_and(|init| expr_writes(&init.expr, locals))
        }
        // 中に書いた fn などは実行ではない。
        Stmt::Item(_) => false,
    }
}

// let の文のあとの locals を作る。まず、この let が作る名前を全部外す（同じ名前の作り直しで、前の判定を引き継がない）。
// そのあと、let mut 名前 = 自分の値; のときだけ、その名前を足す。型付き（let mut v: Vec<u8> = …）も同じ。
// if let に && で条件を続けて書ける（let chains。edition 2024 で使える）。
pub fn declare(locals: &mut HashSet<String>, local: &Local) {
    let mut bound = Bound::default();
    bound.visit_pat(&local.pat);
    for name in &bound.names {
        locals.remove(name);
    }
    if let (Pat::Ident(ident), Some(init)) = (without_type(&local.pat), &local.init)
        && ident.mutability.is_some()
        && is_owned(&init.expr)
    {
        locals.insert(ident.ident.to_string());
    }
}

// { } の中を上から見る。scope は { } の中の locals で、中の let が足した名前は { } を出たら捨てる。
fn block_writes(block: &Block, locals: &HashSet<String>) -> bool {
    let mut scope = locals.clone();
    let mut writes = false;

    // 中の文が1つでも実行なら、その { } は実行。
    for stmt in &block.stmts {
        writes |= stmt_writes(stmt, &scope);
        if let Stmt::Local(local) = stmt {
            declare(&mut scope, local);
        }
    }

    writes
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "syn::Expr は non_exhaustive で _ が必須。判定に関係する形だけを名前で書く"
)]
// 式の文が外を変えるか。設計書どおり、ローカルの変数だけを変えると分かるものだけ、宣言に入れる。
fn expr_writes(expr: &Expr, locals: &HashSet<String>) -> bool {
    match expr {
        // 関数の呼び出しの文は、値を捨てて動かすだけなので実行。
        Expr::Call(_) | Expr::Await(_) => true,
        // v.push(x) のようなメソッド呼び出し。受け手が自分で作った変数で、名前が上の表にあるときだけ、宣言に入れる。
        Expr::MethodCall(call) => {
            let name = call.method.to_string();
            // { } の最後の式が、その値になる。! で反転して「実行か」を返す。
            !(is_local(&call.receiver, locals) && has_word(LOCAL_MUTATORS, &name))
        }
        Expr::Macro(item) => macro_writes(&item.mac),
        // x = 値 は、左がローカルの変数なら宣言。引数や self への代入は実行。
        Expr::Assign(assign) => !is_local(&assign.left, locals),
        // x += 1 のような複合代入。if の付いた腕は、条件が true のときだけ選ばれる（ガード）。
        Expr::Binary(binary) if is_compound_assign(&binary.op) => !is_local(&binary.left, locals),
        // foo()?; の ? を外して、中の式を見る。
        Expr::Try(inner) => expr_writes(&inner.expr, locals),
        // { } の中は、1文ずつ見て、1つでも実行なら実行。
        Expr::Block(inner) => block_writes(&inner.block, locals),
        // 繰り返しも、本体の中を見る。
        Expr::ForLoop(inner) => block_writes(&inner.body, locals),
        Expr::While(inner) => block_writes(&inner.body, locals),
        Expr::Loop(inner) => block_writes(&inner.body, locals),
        // if は then と else の両方を見る。else_branch は Option で、(else, 式) の組。
        Expr::If(inner) => {
            // as_ref() は、Option の中身を借りた形にする。
            let other = inner.else_branch.as_ref();
            block_writes(&inner.then_branch, locals)
                // || は「または」。(_, other) は組を分けて、2つ目だけ使う。
                || other.is_some_and(|(_, other)| expr_writes(other, locals))
        }
        // match は、どれかの腕が実行なら実行。
        Expr::Match(inner) => inner.arms.iter().any(|arm| expr_writes(&arm.body, locals)),
        // return や break、ただの値などは、外を変えない。
        _ => false,
    }
}

// words は空白で区切った名前の表。split_whitespace で分けて、1つでも name と同じかを調べる。
fn has_word(words: &str, name: &str) -> bool {
    words.split_whitespace().any(|word| word == name)
}

// += -= *= /= %= ^= &= |= <<= >>= のどれか。
fn is_compound_assign(op: &BinOp) -> bool {
    matches!(
        op,
        BinOp::AddAssign(_)
            | BinOp::SubAssign(_)
            | BinOp::MulAssign(_)
            | BinOp::DivAssign(_)
            | BinOp::RemAssign(_)
            | BinOp::BitXorAssign(_)
            | BinOp::BitAndAssign(_)
            | BinOp::BitOrAssign(_)
            | BinOp::ShlAssign(_)
            | BinOp::ShrAssign(_)
    )
}

// 式の根元の名前（a.b[0] なら a）が、自分で作った変数か。
fn is_local(expr: &Expr, locals: &HashSet<String>) -> bool {
    root_ident(expr).is_some_and(|root| locals.contains(&root))
}

// マクロの文。名前（最後の部分）が PURE_MACROS に無ければ実行。
fn macro_writes(mac: &Macro) -> bool {
    // std::println のように :: が付くことがあるので、最後の部分だけ使う。map は、値があれば関数を当てる。
    let name = mac
        .path
        .segments
        .last()
        .map(|segment| segment.ident.to_string());

    !name.is_some_and(|name| has_word(PURE_MACROS, &name))
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "expr_writes と同じ理由（syn::Expr は non_exhaustive）"
)]
// a.b[0] の a を取り出す。根元が1つの名前でなければ None（保守的に、ローカルと認めない）。
fn root_ident(expr: &Expr) -> Option<String> {
    match expr {
        // get_ident は、:: の無い1つの名前なら Some。ToString::to_string は、to_string を関数として渡している。
        Expr::Path(path) => path.path.get_ident().map(ToString::to_string),
        Expr::Field(field) => root_ident(&field.base),
        Expr::Index(index) => root_ident(&index.expr),
        _ => None,
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "expr_writes と同じ理由（syn::Expr は non_exhaustive）"
)]
// 右辺が、この関数の中で新しく作る値の形か。参照（&mut ...）や、引数をそのまま受けた変数、* で外した値は false にして、保守的に実行扱いにする。
// - と ! は新しい値を作る。かっこと ? は、中の式で決める。
fn is_owned(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(_) | Expr::Call(_) | Expr::Macro(_) | Expr::Struct(_) | Expr::Array(_) => true,
        Expr::Tuple(_) | Expr::Repeat(_) | Expr::Cast(_) | Expr::Binary(_) => true,
        Expr::MethodCall(call) => has_word(OWNED_METHODS, &call.method.to_string()),
        Expr::Path(path) => path.path.segments.len() > 1 || path.path.is_ident("None"),
        Expr::Unary(unary) => matches!(unary.op, UnOp::Neg(_) | UnOp::Not(_)),
        Expr::Paren(inner) => is_owned(&inner.expr),
        Expr::Try(inner) => is_owned(&inner.expr),
        _ => false,
    }
}

// let mut v: Vec<u8> = …; のように型を書くと、let の左は Pat::Type で包まれる。包みを外して中の形を返す。
fn without_type(pat: &Pat) -> &Pat {
    if let Pat::Type(typed) = pat {
        &typed.pat
    } else {
        pat
    }
}
