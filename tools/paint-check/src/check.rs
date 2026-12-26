use crate::effect::stmt_writes;
use std::collections::HashSet;
use std::fmt;
use std::mem;
use syn::parse_file;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Attribute, Block, Expr, ImplItemFn, ItemFn, ItemMod, Local, Pat, Stmt};

const OWNED_METHODS: [&str; 5] = ["clone", "collect", "to_owned", "to_string", "to_vec"];

pub struct Violation {
    pub file: String,
    pub line: usize,
    pub message: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.file, self.line, self.message)
    }
}

struct Checker {
    file: String,
    locals: HashSet<String>,
    violations: Vec<Violation>,
}

struct LocalFinder {
    names: HashSet<String>,
}

impl Checker {
    fn check_block(&mut self, block: &Block) {
        let last = block.stmts.len().saturating_sub(1);
        let mut executed: Option<usize> = None;

        for (index, stmt) in block.stmts.iter().enumerate() {
            let tail = index == last && matches!(stmt, Stmt::Expr(_, None));
            let line = stmt.span().start().line;
            if let Stmt::Local(local) = stmt {
                self.check_local(local, executed);
            } else if !tail && executed.is_none() && stmt_writes(stmt, &self.locals) {
                executed = Some(line);
            }
        }
    }

    fn check_local(&mut self, local: &Local, executed: Option<usize>) {
        let line = local.let_token.span.start().line;
        let message = match (&local.init, executed) {
            (None, _) => "値を入れずに名前だけ作る let があります（`let x = if … { … } else { … };` のように、値を入れて作ってください）".to_string(),
            (Some(_), Some(at)) => format!("実行（{at} 行目）のあとに let があります（let は実行より前にそろえるか、関数を分けてください）"),
            (Some(_), None) => return,
        };

        self.violations.push(Violation {
            file: self.file.clone(),
            line,
            message,
        });
    }

    fn enter(&mut self, block: &Block) -> HashSet<String> {
        let mut finder = LocalFinder {
            names: HashSet::new(),
        };

        finder.visit_block(block);

        mem::replace(&mut self.locals, finder.names)
    }
}

impl<'ast> Visit<'ast> for Checker {
    fn visit_block(&mut self, node: &'ast Block) {
        self.check_block(node);
        visit::visit_block(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        if is_test(&node.attrs) {
            return;
        }
        let saved = self.enter(&node.block);
        visit::visit_impl_item_fn(self, node);
        self.locals = saved;
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        if is_test(&node.attrs) {
            return;
        }
        let saved = self.enter(&node.block);
        visit::visit_item_fn(self, node);
        self.locals = saved;
    }

    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        if !is_test(&node.attrs) {
            visit::visit_item_mod(self, node);
        }
    }
}

impl<'ast> Visit<'ast> for LocalFinder {
    fn visit_local(&mut self, node: &'ast Local) {
        if let (Pat::Ident(ident), Some(init)) = (&node.pat, &node.init)
            && ident.mutability.is_some()
            && is_owned(&init.expr)
        {
            self.names.insert(ident.ident.to_string());
        }
        visit::visit_local(self, node);
    }
}

/// # Errors
/// 構文として読めなかったときに返す。
pub fn check_source(file: &str, source: &str) -> Result<Vec<Violation>, syn::Error> {
    let syntax = parse_file(source)?;
    let mut checker = Checker {
        file: file.to_string(),
        locals: HashSet::new(),
        violations: Vec::new(),
    };

    checker.visit_file(&syntax);

    Ok(checker.violations)
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "syn::Expr は non_exhaustive で _ が必須。判定に関係する形だけを名前で書く"
)]
fn is_owned(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(_) | Expr::Call(_) | Expr::Macro(_) | Expr::Struct(_) | Expr::Array(_) => true,
        Expr::Tuple(_) | Expr::Repeat(_) | Expr::Cast(_) | Expr::Binary(_) => true,
        Expr::MethodCall(call) => OWNED_METHODS.contains(&call.method.to_string().as_str()),
        Expr::Try(inner) => is_owned(&inner.expr),
        Expr::Paren(inner) => is_owned(&inner.expr),
        _ => false,
    }
}

fn is_test(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        let cfg_test = attr.path().is_ident("cfg")
            && attr
                .meta
                .require_list()
                .is_ok_and(|list| list.tokens.to_string() == "test");
        attr.path().is_ident("test") || cfg_test
    })
}
