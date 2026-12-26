use std::collections::HashSet;
use syn::{BinOp, Block, Expr, Macro, Stmt};

const LOCAL_MUTATORS: &str = "append clear dedup extend extend_from_slice insert pop push push_back push_front push_str remove resize retain reverse sort sort_by sort_by_key swap_remove truncate";

const PURE_MACROS: &str = "assert assert_eq assert_ne debug_assert debug_assert_eq debug_assert_ne format matches panic todo unimplemented unreachable vec";

#[must_use]
pub fn stmt_writes(stmt: &Stmt, locals: &HashSet<String>) -> bool {
    match stmt {
        Stmt::Expr(expr, _) => expr_writes(expr, locals),
        Stmt::Macro(item) => macro_writes(&item.mac),
        Stmt::Local(_) | Stmt::Item(_) => false,
    }
}

fn block_writes(block: &Block, locals: &HashSet<String>) -> bool {
    block.stmts.iter().any(|stmt| stmt_writes(stmt, locals))
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "syn::Expr は non_exhaustive で _ が必須。判定に関係する形だけを名前で書く"
)]
fn expr_writes(expr: &Expr, locals: &HashSet<String>) -> bool {
    match expr {
        Expr::Call(_) | Expr::Await(_) => true,
        Expr::MethodCall(call) => {
            let name = call.method.to_string();
            !(is_local(&call.receiver, locals) && has_word(LOCAL_MUTATORS, &name))
        }
        Expr::Macro(item) => macro_writes(&item.mac),
        Expr::Assign(assign) => !is_local(&assign.left, locals),
        Expr::Binary(binary) if is_compound_assign(&binary.op) => !is_local(&binary.left, locals),
        Expr::Try(inner) => expr_writes(&inner.expr, locals),
        Expr::Paren(inner) => expr_writes(&inner.expr, locals),
        Expr::Block(inner) => block_writes(&inner.block, locals),
        Expr::Unsafe(inner) => block_writes(&inner.block, locals),
        Expr::ForLoop(inner) => block_writes(&inner.body, locals),
        Expr::While(inner) => block_writes(&inner.body, locals),
        Expr::Loop(inner) => block_writes(&inner.body, locals),
        Expr::If(inner) => {
            let other = inner.else_branch.as_ref();
            block_writes(&inner.then_branch, locals)
                || other.is_some_and(|(_, other)| expr_writes(other, locals))
        }
        Expr::Match(inner) => inner.arms.iter().any(|arm| expr_writes(&arm.body, locals)),
        _ => false,
    }
}

fn has_word(words: &str, name: &str) -> bool {
    words.split_whitespace().any(|word| word == name)
}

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

fn is_local(expr: &Expr, locals: &HashSet<String>) -> bool {
    root_ident(expr).is_some_and(|root| locals.contains(&root))
}

fn macro_writes(mac: &Macro) -> bool {
    let name = mac
        .path
        .segments
        .last()
        .map(|segment| segment.ident.to_string());

    !name.is_some_and(|name| has_word(PURE_MACROS, &name))
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "syn::Expr は non_exhaustive で _ が必須。判定に関係する形だけを名前で書く"
)]
fn root_ident(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Path(path) => path.path.get_ident().map(ToString::to_string),
        Expr::Field(field) => root_ident(&field.base),
        Expr::Index(index) => root_ident(&index.expr),
        Expr::Paren(inner) => root_ident(&inner.expr),
        _ => None,
    }
}
