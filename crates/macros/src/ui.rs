//! The `ui!` macro: a declarative way to write view trees.
//!
//! It is sugar over the builder functions: every node becomes a call
//! `head(args…, Children)` followed by method calls for the named arguments, so all widgets
//! (including your own components) work without being registered.
//!
//! ```text
//! Node     := Head [ "(" Args ")" ] ( "." name "(" exprs ")" )* [ "{" Body "}" ]
//! Args     := ( expr | name ":" expr | "style" ":" "{" Style "}" ) , …
//! Body     := ( Node | string | "{" block "}" | ".." seq | If | For | Match
//!             | "style" "{" Style "}" ) , …
//! If       := "if" cond "{" Node "}" ( "else" "if" cond "{" Node "}" )* [ "else" "{" Node "}" ]
//! For      := "for" pat "in" iter "," "key" "=" key_expr "{" Node "}"
//! Match    := "match" expr "{" ( pat "=>" Node ),* "}"
//! Style    := ( name ":" value | name | variant "{" Style "}" | "when" "(" cond ")" "{" Style "}" ) , …
//! ```
//!
//! String literals containing `{expr}` (or `{expr:spec}`) are interpolated reactively.

#![allow(clippy::large_enum_variant)]

use proc_macro2::{Span, TokenStream};
use quote::{quote, quote_spanned};
use syn::parse::{Parse, ParseStream};
use syn::{Block, Expr, Ident, LitStr, Pat, Path, Result, Token, braced, parenthesized, token};

/// Methods that wrap the view into another type (`ViewExt`, and the methods of the wrappers):
/// they are applied after the widget's own methods, so the order in which they are written doesn't
/// matter. `crates/deltaui/tests/ui_macro.rs` checks that every `ViewExt` method is here.
const LATE: &[&str] = &[
    "style",
    "flex",
    "flex_equal",
    "bind_hovered",
    "bind_focused",
    "bind_focus_within",
    "keep_focus",
    "clip",
    "cached",
    "node_ref",
    "on_width",
    "accessible_name",
    "disabled",
    "align_self",
    "on_tap",
    "on_long_press",
    "on_drag",
    "on_pinch",
    "drag_out",
    "on_drag_out_end",
    "tooltip",
    "tooltip_view",
    "context_menu",
    "draggable",
    "drop_target",
    "drag_over",
    "drag_preview",
    "into_any",
];

/// Style variants that take a nested style block.
const VARIANTS: &[&str] = &["hovered", "focused", "pressed", "disabled"];

// --- MARK: Syntax tree

enum Child {
    Node(Node),
    Text(LitStr),
    Block(Block),
    Spread(Expr),
    If(IfChild),
    For(ForChild),
    Match(MatchChild),
}

struct Node {
    head: Path,
    parens: bool,
    args: Vec<Arg>,
    chain: Vec<Call>,
    body: Option<Vec<BodyItem>>,
}

struct Call {
    name: Ident,
    args: Vec<Expr>,
}

enum Arg {
    Pos(Value),
    Named(Ident, Value),
}

enum Value {
    Expr(Expr),
    Text(LitStr),
    Style(Vec<StyleItem>),
}

enum BodyItem {
    Child(Child),
    Style(Vec<StyleItem>),
}

struct IfChild {
    branches: Vec<(Option<Expr>, Box<Child>)>,
}

struct ForChild {
    pat: Pat,
    iter: Expr,
    key: Expr,
    style: Vec<StyleItem>,
    body: Box<Child>,
}

struct MatchChild {
    scrutinee: Expr,
    arms: Vec<Arm>,
}

struct Arm {
    pat: Pat,
    guard: Option<Expr>,
    body: Child,
}

enum StyleItem {
    Set(Ident, Option<Expr>),
    Variant(Ident, Vec<StyleItem>),
    When(Expr, Vec<StyleItem>),
}

// --- MARK: Parsing

fn is_style_start(input: ParseStream) -> bool {
    input.peek(Ident)
        && input.fork().parse::<Ident>().is_ok_and(|i| i == "style")
        && (input.peek2(token::Brace)
            || (input.peek2(Token![:]) && !input.peek2(Token![::]) && {
                let fork = input.fork();
                let _ = fork.parse::<Ident>();
                let _ = fork.parse::<Token![:]>();
                fork.peek(token::Brace)
            }))
}

fn parse_style_block(input: ParseStream) -> Result<Vec<StyleItem>> {
    let content;
    braced!(content in input);
    let mut items = Vec::new();
    while !content.is_empty() {
        if content.peek(Ident)
            && content.fork().parse::<Ident>().is_ok_and(|i| i == "when")
            && content.peek2(token::Paren)
        {
            content.parse::<Ident>()?;
            let cond;
            parenthesized!(cond in content);
            let cond: Expr = cond.parse()?;
            if content.peek(Token![:]) {
                content.parse::<Token![:]>()?;
            }
            items.push(StyleItem::When(cond, parse_style_block(&content)?));
        } else {
            let name: Ident = content.parse()?;
            let variant = VARIANTS.iter().any(|v| name == *v);
            if variant
                && (content.peek(token::Brace)
                    || (content.peek(Token![:]) && {
                        let fork = content.fork();
                        let _ = fork.parse::<Token![:]>();
                        fork.peek(token::Brace)
                    }))
            {
                if content.peek(Token![:]) {
                    content.parse::<Token![:]>()?;
                }
                items.push(StyleItem::Variant(name, parse_style_block(&content)?));
            } else if content.peek(Token![:]) {
                content.parse::<Token![:]>()?;
                items.push(StyleItem::Set(name, Some(content.parse()?)));
            } else {
                items.push(StyleItem::Set(name, None));
            }
        }
        if content.peek(Token![,]) {
            content.parse::<Token![,]>()?;
        } else if !content.is_empty() {
            return Err(content.error("expected `,` between style properties"));
        }
    }
    Ok(items)
}

/// A string literal that is the whole value (not the start of a larger expression).
fn is_lone_literal(input: ParseStream) -> bool {
    if !input.peek(LitStr) {
        return false;
    }
    let fork = input.fork();
    let _ = fork.parse::<LitStr>();
    fork.is_empty() || fork.peek(Token![,])
}

fn parse_value(input: ParseStream) -> Result<Value> {
    if is_lone_literal(input) {
        Ok(Value::Text(input.parse()?))
    } else {
        Ok(Value::Expr(input.parse()?))
    }
}

fn parse_args(input: ParseStream) -> Result<Vec<Arg>> {
    let mut args = Vec::new();
    while !input.is_empty() {
        let named = input.peek(Ident)
            && input.peek2(Token![:])
            && !input.peek2(Token![::])
            && !input.peek(Token![self]);
        if named {
            let name: Ident = input.parse()?;
            input.parse::<Token![:]>()?;
            if name == "style" && input.peek(token::Brace) {
                args.push(Arg::Named(name, Value::Style(parse_style_block(input)?)));
            } else {
                args.push(Arg::Named(name, parse_value(input)?));
            }
        } else {
            args.push(Arg::Pos(parse_value(input)?));
        }
        if input.peek(Token![,]) {
            input.parse::<Token![,]>()?;
        } else if !input.is_empty() {
            return Err(input.error("expected `,` between arguments"));
        }
    }
    Ok(args)
}

fn parse_body(input: ParseStream) -> Result<Vec<BodyItem>> {
    let content;
    braced!(content in input);
    let mut items = Vec::new();
    while !content.is_empty() {
        let (item, ends_with_block) = if is_style_start(&content) {
            content.parse::<Ident>()?;
            if content.peek(Token![:]) {
                content.parse::<Token![:]>()?;
            }
            (BodyItem::Style(parse_style_block(&content)?), true)
        } else {
            let child: Child = content.parse()?;
            let block = matches!(
                &child,
                Child::If(_) | Child::For(_) | Child::Match(_) | Child::Block(_)
            ) || matches!(&child, Child::Node(n) if n.body.is_some());
            (BodyItem::Child(child), block)
        };
        items.push(item);
        if content.peek(Token![,]) {
            content.parse::<Token![,]>()?;
        } else if !content.is_empty() && !ends_with_block {
            return Err(content.error("expected `,` between children"));
        }
    }
    Ok(items)
}

/// `{ Child }` with exactly one child (an `if` branch, a loop body or a match arm).
fn parse_single(input: ParseStream) -> Result<Child> {
    let content;
    braced!(content in input);
    let span = content.span();
    let child: Child = content.parse()?;
    if content.peek(Token![,]) {
        content.parse::<Token![,]>()?;
    }
    if !content.is_empty() {
        return Err(syn::Error::new(
            content.span(),
            "a branch holds exactly one view; wrap several in a `row { … }` or `column { … }`",
        ));
    }
    let _ = span;
    Ok(child)
}

impl Parse for Child {
    fn parse(input: ParseStream) -> Result<Self> {
        if input.peek(Token![if]) {
            input.parse::<Token![if]>()?;
            let mut branches = Vec::new();
            let cond = Expr::parse_without_eager_brace(input)?;
            branches.push((Some(cond), Box::new(parse_single(input)?)));
            while input.peek(Token![else]) {
                input.parse::<Token![else]>()?;
                if input.peek(Token![if]) {
                    input.parse::<Token![if]>()?;
                    let cond = Expr::parse_without_eager_brace(input)?;
                    branches.push((Some(cond), Box::new(parse_single(input)?)));
                } else {
                    branches.push((None, Box::new(parse_single(input)?)));
                    break;
                }
            }
            return Ok(Child::If(IfChild { branches }));
        }
        if input.peek(Token![for]) {
            input.parse::<Token![for]>()?;
            let pat = Pat::parse_multi_with_leading_vert(input)?;
            input.parse::<Token![in]>()?;
            let iter = Expr::parse_without_eager_brace(input)?;
            if !input.peek(Token![,]) {
                return Err(syn::Error::new_spanned(
                    &iter,
                    "a `for` needs a key that identifies each item: `for x in items, key = x.id { … }`",
                ));
            }
            input.parse::<Token![,]>()?;
            let key_kw: Ident = input.parse()?;
            if key_kw != "key" {
                return Err(syn::Error::new(
                    key_kw.span(),
                    "expected `key = …` (a key that identifies each item)",
                ));
            }
            input.parse::<Token![=]>()?;
            let key = Expr::parse_without_eager_brace(input)?;
            // The list's own style (e.g. the gap between its items).
            let mut style = Vec::new();
            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
                if !is_style_start(input) {
                    return Err(input.error("expected `style { … }` or the loop body `{ … }`"));
                }
                input.parse::<Ident>()?;
                if input.peek(Token![:]) {
                    input.parse::<Token![:]>()?;
                }
                style = parse_style_block(input)?;
            }
            let body = Box::new(parse_single(input)?);
            return Ok(Child::For(ForChild {
                pat,
                iter,
                key,
                style,
                body,
            }));
        }
        if input.peek(Token![match]) {
            input.parse::<Token![match]>()?;
            let scrutinee = Expr::parse_without_eager_brace(input)?;
            let content;
            braced!(content in input);
            let mut arms = Vec::new();
            while !content.is_empty() {
                let pat = Pat::parse_multi_with_leading_vert(&content)?;
                let guard = if content.peek(Token![if]) {
                    return Err(content.error(
                        "match guards are not tracked reactively: put the condition into the \
                         matched value instead, e.g. `match (a.get(), b.get() > 1) { (true, true) => … }`",
                    ));
                } else {
                    None
                };
                content.parse::<Token![=>]>()?;
                let body: Child = content.parse()?;
                if content.peek(Token![,]) {
                    content.parse::<Token![,]>()?;
                }
                arms.push(Arm { pat, guard, body });
            }
            return Ok(Child::Match(MatchChild { scrutinee, arms }));
        }
        if input.peek(Token![..]) {
            input.parse::<Token![..]>()?;
            return Ok(Child::Spread(input.parse()?));
        }
        if input.peek(token::Brace) {
            return Ok(Child::Block(input.parse()?));
        }
        if is_lone_literal(input) {
            return Ok(Child::Text(input.parse()?));
        }
        Ok(Child::Node(input.parse()?))
    }
}

impl Parse for Node {
    fn parse(input: ParseStream) -> Result<Self> {
        let head = Path::parse_mod_style(input)?;
        let mut parens = false;
        let mut args = Vec::new();
        if input.peek(token::Paren) {
            parens = true;
            let content;
            parenthesized!(content in input);
            args = parse_args(&content)?;
        }
        let mut chain = Vec::new();
        while input.peek(Token![.]) && !input.peek(Token![..]) {
            input.parse::<Token![.]>()?;
            let name: Ident = input.parse()?;
            let content;
            parenthesized!(content in input);
            let args = content
                .parse_terminated(Expr::parse, Token![,])?
                .into_iter()
                .collect();
            chain.push(Call { name, args });
        }
        let body = if input.peek(token::Brace) {
            Some(parse_body(input)?)
        } else {
            None
        };
        Ok(Node {
            head,
            parens,
            args,
            chain,
            body,
        })
    }
}

// --- MARK: Interpolation

/// A string with `{expr}` placeholders as `interp(move || format!(…))`; plain strings are
/// left alone (`{{` and `}}` give literal braces).
fn gen_text(lit: &LitStr) -> TokenStream {
    let text = lit.value();
    if !text.contains(['{', '}']) {
        return quote!(#lit);
    }
    match interpolate(&text, lit.span()) {
        Ok(Some((format, args))) => {
            let span = lit.span();
            quote_spanned! {span=>
                ::deltaui::__private::interp(move || ::std::format!(#format, #(#args),*))
            }
        }
        Ok(None) => {
            // Only escaped braces: a plain string.
            let plain = text.replace("{{", "{").replace("}}", "}");
            quote!(#plain)
        }
        Err(error) => error.to_compile_error(),
    }
}

/// The format string and the argument expressions, or `None` without placeholders.
fn interpolate(text: &str, span: Span) -> Result<Option<(LitStr, Vec<Expr>)>> {
    let mut format = String::new();
    let mut args: Vec<Expr> = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '{' && chars.get(i + 1) == Some(&'{') {
            format.push_str("{{");
            i += 2;
        } else if c == '}' && chars.get(i + 1) == Some(&'}') {
            format.push_str("}}");
            i += 2;
        } else if c == '{' {
            // Find the matching brace.
            let mut depth = 1;
            let mut j = i + 1;
            while j < chars.len() && depth > 0 {
                match chars[j] {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            if depth != 0 {
                return Err(syn::Error::new(span, "unclosed `{` in the string"));
            }
            let inner: String = chars[i + 1..j - 1].iter().collect();
            let (expr_text, spec) = split_spec(&inner);
            let expr: Expr = syn::parse_str(expr_text.trim())
                .map_err(|e| syn::Error::new(span, format!("in `{{{inner}}}`: {e}")))?;
            args.push(expr);
            format.push('{');
            format.push_str(spec);
            format.push('}');
            i = j;
        } else if c == '}' {
            return Err(syn::Error::new(
                span,
                "unmatched `}` in the string (use `}}` for a literal brace)",
            ));
        } else {
            format.push(c);
            i += 1;
        }
    }
    if args.is_empty() {
        return Ok(None);
    }
    Ok(Some((LitStr::new(&format, span), args)))
}

/// Splits `expr:spec` at the first single `:` outside brackets (not part of `::`).
fn split_spec(inner: &str) -> (&str, &str) {
    let bytes = inner.as_bytes();
    let mut depth = 0i32;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b':' if depth == 0 => {
                if bytes.get(i + 1) == Some(&b':') {
                    i += 1;
                } else {
                    return (&inner[..i], &inner[i..]);
                }
            }
            _ => {}
        }
        i += 1;
    }
    (inner, "")
}

// --- MARK: Code generation

fn gen_value(value: &Value) -> TokenStream {
    match value {
        Value::Expr(expr) => quote!(#expr),
        Value::Text(lit) => gen_text(lit),
        Value::Style(items) => gen_style_closure(items),
    }
}

fn gen_style_items<'a>(items: impl IntoIterator<Item = &'a StyleItem>) -> TokenStream {
    let calls = items.into_iter().map(|item| match item {
        StyleItem::Set(name, None) => quote_spanned!(name.span()=> .#name()),
        StyleItem::Set(name, Some(Expr::Tuple(tuple))) => {
            let args = tuple.elems.iter();
            quote_spanned!(name.span()=> .#name(#(#args),*))
        }
        StyleItem::Set(name, Some(value)) => quote_spanned!(name.span()=> .#name(#value)),
        StyleItem::Variant(name, nested) => {
            let nested = gen_style_items(nested);
            let method = syn::Ident::new(&format!("when_{name}"), name.span());
            quote!(.#method(move |s| s #nested))
        }
        StyleItem::When(cond, nested) => {
            let nested = gen_style_items(nested);
            quote!(.when(#cond, move |s| s #nested))
        }
    });
    quote!(#(#calls)*)
}

fn gen_style_closure(items: &[StyleItem]) -> TokenStream {
    let calls = gen_style_items(items);
    quote!(move |s| s #calls)
}

fn gen_children(items: &[BodyItem]) -> TokenStream {
    let mut tokens = quote!(::deltaui::Children::new());
    for item in items {
        match item {
            BodyItem::Style(_) => {}
            BodyItem::Child(Child::Spread(seq)) => tokens = quote!(#tokens.seq(#seq)),
            BodyItem::Child(child) => {
                let child = gen_child(child);
                tokens = quote!(#tokens.view(#child));
            }
        }
    }
    tokens
}

fn gen_node(node: &Node) -> TokenStream {
    let head = &node.head;
    let mut positional: Vec<TokenStream> = node
        .args
        .iter()
        .filter_map(|a| match a {
            Arg::Pos(v) => Some(gen_value(v)),
            Arg::Named(..) => None,
        })
        .collect();
    if let Some(body) = &node.body {
        positional.push(gen_children(body));
    }
    let mut tokens = if node.parens || node.body.is_some() {
        quote!(#head(#(#positional),*))
    } else {
        quote!(#head)
    };
    // The widget's own methods first, then the view wrappers (`style`, `tooltip`, …).
    let mut late: Vec<TokenStream> = Vec::new();
    for call in &node.chain {
        let (name, args) = (&call.name, &call.args);
        if LATE.iter().any(|l| name == *l) && name != "style" {
            late.push(quote!(.#name(#(#args),*)));
        } else {
            tokens = quote!(#tokens.#name(#(#args),*));
        }
    }
    let mut style: Vec<&StyleItem> = Vec::new();
    let mut style_raw: Vec<TokenStream> = Vec::new();
    let mut style_first: Option<usize> = None;
    for arg in &node.args {
        let Arg::Named(name, value) = arg else {
            continue;
        };
        if name == "style" {
            if style_first.is_none() {
                style_first = Some(0);
                late.insert(0, TokenStream::new());
            }
            match value {
                Value::Style(items) => style.extend(items.iter()),
                other => style_raw.push(gen_value(other)),
            }
        } else if LATE.iter().any(|l| name == *l) {
            let value = gen_value(value);
            late.push(quote!(.#name(#value)));
        } else {
            let value = gen_value(value);
            tokens = quote!(#tokens.#name(#value));
        }
    }
    for item in &node.body.iter().flatten().collect::<Vec<_>>() {
        if let BodyItem::Style(items) = item {
            if style_first.is_none() {
                style_first = Some(0);
                late.insert(0, TokenStream::new());
            }
            style.extend(items.iter());
        }
    }
    if let Some(at) = style_first {
        let mut combined = TokenStream::new();
        for raw in style_raw {
            combined = quote!(#combined .style(#raw));
        }
        if !style.is_empty() {
            let calls = gen_style_items(style.iter().copied());
            combined = quote!(#combined .style(move |s| s #calls));
        }
        late[at] = combined;
    }
    quote!(#tokens #(#late)*)
}

fn gen_child(child: &Child) -> TokenStream {
    match child {
        Child::Node(node) => gen_node(node),
        Child::Text(lit) => gen_text(lit),
        Child::Block(block) => match block.stmts.as_slice() {
            // `{ expr }` is just the expression (a braced single expression would warn).
            [syn::Stmt::Expr(expr, None)] => quote!(#expr),
            _ => quote!(#block),
        },
        Child::Spread(expr) => {
            syn::Error::new_spanned(expr, "`..` can only be used among the children of a node")
                .to_compile_error()
        }
        Child::If(branches) => gen_if(branches),
        Child::For(for_child) => {
            let (pat, iter, key) = (&for_child.pat, &for_child.iter, &for_child.key);
            let body = gen_child(&for_child.body);
            let style = (!for_child.style.is_empty()).then(|| {
                let closure = gen_style_closure(&for_child.style);
                quote!(.style(#closure))
            });
            quote! {
                ::deltaui::for_each(
                    move || ::std::iter::IntoIterator::into_iter(#iter)
                        .collect::<::std::vec::Vec<_>>(),
                    move |__item| {
                        #[allow(unused_variables)]
                        let #pat = __item;
                        #key
                    },
                    move |__item| {
                        let #pat = __item;
                        #body
                    },
                )
                #style
            }
        }
        Child::Match(m) => {
            let scrutinee = &m.scrutinee;
            let arms = m.arms.iter().map(|arm| {
                let pat = &arm.pat;
                let guard = arm.guard.as_ref().map(|g| quote!(if #g));
                let body = gen_child(&arm.body);
                quote!(#pat #guard => ::deltaui::ViewExt::into_any(#body))
            });
            quote! {
                ::deltaui::dynamic(
                    move || #scrutinee,
                    move |__value| match __value { #(#arms,)* },
                )
            }
        }
    }
}

fn gen_if(branches: &IfChild) -> TokenStream {
    let list = &branches.branches;
    // `if cond { A }` alone: show.
    if list.len() == 1
        && let (Some(cond), body) = (&list[0].0, &list[0].1)
    {
        let body = gen_child(body);
        return quote!(::deltaui::show(move || #cond, move || #body));
    }
    // Chains: choose the branch number reactively, build that branch.
    let mut pick = TokenStream::new();
    let mut arms = Vec::new();
    let mut has_else = false;
    for (index, (cond, body)) in list.iter().enumerate() {
        let index = index as u8;
        let body = gen_child(body);
        arms.push(quote!(#index => ::deltaui::ViewExt::into_any(#body)));
        match cond {
            Some(cond) => pick = quote!(#pick if #cond { #index } else),
            None => {
                has_else = true;
                pick = quote!(#pick { #index });
            }
        }
    }
    if !has_else {
        pick = quote!(#pick { u8::MAX });
    }
    quote! {
        ::deltaui::dynamic(
            move || #pick,
            move |__branch: u8| match __branch {
                #(#arms,)*
                _ => ::deltaui::ViewExt::into_any(::std::option::Option::<::deltaui::AnyView>::None),
            },
        )
    }
}

/// Expands the macro input: exactly one root node.
pub fn expand(input: TokenStream) -> Result<TokenStream> {
    let parser = |input: ParseStream| -> Result<Child> {
        let child: Child = input.parse()?;
        if input.peek(Token![,]) {
            input.parse::<Token![,]>()?;
        }
        if !input.is_empty() {
            return Err(input.error(
                "`ui!` takes one root view; wrap several in a `row { … }` or `column { … }`",
            ));
        }
        Ok(child)
    };
    let child = syn::parse::Parser::parse2(parser, input)?;
    Ok(gen_child(&child))
}
