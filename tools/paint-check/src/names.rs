use crate::check::Violation;
use syn::visit::{self, Visit};
use syn::{Attribute, ItemFn, parse_file};

struct NameChecker {
    file: String,
    violations: Vec<Violation>,
}

impl<'ast> Visit<'ast> for NameChecker {
    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        let name = node.sig.ident.to_string();
        let line = node.sig.ident.span().start().line;
        if is_test_fn(&node.attrs) && !name.chars().any(is_japanese) {
            self.violations.push(Violation {
                file: self.file.clone(),
                line,
                message: format!(
                    "テストの名前に日本語がありません（`fn 範囲の外の画素は変わらない()` のように、確かめることを日本語で書いてください。いまの名前: {name}）"
                ),
            });
        }
        visit::visit_item_fn(self, node);
    }
}

/// # Errors
/// 構文として読めなかったときに返す。
pub fn check_names(file: &str, source: &str) -> Result<Vec<Violation>, syn::Error> {
    let syntax = parse_file(source)?;
    let mut checker = NameChecker {
        file: file.to_string(),
        violations: Vec::new(),
    };

    checker.visit_file(&syntax);

    Ok(checker.violations)
}

fn is_japanese(c: char) -> bool {
    matches!(
        c,
        '\u{3041}'..='\u{3096}'
            | '\u{30a1}'..='\u{30fa}'
            | '\u{31f0}'..='\u{31ff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
    )
}

fn is_test_fn(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        let last = attr.path().segments.last();
        last.is_some_and(|segment| segment.ident == "test")
    })
}
