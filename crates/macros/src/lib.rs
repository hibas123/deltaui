//! Derive macros for deltaui.

mod ui;

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::{format_ident, quote};
use syn::{Data, DeriveInput, Fields, LitStr, Path, parse_macro_input};

/// Derives `Store`: generates a `Copy` struct `<Name>Store` with one signal per field.
///
/// Field attributes:
/// - `#[store(nested)]`: the field's type is itself a `Store` (or a `Vec` of stores);
///   it becomes the nested fields struct instead of a single signal.
///
/// Container attributes:
/// - `#[store(crate = "path")]`: path to the reactive crate (default `::deltaui::reactive`).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # #[derive(Clone, Copy, PartialEq)] enum Filter { All }
/// # impl Filter { fn label(&self) -> &'static str { "All" } }
/// # fn main() { let _ = {
/// #[derive(Store, Clone)]
/// struct Todo { title: String, done: bool }
///
/// #[derive(Store, Clone)]
/// struct App { filter: Filter, #[store(nested)] todos: Vec<Todo> }
///
/// let app = store(App { filter: Filter::All, todos: vec![] });
/// app.todos.push(Todo { title: "Docs".into(), done: false });
/// text(move || app.filter.get().label())
/// # }; }
/// ```
#[proc_macro_derive(Store, attributes(store))]
pub fn derive_store(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand(input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

fn expand(input: DeriveInput) -> syn::Result<TokenStream2> {
    let mut krate: Path = syn::parse_quote!(::deltaui::reactive);
    for attr in &input.attrs {
        if attr.path().is_ident("store") {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("crate") {
                    let lit: LitStr = meta.value()?.parse()?;
                    krate = lit.parse()?;
                    Ok(())
                } else {
                    Err(meta.error("unknown store attribute"))
                }
            })?;
        }
    }

    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "Store can only be derived for structs",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "Store can only be derived for structs with named fields",
        ));
    };
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "generic stores are not supported yet",
        ));
    }

    let name = &input.ident;
    let vis = &input.vis;
    let store_name = format_ident!("{}Store", name);

    let mut field_defs = Vec::new();
    let mut into = Vec::new();
    let mut from = Vec::new();
    let mut from_untracked = Vec::new();
    let mut set = Vec::new();
    let mut dispose = Vec::new();

    for field in &fields.named {
        let ident = field.ident.as_ref().unwrap();
        let ty = &field.ty;
        let fvis = &field.vis;
        let mut nested = false;
        for attr in &field.attrs {
            if attr.path().is_ident("store") {
                attr.parse_nested_meta(|meta| {
                    if meta.path.is_ident("nested") {
                        nested = true;
                        Ok(())
                    } else {
                        Err(meta.error("unknown store field attribute"))
                    }
                })?;
            }
        }
        let docs: Vec<_> = field
            .attrs
            .iter()
            .filter(|a| a.path().is_ident("doc"))
            .collect();

        if nested {
            field_defs.push(quote! { #(#docs)* #fvis #ident: <#ty as #krate::Store>::Fields });
            into.push(quote! { #ident: <#ty as #krate::Store>::into_fields(self.#ident) });
            from.push(quote! { #ident: <#ty as #krate::Store>::from_fields(&fields.#ident) });
            from_untracked.push(
                quote! { #ident: <#ty as #krate::Store>::from_fields_untracked(&fields.#ident) },
            );
            set.push(quote! { <#ty as #krate::Store>::set_fields(&fields.#ident, value.#ident); });
            dispose.push(quote! { <#ty as #krate::Store>::dispose_fields(fields.#ident); });
        } else {
            field_defs.push(quote! { #(#docs)* #fvis #ident: #krate::Signal<#ty> });
            // Named `Type.field` for the devtools, with the value shown when the field's type is
            // `Debug` (picked by autoref: the `Debug` impl wins when it applies).
            let label = format!("{name}.{ident}");
            into.push(quote! { #ident: {
                let signal = #krate::Signal::new(self.#ident);
                {
                    struct __Probe<T>(::core::marker::PhantomData<T>);
                    trait __ShowDebug<T> {
                        fn show(&self) -> ::core::option::Option<fn(&T) -> ::std::string::String>;
                    }
                    impl<T: ::core::fmt::Debug> __ShowDebug<T> for __Probe<T> {
                        fn show(&self) -> ::core::option::Option<fn(&T) -> ::std::string::String> {
                            ::core::option::Option::Some(|v: &T| ::std::format!("{v:?}"))
                        }
                    }
                    trait __ShowNothing<T> {
                        fn show(&self) -> ::core::option::Option<fn(&T) -> ::std::string::String>;
                    }
                    impl<T> __ShowNothing<T> for &__Probe<T> {
                        fn show(&self) -> ::core::option::Option<fn(&T) -> ::std::string::String> {
                            ::core::option::Option::None
                        }
                    }
                    let show = (&__Probe::<#ty>(::core::marker::PhantomData)).show();
                    #krate::__store_field(&signal, #label, show);
                }
                signal
            } });
            from.push(quote! { #ident: fields.#ident.get() });
            from_untracked.push(quote! { #ident: fields.#ident.get_untracked() });
            set.push(quote! { fields.#ident.set(value.#ident); });
            dispose.push(quote! { fields.#ident.dispose(); });
        }
    }

    let doc = format!("Reactive fields of [`{name}`], generated by `#[derive(Store)]`.");
    Ok(quote! {
        #[doc = #doc]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #vis struct #store_name {
            #(#field_defs,)*
        }

        impl #krate::Store for #name {
            type Fields = #store_name;

            fn into_fields(self) -> #store_name {
                #store_name { #(#into,)* }
            }

            fn from_fields(fields: &#store_name) -> Self {
                Self { #(#from,)* }
            }

            fn from_fields_untracked(fields: &#store_name) -> Self {
                Self { #(#from_untracked,)* }
            }

            fn set_fields(fields: &#store_name, value: Self) {
                #krate::batch(|| { #(#set)* });
            }

            fn dispose_fields(fields: #store_name) {
                #(#dispose)*
            }
        }

        impl #store_name {
            /// Reads the whole value, subscribing to every field.
            #vis fn get(&self) -> #name {
                <#name as #krate::Store>::from_fields(self)
            }

            /// Reads the whole value without subscribing.
            #vis fn get_untracked(&self) -> #name {
                <#name as #krate::Store>::from_fields_untracked(self)
            }

            /// Replaces every field (in one batch).
            #vis fn set(&self, value: #name) {
                <#name as #krate::Store>::set_fields(self, value)
            }

            /// Edits a copy of the value and writes it back.
            #vis fn update(&self, f: impl FnOnce(&mut #name)) {
                let mut value = self.get_untracked();
                f(&mut value);
                self.set(value);
            }

            /// Disposes all field signals.
            #vis fn dispose(self) {
                <#name as #krate::Store>::dispose_fields(self)
            }
        }
    })
}

/// Declarative view trees. `ui!` is sugar over the builder functions: nothing is
/// registered, every widget function (and every component of your own) can be used.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # fn main() { let _ = {
/// # let count = signal(0);
/// ui! {
///     column(align: Align::Center) {
///         style { padding: 16.0, gap: 8.0 },
///         text("Count: {count}").font_size(24.0).bold(),
///         row {
///             button("−", on_click: move || count.update(|c| *c -= 1)),
///             button("+", on_click: move || count.update(|c| *c += 1)),
///         },
///         if count.get() > 9 { text("That's a lot!") },
///     }
/// }
/// # }; }
/// ```
///
/// # Nodes
///
/// `head(args) { children }`. The head is any function path (`column`, `my::card`); a head
/// without parentheses and braces is just an expression, e.g. a view stored in a variable.
///
/// * Positional arguments are passed to the function. The children (everything inside
///   `{ … }`, separated by commas) are passed as one last argument of type
///   `Children`: `row` and `column` take them as a list, `container`,
///   `scroll`, `button`, … as their one child (more than one panics). A component can take
///   `Children` too, and spread them with `..children`.
/// * `name: value` calls `.name(value)` on the result: `button("Save", on_click: save)`.
///   Wrappers such as `style`, `flex`, `disabled`, `tooltip`, `on_tap`, `draggable`, … are
///   applied after the widget's own methods (also when written as `.flex(1.0)`), and the
///   style first, so it always styles the widget itself.
/// * Method calls can follow the arguments: `text("Hi").bold()`, `grid(…).cell(0, 0, a)`.
///
/// # Styles
///
/// `style { … }` (as a child) or `style: { … }` (as an argument): `name: value` calls the
/// `Style` method (a tuple is spread: `padding_xy: (8.0, 2.0)`), a bare `name` calls it
/// without arguments (`fill_width`), and `hovered { … }`, `focused { … }`, `pressed { … }`,
/// `disabled { … }` and `when(cond) { … }` nest further style blocks. Values are evaluated
/// again when the signals they read change.
///
/// # Text
///
/// A string with `{expr}` (or `{expr:.2}`) is interpolated and follows the signals it reads:
/// `text("{done} of {total} done")`; `{{` and `}}` are literal braces. It works wherever a
/// string literal is an argument or child (`tooltip: "…"`, `placeholder: "…"`, …).
///
/// # Control flow
///
/// * `if cond { Node } else if cond { Node } else { Node }`
/// * `for pat in items, key = *pat.id { Node }`, optionally `…, style { gap: 4.0 } { Node }`
/// * `match value { Pattern => Node, … }` (match on everything the choice depends on; guards
///   are not allowed because they would not be tracked)
/// * `{ expr }` embeds any view, `Option` of a view or a block; `..seq` spreads a `Vec` of views
///   or `Children` into the parent.
///
/// Each branch holds exactly one node; wrap several in a `row` or `column`.
#[proc_macro]
pub fn ui(input: TokenStream) -> TokenStream {
    match ui::expand(input.into()) {
        Ok(tokens) => tokens.into(),
        Err(error) => error.to_compile_error().into(),
    }
}
