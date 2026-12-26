use crate::check::Violation;
use crate::names::is_test_fn;
// TokenStream は属性の ( ) の中身の字句の並び、TokenTree はその1つ（名前・記号・文字・{ ( ) } のまとまり）。
// Delimiter は、まとまりの囲み（( ) か [ ] か { }）の種類。
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::visit::{self, Visit};
// この検査が見る syn の型。Attribute は #[...]、Macro は todo!() などの呼び出し、Signature は fn の宣言、LitStr は "..." の文字列。
// Punctuated は、, などで区切った並び。cfg_attr( ) の中を、, で分けて読むのに使う。
use syn::punctuated::Punctuated;
use syn::{
    Attribute, Block, ExprUnsafe, Ident, ImplItemFn, ItemFn, ItemImpl, ItemTrait, LitStr, Macro,
    Meta, Signature, Token, TraitItemFn, UseName, UseRename, parse_file, parse2,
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

    // 属性の中身（Meta）を見る。Meta は、名前だけ（ignore）、名前(...)（allow(..)）、名前 = 値 の3つの形のどれか。
    // cfg_attr の中の属性にも、同じ検査を使う（cfg_attr から自分を呼ぶ）。
    // is_ident("名前") は、パスが :: の無い1つの名前で、その名前と同じか。文字の検索ではなく、木の名前で比べている。
    // else if で続けるので、1つの属性につき、違反は多くて1件。
    fn check_meta(&mut self, line: usize, meta: &Meta) {
        let path = meta.path();

        if path.is_ident("allow") {
            self.report(line, "#[allow] は使えません（コードを直すか、理由つきの #[expect(..., reason = \"...\")] にしてください）".to_string());
        } else if path.is_ident("ignore") {
            self.report(line, "#[ignore] は使えません（テストを飛ばさず、通るように直すか、いらなければ消してください）".to_string());
        // expect は、理由（reason = "..."）があれば許す。無ければ違反。
        } else if path.is_ident("expect") && !has_reason(meta) {
            self.report(line, "#[expect] に reason がありません（#[expect(..., reason = \"理由\")] の形にしてください）".to_string());
        // #[cfg_attr(条件, 属性)] は、条件が合うときだけ属性が付く。その中の allow・ignore・理由のない expect も見逃さない。
        } else if path.is_ident("cfg_attr") {
            self.check_cfg_attr(line, meta);
        }
    }

    // cfg_attr( ) の中を、, で区切った Meta の並びとして読む。最初は条件なので skip(1) で飛ばし、残りの属性を check_meta で見る。
    // let Ok(..) = ... else { return } は、Ok でなければ関数を抜ける。読めなかったときは、判断できないので何も言わない。
    fn check_cfg_attr(&mut self, line: usize, meta: &Meta) {
        let Ok(list) = meta.require_list() else {
            return;
        };
        let parsed = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated);

        if let Ok(inner) = parsed {
            for item in inner.iter().skip(1) {
                self.check_meta(line, item);
            }
        }
    }

    // マクロの名前が todo・dbg・unimplemented なら違反。| は「どれか」。as_str() は String を &str で借りる。
    fn check_name(&mut self, ident: &Ident, line: usize) {
        let name = ident.to_string();

        if matches!(name.as_str(), "todo" | "dbg" | "unimplemented") {
            self.report(line, format!("{name}! は残せません（書きかけや消し忘れです。本物の処理に直すか、消してください）"));
        }
    }

    // use で持ち込む名前が、書きかけのマクロの名前なら違反。use std::todo as t; のように別名にしても、元の名前を見る。
    fn check_use(&mut self, ident: &Ident) {
        let name = ident.to_string();

        if matches!(name.as_str(), "todo" | "dbg" | "unimplemented") {
            let line = ident.span().start().line;
            self.report(line, format!("use で {name} を持ち込めません（書きかけや消し忘れのマクロです。本物の処理に直すか、消してください）"));
        }
    }

    // syn が木にしない字句（マクロの引数と macro_rules! の本体）を、順に見る。Group（( ) [ ] { } の中）は自分を呼んでたどる（再帰）。
    // 文字列リテラル（Literal）の中は見ないので、"todo!()" のような文字は違反にならない。
    // enumerate は (番号, 値) の組にして出す。match の中の if は「ガード」で、条件が合うときだけその枝に入る。
    fn scan_tokens(&mut self, tokens: TokenStream) {
        let trees: Vec<TokenTree> = tokens.into_iter().collect();

        for (index, tree) in trees.iter().enumerate() {
            match tree {
                // unsafe という名前（macro_rules! の本体の unsafe { } など）。
                TokenTree::Ident(ident) if ident == "unsafe" => {
                    let line = ident.span().start().line;
                    self.report(
                        line,
                        "マクロの中の unsafe は使えません（安全な書き方に直してください）"
                            .to_string(),
                    );
                }
                // 名前に ! と ( ) が続けば、マクロの呼び出し。todo!() などなら check_name が違反にする。
                TokenTree::Ident(ident) if is_macro_call(&trees, index) => {
                    self.check_name(ident, ident.span().start().line);
                }
                // # は属性の始まり。そのあとの [ ] の中を scan_attribute で見る。
                TokenTree::Punct(punct) if punct.as_char() == '#' => {
                    self.scan_attribute(&trees[index + 1..], punct.span().start().line);
                }
                TokenTree::Group(group) => self.scan_tokens(group.stream()),
                TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => {}
            }
        }
    }

    // # の次が [ ] か、! と [ ]（#![...]）のとき、中を Meta として読み、check_meta に渡す。
    // ふつうの属性と同じ検査なので、allow・ignore・理由の無い expect と、cfg_attr の中のそれらも見つかる。
    // [A, ..] は並びの先頭の形を取り出すパターン。.. は残り全部。_ は、それ以外。
    // parse2 は、字句の並び（TokenStream）を指定した型（ここは Meta）として読む。読めなければ（$x などを含むとき）判断できないので何も言わない。
    fn scan_attribute(&mut self, rest: &[TokenTree], line: usize) {
        let body = match rest {
            [TokenTree::Punct(bang), TokenTree::Group(group), ..] if bang.as_char() == '!' => group,
            [TokenTree::Group(group), ..] => group,
            _ => return,
        };

        if body.delimiter() != Delimiter::Bracket {
            return;
        }
        // 読めたときは、ふつうの属性と同じ check_meta。読めなかったとき（#[ignore = $r] の $r のように、マクロの変数が入って Meta にならない形）は、読めないことを理由に通さず、
        // 最初の名前が allow・ignore・cfg_attr・expect なら違反にする（読めるようにする前と同じ見方）。
        // into_iter().next() は先頭の字句だけ取る。any(|word| name == word) は、並びのどれかと名前が同じか。
        match parse2::<Meta>(body.stream()) {
            Ok(meta) => self.check_meta(line, &meta),
            Err(_) => {
                if let Some(TokenTree::Ident(name)) = body.stream().into_iter().next()
                    && ["allow", "ignore", "cfg_attr", "expect"]
                        .iter()
                        .any(|word| name == word)
                {
                    self.report(
                        line,
                        format!("マクロの中の #[{name}] は使えません（コードを直してください）"),
                    );
                }
            }
        }
    }
}

// Visit と 'ast の説明は check.rs。ここでは、属性・マクロ・unsafe・関数だけを見る。
impl<'ast> Visit<'ast> for GuardChecker {
    // #[...] と #![...] の1つ1つに来る。node.path() は属性の名前（allow、ignore など）。
    fn visit_attribute(&mut self, node: &'ast Attribute) {
        let line = node.pound_token.span.start().line;

        self.check_meta(line, &node.meta);
        visit::visit_attribute(self, node);
    }

    // todo!() や dbg!(x) などのマクロの呼び出しに来る。式の中でも、文でも、項目としてでも来る。
    // 名前だけでなく、引数の字句も scan_tokens で見る。
    fn visit_macro(&mut self, node: &'ast Macro) {
        if let Some(last) = node.path.segments.last() {
            let line = last.ident.span().start().line;
            self.check_name(&last.ident, line);
        }
        self.scan_tokens(node.tokens.clone());
        visit::visit_macro(self, node);
    }

    // use の名前（use std::todo; や use std::{dbg}; の dbg）。
    fn visit_use_name(&mut self, node: &'ast UseName) {
        self.check_use(&node.ident);
        visit::visit_use_name(self, node);
    }

    // use の別名つき（use std::todo as t; の todo）。
    fn visit_use_rename(&mut self, node: &'ast UseRename) {
        self.check_use(&node.ident);
        visit::visit_use_rename(self, node);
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

// #[expect(..., reason = "理由")] の reason が、空でない文字列として付いているか。cfg_attr の中の expect も同じ関数で見る。
// require_list() は、name(...) の形ならその ( ) の中身を返す。形が違えば Err（理由なし）。
// parse_nested_meta は、( ) の中を「名前」か「名前 = 値」に分けて、1つずつ closure（|meta| { ... }）に渡す。
// closure は、その場で書く名前の無い関数。外の found を書き換えられる。
fn has_reason(meta: &Meta) -> bool {
    let Ok(list) = meta.require_list() else {
        return false;
    };
    let mut found = false;
    let parsed = list.parse_nested_meta(|meta| {
        if meta.path.is_ident("reason") {
            let reason: LitStr = meta.value()?.parse()?;
            found = !reason.value().trim().is_empty();
        }
        Ok(())
    });

    parsed.is_ok() && found
}

// 並びの index 番目の名前の次が !（!= ではない）で、そのあとに ( [ { のまとまりが続くか。!= は ! と = の2つの字句なので、= では Group にならず当たらない。
fn is_macro_call(trees: &[TokenTree], index: usize) -> bool {
    matches!(
        (trees.get(index + 1), trees.get(index + 2)),
        (Some(TokenTree::Punct(bang)), Some(TokenTree::Group(_)))
            if bang.as_char() == '!'
    )
}
