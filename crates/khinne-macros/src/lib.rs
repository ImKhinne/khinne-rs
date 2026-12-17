//! `#[khinne_plugin(...)]` attribute macro.
//!
//! Applied to an `async fn(&Ctx) -> Reply`, it validates the declared metadata
//! at compile time, generates the `Plugin` implementation and registers a
//! factory in `khinne_plugin_api::PLUGIN_REGISTRY` through `linkme`.

use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::quote;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::{parse_macro_input, Expr, ExprLit, ItemFn, Lit, Meta, Token};

struct Attrs {
    name: String,
    aliases: Vec<String>,
    category: String,
    description: String,
    usage: String,
    permission: String,
    scope: String,
    cooldown_ms: u64,
    energy_cost: u32,
    timeout_ms: u64,
}

impl Default for Attrs {
    fn default() -> Self {
        Self {
            name: String::new(),
            aliases: Vec::new(),
            category: "general".to_owned(),
            description: String::new(),
            usage: String::new(),
            permission: "user".to_owned(),
            scope: "both".to_owned(),
            cooldown_ms: 0,
            energy_cost: 0,
            timeout_ms: 5_000,
        }
    }
}

#[proc_macro_attribute]
pub fn khinne_plugin(attr: TokenStream, item: TokenStream) -> TokenStream {
    let function = parse_macro_input!(item as ItemFn);
    let args = match Punctuated::<Meta, Token![,]>::parse_terminated.parse(attr) {
        Ok(args) => args,
        Err(err) => return err.to_compile_error().into(),
    };

    let attrs = match Attrs::parse(&args) {
        Ok(attrs) => attrs,
        Err(err) => return err.into_compile_error().into(),
    };
    if let Err(err) = attrs.validate() {
        return err.into_compile_error().into();
    }

    let fn_ident = &function.sig.ident;
    let wrapper = syn::Ident::new(&format!("__KhinnePlugin_{fn_ident}"), fn_ident.span());
    let factory = syn::Ident::new(&format!("__khinne_make_{fn_ident}"), fn_ident.span());
    let registration = syn::Ident::new(&format!("__KHINNE_REG_{fn_ident}"), fn_ident.span());

    let name = &attrs.name;
    let category = &attrs.category;
    let description = &attrs.description;
    let usage = &attrs.usage;
    let aliases = &attrs.aliases;
    let permission = syn::Ident::new(&pascal_case(&attrs.permission), Span::call_site());
    let scope = syn::Ident::new(&pascal_case(&attrs.scope), Span::call_site());
    let cooldown_ms = attrs.cooldown_ms;
    let energy_cost = attrs.energy_cost;
    let timeout_ms = attrs.timeout_ms;

    let generated = quote! {
        #function

        #[doc(hidden)]
        #[allow(non_camel_case_types)]
        struct #wrapper;

        impl ::khinne_plugin_api::Plugin for #wrapper {
            fn meta(&self) -> &'static ::khinne_plugin_api::PluginMeta {
                static META: ::khinne_plugin_api::PluginMeta =
                    ::khinne_plugin_api::PluginMeta {
                        name: #name,
                        aliases: &[#(#aliases),*],
                        category: #category,
                        description: #description,
                        usage: #usage,
                        permission: ::khinne_types::Permission::#permission,
                        scope: ::khinne_types::ChatScope::#scope,
                        cooldown_ms: #cooldown_ms,
                        energy_cost: #energy_cost,
                        timeout_ms: #timeout_ms,
                    };
                &META
            }

            fn run<'a>(
                &'a self,
                ctx: &'a ::khinne_plugin_api::Ctx,
            ) -> ::khinne_plugin_api::PluginFuture<'a> {
                ::std::boxed::Box::pin(#fn_ident(ctx))
            }
        }

        #[doc(hidden)]
        fn #factory() -> ::std::boxed::Box<dyn ::khinne_plugin_api::Plugin> {
            ::std::boxed::Box::new(#wrapper)
        }

        #[doc(hidden)]
        #[allow(non_upper_case_globals)]
        #[::linkme::distributed_slice(::khinne_plugin_api::PLUGIN_REGISTRY)]
        static #registration: ::khinne_plugin_api::PluginFactory = #factory;
    };

    generated.into()
}

impl Attrs {
    fn parse(args: &Punctuated<Meta, Token![,]>) -> syn::Result<Self> {
        let mut attrs = Self::default();
        let mut seen_name = false;

        for meta in args {
            match meta {
                Meta::NameValue(pair) => {
                    let key = pair
                        .path
                        .get_ident()
                        .map(ToString::to_string)
                        .ok_or_else(|| {
                            syn::Error::new_spanned(&pair.path, "expected a simple key")
                        })?;
                    match key.as_str() {
                        "name" => {
                            attrs.name = string_value(&pair.value, "name")?;
                            seen_name = true;
                        }
                        "category" => attrs.category = string_value(&pair.value, "category")?,
                        "description" => {
                            attrs.description = string_value(&pair.value, "description")?
                        }
                        "usage" => attrs.usage = string_value(&pair.value, "usage")?,
                        "permission" => attrs.permission = string_value(&pair.value, "permission")?,
                        "scope" => attrs.scope = string_value(&pair.value, "scope")?,
                        "cooldown_ms" => attrs.cooldown_ms = int_value(&pair.value, "cooldown_ms")?,
                        "energy_cost" => attrs.energy_cost = int_value(&pair.value, "energy_cost")?,
                        "timeout_ms" => attrs.timeout_ms = int_value(&pair.value, "timeout_ms")?,
                        "aliases" => attrs.aliases = alias_list(&pair.value)?,
                        other => {
                            return Err(syn::Error::new_spanned(
                                &pair.path,
                                format!("unknown khinne_plugin attribute `{other}`"),
                            ));
                        }
                    }
                }
                Meta::List(list) => {
                    let key = list
                        .path
                        .get_ident()
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    if key != "aliases" {
                        return Err(syn::Error::new_spanned(
                            &list.path,
                            format!("unknown khinne_plugin attribute `{key}`"),
                        ));
                    }
                    let values = list
                        .parse_args_with(Punctuated::<syn::LitStr, Token![,]>::parse_terminated)?;
                    attrs.aliases = values.iter().map(syn::LitStr::value).collect();
                }
                other => {
                    return Err(syn::Error::new_spanned(
                        other,
                        "expected `key = value` or `aliases = [..]`",
                    ));
                }
            }
        }

        if !seen_name {
            return Err(syn::Error::new(
                Span::call_site(),
                "khinne_plugin requires a `name = \"...\"` attribute",
            ));
        }
        Ok(attrs)
    }

    fn validate(&self) -> syn::Result<()> {
        validate_token(&self.name, "name")?;
        if self.category.trim().is_empty() || !self.category.chars().all(is_word_char) {
            return Err(syn::Error::new(
                Span::call_site(),
                "category must be non-empty and contain only [a-z0-9_-]",
            ));
        }
        if !matches!(self.permission.as_str(), "user" | "admin" | "owner") {
            return Err(syn::Error::new(
                Span::call_site(),
                "permission must be one of: user, admin, owner",
            ));
        }
        if !matches!(self.scope.as_str(), "private" | "group" | "both") {
            return Err(syn::Error::new(
                Span::call_site(),
                "scope must be one of: private, group, both",
            ));
        }
        if self.cooldown_ms > 600_000 {
            return Err(syn::Error::new(
                Span::call_site(),
                "cooldown_ms must be at most 600000",
            ));
        }
        if self.energy_cost > 1_000 {
            return Err(syn::Error::new(
                Span::call_site(),
                "energy_cost must be at most 1000",
            ));
        }
        if !(100..=120_000).contains(&self.timeout_ms) {
            return Err(syn::Error::new(
                Span::call_site(),
                "timeout_ms must be between 100 and 120000",
            ));
        }
        for alias in &self.aliases {
            validate_token(alias, "alias")?;
        }
        Ok(())
    }
}

fn pascal_case(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-'
}

fn validate_token(value: &str, field: &str) -> syn::Result<()> {
    if value.is_empty() || !value.chars().all(is_word_char) {
        return Err(syn::Error::new(
            Span::call_site(),
            format!("{field} must be non-empty and contain only [a-z0-9_-]"),
        ));
    }
    Ok(())
}

fn alias_list(expr: &Expr) -> syn::Result<Vec<String>> {
    let Expr::Array(array) = expr else {
        return Err(syn::Error::new_spanned(
            expr,
            "aliases must be an array of strings: aliases = [\"a\", \"b\"]",
        ));
    };
    array
        .elems
        .iter()
        .map(|elem| match elem {
            Expr::Lit(ExprLit {
                lit: Lit::Str(lit), ..
            }) => Ok(lit.value()),
            other => Err(syn::Error::new_spanned(
                other,
                "each alias must be a string literal",
            )),
        })
        .collect()
}

fn string_value(expr: &Expr, field: &str) -> syn::Result<String> {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Str(lit), ..
        }) => Ok(lit.value()),
        other => Err(syn::Error::new_spanned(
            other,
            format!("{field} must be a string literal"),
        )),
    }
}

fn int_value<T>(expr: &Expr, field: &str) -> syn::Result<T>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Int(lit), ..
        }) => lit
            .base10_parse::<T>()
            .map_err(|err| syn::Error::new_spanned(lit, format!("{field}: {err}"))),
        other => Err(syn::Error::new_spanned(
            other,
            format!("{field} must be an integer literal"),
        )),
    }
}
