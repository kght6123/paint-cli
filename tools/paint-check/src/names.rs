use crate::check::Violation;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Attribute, ImplItemFn, ItemFn, Meta, Signature, Token, TraitItemFn, parse_file};

// テスト名の検査の途中の状態。check.rs の Checker と同じ作り。
struct NameChecker {
    file: String,
    violations: Vec<Violation>,
}

// Visit と 'ast の説明は check.rs。ここでは、関数だけを見る。
impl<'ast> Visit<'ast> for NameChecker {
    // ふつうの関数。mod の中の関数も、tests/ の関数も、ここに来る。
    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.check(&node.attrs, &node.sig);
        // 関数の中にある関数も見るために、続きをたどる。
        visit::visit_item_fn(self, node);
    }

    // impl の中のメソッド。
    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.check(&node.attrs, &node.sig);
        visit::visit_impl_item_fn(self, node);
    }

    // トレイトの中のメソッド。
    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        self.check(&node.attrs, &node.sig);
        visit::visit_trait_item_fn(self, node);
    }
}

impl NameChecker {
    // 属性と宣言（sig）を受け取り、テストなのに名前に日本語が無ければ違反に足す。
    fn check(&mut self, attrs: &[Attribute], sig: &Signature) {
        // sig は関数の宣言の部分（名前・引数・戻り値）。ident はその名前。日本語の名前も、そのまま文字になる。
        let name = sig.ident.to_string();
        let line = sig.ident.span().start().line;
        // chars() は文字を1つずつ出す。any(is_japanese) は、1文字でも日本語なら true。関数をそのまま渡している。
        // #[test] の関数だけを見る（補助関数は見ない）。
        if is_test_fn(attrs) && !name.chars().any(is_japanese) {
            self.violations.push(Violation {
                file: self.file.clone(),
                line,
                message: format!(
                    "テストの名前に日本語がありません（`fn 範囲の外の画素は変わらない()` のように、確かめることを日本語で書いてください。いまの名前: {name}）"
                ),
            });
        }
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

// char は1文字の型。範囲は '\u{3041}'..='\u{3096}' のように「ここからここまで」。'\u{...}' は文字を番号で書く書き方。
// ひらがな 3041-3096 と繰り返し記号 309D-309E、カタカナ 30A1-30FA と 31F0-31FF、漢字 3400-4DBF と 4E00-9FFF と 々（3005）。
// 長音符 ー（30FC）と中黒 ・（30FB）は、それだけでは日本語と数えない。
fn is_japanese(c: char) -> bool {
    matches!(
        c,
        '\u{3005}'
            | '\u{3041}'..='\u{3096}'
            | '\u{309d}'..='\u{309e}'
            | '\u{30a1}'..='\u{30fa}'
            | '\u{31f0}'..='\u{31ff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
    )
}

// 属性のパスの最後の名前が test で終わるか、rstest か test_case ならテスト関数。
// #[test]・#[tokio::test]・#[tokio_test]・#[rstest]・#[test_case(..)] が当てはまる。last() は並びの最後の1つ。
fn is_test_fn(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| is_test_meta(&attr.meta))
}

fn is_test_meta(meta: &Meta) -> bool {
    let path = meta.path();

    if path.is_ident("cfg_attr") {
        let parsed = meta
            .require_list()
            .and_then(|list| list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated));

        return parsed.is_ok_and(|inner| inner.iter().skip(1).any(is_test_meta));
    }

    path.segments.last().is_some_and(|segment| {
        let name = segment.ident.to_string();
        name.ends_with("test") || name == "test_case"
    })
}
