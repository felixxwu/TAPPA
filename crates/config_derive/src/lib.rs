//! `#[derive(Tunables)]`: get and set a struct's named fields by string through `config::Value`.
//! Written against `proc_macro` alone (no syn): it only needs the struct name and its `name: Type` fields.

use proc_macro::{Delimiter, TokenStream, TokenTree};

#[proc_macro_derive(Tunables)]
pub fn tunables(input: TokenStream) -> TokenStream {
    let mut tokens = input.into_iter().peekable();
    let mut name = None;
    let mut body = None;
    while let Some(t) = tokens.next() {
        match t {
            TokenTree::Ident(i) if i.to_string() == "struct" => name = tokens.next().map(|n| n.to_string()),
            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => body = Some(g),
            _ => {}
        }
    }
    let (name, body) = (name.expect("Tunables needs a struct"), body.expect("Tunables needs named fields"));

    let mut fields = Vec::new();
    let mut seen_colon = false;
    let mut depth = 0i32;
    let mut prev_ident = None;
    for t in body.stream() {
        match &t {
            TokenTree::Punct(p) if p.as_char() == '<' => depth += 1,
            TokenTree::Punct(p) if p.as_char() == '>' => depth -= 1,
            TokenTree::Punct(p) if p.as_char() == ':' && depth == 0 && !seen_colon => {
                fields.push(prev_ident.take().expect("field name before ':'"));
                seen_colon = true;
            }
            TokenTree::Punct(p) if p.as_char() == ',' && depth == 0 => seen_colon = false,
            TokenTree::Ident(i) if !seen_colon && i.to_string() != "pub" => prev_ident = Some(i.to_string()),
            _ => {}
        }
    }

    let names = fields.iter().map(|f| format!("{f:?}")).collect::<Vec<_>>().join(", ");
    let gets = fields.iter().map(|f| format!("{f:?} => Some(::config::Tunable::to_value(&self.{f})),")).collect::<String>();
    let sets = fields
        .iter()
        .map(|f| format!("{f:?} => match ::config::Tunable::from_value(&value) {{ Some(v) => {{ self.{f} = v; Ok(()) }} None => Err(::config::UnknownField(format!(\"{f}: wrong kind of value\"))) }},"))
        .collect::<String>();
    format!(
        "impl {name} {{
            pub const TUNABLES: &'static [&'static str] = &[{names}];
            pub fn get(&self, name: &str) -> Option<::config::Value> {{ match name {{ {gets} _ => None }} }}
            pub fn set(&mut self, name: &str, value: ::config::Value) -> Result<(), ::config::UnknownField> {{
                match name {{ {sets} _ => Err(::config::UnknownField(name.to_string())) }}
            }}
        }}"
    )
    .parse()
    .unwrap()
}
