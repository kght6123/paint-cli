use crate::check::Violation;
use crate::names::is_test_fn;
// TokenStream は属性の ( ) の中身の字句の並び、TokenTree はその1つ（名前・記号・文字・{ ( ) } のまとまり）。
use proc_macro2::{TokenStream, TokenTree};
use syn::visit::{self, Visit};
// この検査が見る syn の型。Attribute は #[...]、Macro は todo!() などの呼び出し、Signature は fn の宣言、LitStr は "..." の文字列。
use syn::{
    Attribute, Block, ExprUnsafe, ImplItemFn, ItemFn, ItemImpl, ItemTrait, LitStr, Macro,
    Signature, TraitItemFn, parse_file,
};

// 抜け道の検査の途中の状態。check.rs の Checker と同じ作り。
struct GuardChecker {
    file: String,
    violations: Vec<Violation>,
}

// GuardChecker にメソッドを足す。
impl GuardChecker {
    // 違反を1件足す。どの検査も、ここを通して同じ形（ファイル:行: 説明）で出す。
    fn report(&mut self, line: usize, message: String) {
        self.violations.push(Violation {
            file: self.file.clone(),
            line,
            message,
        });
    }

    // #[test] の関数なのに、本体に文が1つも無ければ違反。コメントだけの本体も、木には何も出ないので空。
    // body.stmts は { } の中の文の並び。is_empty() は、並びが空なら true。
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

// Visit と 'ast の説明は check.rs。ここでは、属性・マクロ・unsafe・関数だけを見る。
impl<'ast> Visit<'ast> for GuardChecker {
    // #[...] と #![...] の1つ1つに来る。node.path() は属性の名前（allow、ignore など）。
    fn visit_attribute(&mut self, node: &'ast Attribute) {
        // pound_token は属性の先頭の # の記号。その行を違反の行にする。
        let line = node.pound_token.span.start().line;
        let path = node.path();

        // is_ident("名前") は、パスが :: の無い1つの名前で、その名前と同じか。文字の検索ではなく、木の名前で比べている。
        // else if で続けるので、1つの属性につき、違反は多くて1件。
        if path.is_ident("allow") {
            self.report(line, "#[allow] は使えません（コードを直すか、理由つきの #[expect(..., reason = \"...\")] にしてください）".to_string());
        } else if path.is_ident("ignore") {
            self.report(line, "#[ignore] は使えません（テストを飛ばさず、通るように直すか、いらなければ消してください）".to_string());
        // expect は、理由（reason = "..."）があれば許す。無ければ違反。
        } else if path.is_ident("expect") && !has_reason(node) {
            self.report(line, "#[expect] に reason がありません（#[expect(..., reason = \"理由\")] の形にしてください）".to_string());
        // #[cfg_attr(条件, 属性)] は、条件が合うときだけ属性が付く。その中の allow と ignore も見逃さない。
        } else if path.is_ident("cfg_attr") && mentions_guarded(node) {
            self.report(line, "cfg_attr の中に allow か ignore があります（その場で黙らせず、コードを直してください）".to_string());
        }
        visit::visit_attribute(self, node);
    }

    // todo!() や dbg!(x) などのマクロの呼び出しに来る。式の中でも、文でも、項目としてでも来る。
    fn visit_macro(&mut self, node: &'ast Macro) {
        // segments は a::b::c の各部分。last() は最後の1つ（std::todo! でも todo が取れる）。
        if let Some(last) = node.path.segments.last() {
            let name = last.ident.to_string();
            // as_str() は String を &str で借りる。| は「どれか」。
            if matches!(name.as_str(), "todo" | "dbg" | "unimplemented") {
                let line = last.ident.span().start().line;
                self.report(line, format!("{name}! は残せません（書きかけや消し忘れです。本物の処理に直すか、消してください）"));
            }
        }
        visit::visit_macro(self, node);
    }

    // unsafe { ... } のブロックに来る。
    fn visit_expr_unsafe(&mut self, node: &'ast ExprUnsafe) {
        let line = node.unsafe_token.span.start().line;
        self.report(
            line,
            "unsafe ブロックは使えません（安全な書き方に直してください）".to_string(),
        );
        visit::visit_expr_unsafe(self, node);
    }

    // fn の宣言に来る。ふつうの fn・impl の中・trait の中、どれも同じ宣言の形なので、ここ1つで見られる。
    // unsafety は Option（unsafe が付いていれば Some）。if let は、Some のときだけ中を動かす。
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

    // unsafe impl に来る。
    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        if let Some(token) = node.unsafety {
            self.report(
                token.span.start().line,
                "unsafe impl は使えません".to_string(),
            );
        }
        visit::visit_item_impl(self, node);
    }

    // unsafe trait に来る。
    fn visit_item_trait(&mut self, node: &'ast ItemTrait) {
        if let Some(token) = node.unsafety {
            self.report(
                token.span.start().line,
                "unsafe trait は使えません".to_string(),
            );
        }
        visit::visit_item_trait(self, node);
    }

    // ふつうの fn。#[test] の本体が空なら違反。そのあと既定どおり中をたどる。
    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.check_empty_test(&node.attrs, &node.sig, &node.block);
        visit::visit_item_fn(self, node);
    }

    // impl の中のメソッド。上と同じ。
    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.check_empty_test(&node.attrs, &node.sig, &node.block);
        visit::visit_impl_item_fn(self, node);
    }

    // trait の中のメソッド。本体（default）があるものだけ見る。
    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        if let Some(body) = &node.default {
            self.check_empty_test(&node.attrs, &node.sig, body);
        }
        visit::visit_trait_item_fn(self, node);
    }
}

// 文字（ソース）を読んで、抜け道の違反を返す。check.rs の check_source と同じ形。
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

// #[expect(..., reason = "理由")] の reason が、空でない文字列として付いているか。
// parse_nested_meta は、( ) の中を「名前」か「名前 = 値」に分けて、1つずつ closure（|meta| { ... }）に渡す。
// closure は、その場で書く名前の無い関数。外の found を書き換えられる。
fn has_reason(attr: &Attribute) -> bool {
    // found は、reason が見つかったかを覚える。let mut は、あとで書き換えられる変数。
    let mut found = false;
    let parsed = attr.parse_nested_meta(|meta| {
        // meta.value()? は = の右側を取り出す。.parse()? は、それを LitStr（文字列）として読む。? は、できなければ Err を返す。
        if meta.path.is_ident("reason") {
            let reason: LitStr = meta.value()?.parse()?;
            found = !reason.value().trim().is_empty();
        }
        Ok(())
    });

    // 読めなかった（理由が文字列でないなど）ときも、理由なしとして扱う。
    parsed.is_ok() && found
}

// cfg_attr( ... ) の中に、allow か ignore があるか。require_list() は、属性が name(...) の形ならその中身を返す。
// is_ok_and(条件) は、Ok で、かつ中身が条件を満たすか。
fn mentions_guarded(attr: &Attribute) -> bool {
    attr.meta
        .require_list()
        .is_ok_and(|list| has_guarded(list.tokens.clone()))
}

// 字句の並びを順に見て、allow か ignore の名前があれば true。( ) などで包まれた中（Group）は、自分を呼んでたどる（再帰）。
// match は enum の形ごとに分ける。Ident は名前、Group は ( ) で包んだ中身、Punct は記号、Literal は 1 や "a" など。
fn has_guarded(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|tree| match tree {
        TokenTree::Ident(ident) => ident == "allow" || ident == "ignore",
        TokenTree::Group(group) => has_guarded(group.stream()),
        TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    })
}
