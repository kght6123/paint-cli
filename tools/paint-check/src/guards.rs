use crate::check::Violation;
use crate::names::is_test_fn;
use proc_macro2::{TokenStream, TokenTree};
use syn::visit::{self, Visit};
use syn::{
    Attribute, Block, ExprUnsafe, ImplItemFn, ItemFn, ItemImpl, ItemTrait, LitStr, Macro,
    Signature, TraitItemFn, parse_file,
};

struct GuardChecker {
    file: String,
    violations: Vec<Violation>,
}

impl GuardChecker {
    fn report(&mut self, line: usize, message: String) {
        self.violations.push(Violation {
            file: self.file.clone(),
            line,
            message,
        });
    }

    fn check_empty_test(&mut self, attrs: &[Attribute], sig: &Signature, body: &Block) {
        if is_test_fn(attrs) && body.stmts.is_empty() {
            self.report(
                sig.ident.span().start().line,
                "テストの本体が空です。何も確かめていません（assert! などで結果を確かめてください）"
                    .to_string(),
            );
        }
    }
}

impl<'ast> Visit<'ast> for GuardChecker {
    fn visit_attribute(&mut self, node: &'ast Attribute) {
        let line = node.pound_token.span.start().line;
        let path = node.path();

        if path.is_ident("allow") {
            self.report(line, "#[allow] は使えません（コードを直すか、理由つきの #[expect(..., reason = \"...\")] にしてください）".to_string());
        } else if path.is_ident("ignore") {
            self.report(line, "#[ignore] は使えません（テストを飛ばさず、通るように直すか、いらなければ消してください）".to_string());
        } else if path.is_ident("expect") && !has_reason(node) {
            self.report(line, "#[expect] に reason がありません（#[expect(..., reason = \"理由\")] の形にしてください）".to_string());
        } else if path.is_ident("cfg_attr") && mentions_guarded(node) {
            self.report(line, "cfg_attr の中に allow か ignore があります（その場で黙らせず、コードを直してください）".to_string());
        }
        visit::visit_attribute(self, node);
    }

    fn visit_macro(&mut self, node: &'ast Macro) {
        if let Some(last) = node.path.segments.last() {
            let name = last.ident.to_string();
            if matches!(name.as_str(), "todo" | "dbg" | "unimplemented") {
                let line = last.ident.span().start().line;
                self.report(line, format!("{name}! は残せません（書きかけや消し忘れです。本物の処理に直すか、消してください）"));
            }
        }
        visit::visit_macro(self, node);
    }

    fn visit_expr_unsafe(&mut self, node: &'ast ExprUnsafe) {
        let line = node.unsafe_token.span.start().line;
        self.report(
            line,
            "unsafe ブロックは使えません（安全な書き方に直してください）".to_string(),
        );
        visit::visit_expr_unsafe(self, node);
    }

    fn visit_signature(&mut self, node: &'ast Signature) {
        if let Some(token) = node.unsafety {
            let line = token.span.start().line;
            self.report(
                line,
                "unsafe fn は使えません（安全な書き方に直してください）".to_string(),
            );
        }
        visit::visit_signature(self, node);
    }

    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        if let Some(token) = node.unsafety {
            self.report(
                token.span.start().line,
                "unsafe impl は使えません".to_string(),
            );
        }
        visit::visit_item_impl(self, node);
    }

    fn visit_item_trait(&mut self, node: &'ast ItemTrait) {
        if let Some(token) = node.unsafety {
            self.report(
                token.span.start().line,
                "unsafe trait は使えません".to_string(),
            );
        }
        visit::visit_item_trait(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.check_empty_test(&node.attrs, &node.sig, &node.block);
        visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.check_empty_test(&node.attrs, &node.sig, &node.block);
        visit::visit_impl_item_fn(self, node);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        if let Some(body) = &node.default {
            self.check_empty_test(&node.attrs, &node.sig, body);
        }
        visit::visit_trait_item_fn(self, node);
    }
}

/// # Errors
/// 構文として読めなかったときに返す。
pub fn check_guards(file: &str, source: &str) -> Result<Vec<Violation>, syn::Error> {
    let syntax = parse_file(source)?;
    let mut checker = GuardChecker {
        file: file.to_string(),
        violations: Vec::new(),
    };

    checker.visit_file(&syntax);

    Ok(checker.violations)
}

fn has_reason(attr: &Attribute) -> bool {
    let mut found = false;
    let parsed = attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("reason") {
            let reason: LitStr = meta.value()?.parse()?;
            found = !reason.value().trim().is_empty();
        }
        Ok(())
    });

    parsed.is_ok() && found
}

fn mentions_guarded(attr: &Attribute) -> bool {
    attr.meta
        .require_list()
        .is_ok_and(|list| has_guarded(list.tokens.clone()))
}

fn has_guarded(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|tree| match tree {
        TokenTree::Ident(ident) => ident == "allow" || ident == "ignore",
        TokenTree::Group(group) => has_guarded(group.stream()),
        TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    })
}
