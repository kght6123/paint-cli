use std::collections::HashSet;
// BinOp は二項演算（+= など）、Macro は マクロの呼び出し。
// BinOp は二項演算（+= など）、Macro は マクロの呼び出し。
// BinOp は二項演算（+= など）、Macro は マクロの呼び出し。
use syn::{BinOp, Block, Expr, Macro, Pat, Stmt};

// 自分で作った Vec や String の中身を変えるだけのメソッド名（空白で区切る）。
// ここに無い名前（write_all など）は、外に書くかもしれないので「実行」と数える。
// 自分で作った Vec や String の中身を変えるだけのメソッド名（空白で区切る）。
// ここに無い名前（write_all など）は、外に書くかもしれないので「実行」と数える。
// 自分で作った Vec や String の中身を変えるだけのメソッド名（空白で区切る）。
// ここに無い名前（write_all など）は、外に書くかもしれないので「実行」と数える。
const LOCAL_MUTATORS: &str = "append clear dedup extend extend_from_slice insert pop push push_back push_front push_str remove resize retain reverse sort sort_by sort_by_key swap_remove truncate";

// 外を変えないマクロ。検証や、止めるだけのもの。println! や write! などは入れない（実行と数える）。
// 外を変えないマクロ。検証や、止めるだけのもの。println! や write! などは入れない（実行と数える）。
// 外を変えないマクロ。検証や、止めるだけのもの。println! や write! などは入れない（実行と数える）。
const PURE_MACROS: &str = "assert assert_eq assert_ne debug_assert debug_assert_eq debug_assert_ne format matches panic todo unimplemented unreachable vec";

#[must_use]
// 文が「関数の外を変える」なら true（＝実行）。locals は、この関数の中で作った変数の名前。
// 文が「関数の外を変える」なら true（＝実行）。locals は、この関数の中で作った変数の名前。
// 文が「関数の外を変える」なら true（＝実行）。locals は、この関数の中で作った変数の名前。
pub fn stmt_writes(stmt: &Stmt, locals: &HashSet<String>) -> bool {
    match stmt {
        Stmt::Expr(expr, _) => expr_writes(expr, locals),
        Stmt::Macro(item) => macro_writes(&item.mac),
        // let と、中に書いた fn などは実行ではない。
        // let と、中に書いた fn などは実行ではない。
        // let と、中に書いた fn などは実行ではない。
        Stmt::Local(local) => {
            let init = local.init.as_ref();
            matches!(local.pat, Pat::Wild(_))
                && init.is_some_and(|init| expr_writes(&init.expr, locals))
        }
        Stmt::Item(_) => false,
    }
}

fn block_writes(block: &Block, locals: &HashSet<String>) -> bool {
    // 中の文が1つでも実行なら、その { } は実行。
    // 中の文が1つでも実行なら、その { } は実行。
    // 中の文が1つでも実行なら、その { } は実行。
    block.stmts.iter().any(|stmt| stmt_writes(stmt, locals))
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "check.rs の is_owned と同じ理由（syn::Expr は non_exhaustive）"
)]
// 式の文が外を変えるか。設計書どおり、ローカルの変数だけを変えると分かるものだけ、宣言に入れる。
// 式の文が外を変えるか。設計書どおり、ローカルの変数だけを変えると分かるものだけ、宣言に入れる。
// 式の文が外を変えるか。設計書どおり、ローカルの変数だけを変えると分かるものだけ、宣言に入れる。
fn expr_writes(expr: &Expr, locals: &HashSet<String>) -> bool {
    match expr {
        // 関数の呼び出しの文は、値を捨てて動かすだけなので実行。
        // 関数の呼び出しの文は、値を捨てて動かすだけなので実行。
        // 関数の呼び出しの文は、値を捨てて動かすだけなので実行。
        Expr::Call(_) | Expr::Await(_) => true,
        // v.push(x) のようなメソッド呼び出し。受け手が自分で作った変数で、名前が上の表にあるときだけ、宣言に入れる。
        // v.push(x) のようなメソッド呼び出し。受け手が自分で作った変数で、名前が上の表にあるときだけ、宣言に入れる。
        // v.push(x) のようなメソッド呼び出し。受け手が自分で作った変数で、名前が上の表にあるときだけ、宣言に入れる。
        Expr::MethodCall(call) => {
            let name = call.method.to_string();
            // { } の最後の式が、その値になる。! で反転して「実行か」を返す。
            // { } の最後の式が、その値になる。! で反転して「実行か」を返す。
            // { } の最後の式が、その値になる。! で反転して「実行か」を返す。
            !(is_local(&call.receiver, locals) && has_word(LOCAL_MUTATORS, &name))
        }
        Expr::Macro(item) => macro_writes(&item.mac),
        // x = 値 は、左がローカルの変数なら宣言。引数や self への代入は実行。
        // x = 値 は、左がローカルの変数なら宣言。引数や self への代入は実行。
        // x = 値 は、左がローカルの変数なら宣言。引数や self への代入は実行。
        Expr::Assign(assign) => !is_local(&assign.left, locals),
        // x += 1 のような複合代入。if の付いた腕は、条件が true のときだけ選ばれる（ガード）。
        // x += 1 のような複合代入。if の付いた腕は、条件が true のときだけ選ばれる（ガード）。
        // x += 1 のような複合代入。if の付いた腕は、条件が true のときだけ選ばれる（ガード）。
        Expr::Binary(binary) if is_compound_assign(&binary.op) => !is_local(&binary.left, locals),
        // foo()?; の ? を外して、中の式を見る。
        // foo()?; の ? を外して、中の式を見る。
        // foo()?; の ? を外して、中の式を見る。
        Expr::Try(inner) => expr_writes(&inner.expr, locals),
        // { } の中は、1文ずつ見て、1つでも実行なら実行。
        // { } の中は、1文ずつ見て、1つでも実行なら実行。
        // { } の中は、1文ずつ見て、1つでも実行なら実行。
        Expr::Block(inner) => block_writes(&inner.block, locals),
        // 繰り返しも、本体の中を見る。
        // 繰り返しも、本体の中を見る。
        // 繰り返しも、本体の中を見る。
        Expr::ForLoop(inner) => block_writes(&inner.body, locals),
        Expr::While(inner) => block_writes(&inner.body, locals),
        Expr::Loop(inner) => block_writes(&inner.body, locals),
        // if は then と else の両方を見る。else_branch は Option で、(else, 式) の組。
        // if は then と else の両方を見る。else_branch は Option で、(else, 式) の組。
        // if は then と else の両方を見る。else_branch は Option で、(else, 式) の組。
        Expr::If(inner) => {
            // as_ref() は、Option の中身を借りた形にする。
            // as_ref() は、Option の中身を借りた形にする。
            // as_ref() は、Option の中身を借りた形にする。
            let other = inner.else_branch.as_ref();
            block_writes(&inner.then_branch, locals)
                // || は「または」。(_, other) は組を分けて、2つ目だけ使う。
                // || は「または」。(_, other) は組を分けて、2つ目だけ使う。
                // || は「または」。(_, other) は組を分けて、2つ目だけ使う。
                || other.is_some_and(|(_, other)| expr_writes(other, locals))
        }
        // match は、どれかの腕が実行なら実行。
        // match は、どれかの腕が実行なら実行。
        // match は、どれかの腕が実行なら実行。
        Expr::Match(inner) => inner.arms.iter().any(|arm| expr_writes(&arm.body, locals)),
        // return や break、ただの値などは、外を変えない。
        // return や break、ただの値などは、外を変えない。
        // return や break、ただの値などは、外を変えない。
        _ => false,
    }
}

// words は空白で区切った名前の表。split_whitespace で分けて、1つでも name と同じかを調べる。
// words は空白で区切った名前の表。split_whitespace で分けて、1つでも name と同じかを調べる。
// words は空白で区切った名前の表。split_whitespace で分けて、1つでも name と同じかを調べる。
fn has_word(words: &str, name: &str) -> bool {
    words.split_whitespace().any(|word| word == name)
}

// += -= *= /= %= ^= &= |= <<= >>= のどれか。
// += -= *= /= %= ^= &= |= <<= >>= のどれか。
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
// 式の根元の名前（a.b[0] なら a）が、自分で作った変数か。
// 式の根元の名前（a.b[0] なら a）が、自分で作った変数か。
fn is_local(expr: &Expr, locals: &HashSet<String>) -> bool {
    root_ident(expr).is_some_and(|root| locals.contains(&root))
}

// マクロの文。名前（最後の部分）が PURE_MACROS に無ければ実行。
// マクロの文。名前（最後の部分）が PURE_MACROS に無ければ実行。
// マクロの文。名前（最後の部分）が PURE_MACROS に無ければ実行。
fn macro_writes(mac: &Macro) -> bool {
    // std::println のように :: が付くことがあるので、最後の部分だけ使う。map は、値があれば関数を当てる。
    // std::println のように :: が付くことがあるので、最後の部分だけ使う。map は、値があれば関数を当てる。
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
    reason = "check.rs の is_owned と同じ理由（syn::Expr は non_exhaustive）"
)]
// a.b[0] の a を取り出す。根元が1つの名前でなければ None（保守的に、ローカルと認めない）。
// a.b[0] の a を取り出す。根元が1つの名前でなければ None（保守的に、ローカルと認めない）。
// a.b[0] の a を取り出す。根元が1つの名前でなければ None（保守的に、ローカルと認めない）。
fn root_ident(expr: &Expr) -> Option<String> {
    match expr {
        // get_ident は、:: の無い1つの名前なら Some。ToString::to_string は、to_string を関数として渡している。
        // get_ident は、:: の無い1つの名前なら Some。ToString::to_string は、to_string を関数として渡している。
        // get_ident は、:: の無い1つの名前なら Some。ToString::to_string は、to_string を関数として渡している。
        Expr::Path(path) => path.path.get_ident().map(ToString::to_string),
        Expr::Field(field) => root_ident(&field.base),
        Expr::Index(index) => root_ident(&index.expr),
        _ => None,
    }
}
