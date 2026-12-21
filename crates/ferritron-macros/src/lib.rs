//! `#[ferritron::plugin]`: turns the project file (`<name>.ferritroject`) into typed Rust code and
//! exports the plugin for every enabled format.

mod locales;
mod manifest;
mod view;

use proc_macro::{Delimiter, Group, TokenStream, TokenTree};

/// Put this on the `impl Process for MyPlugin` block.
///
/// It reads the project file next to `Cargo.toml` (`<name>.ferritroject` or `<name>.frtx`, or the
/// former `ferritron.toml`) and generates, in the same
/// module: a `Params` struct, a `Context` alias, the plugin metadata and the
/// format entry points (and a `Streams` struct for `[streams]`).
///
/// `#[ferritron::plugin(worker = MyWorker)]` gives the plugin a worker that runs off the
/// audio thread (`MyWorker` implements `ferritron::Worker` with `type Plugin = ` this plugin).
#[proc_macro_attribute]
pub fn plugin(attr: TokenStream, item: TokenStream) -> TokenStream {
    match parse_attr(attr).and_then(|worker| expand(item, worker)) {
        Ok(tokens) => tokens,
        Err(message) => format!("::core::compile_error!({message:?});")
            .parse()
            .unwrap(),
    }
}

/// `worker = Type` (the only argument). Returns the worker type as source text.
fn parse_attr(attr: TokenStream) -> Result<Option<String>, String> {
    const USAGE: &str = "#[ferritron::plugin] takes no arguments, or `worker = YourWorker`";
    let tokens: Vec<TokenTree> = attr.into_iter().collect();
    if tokens.is_empty() {
        return Ok(None);
    }
    match (tokens.first(), tokens.get(1)) {
        (Some(TokenTree::Ident(name)), Some(TokenTree::Punct(eq)))
            if name.to_string() == "worker" && eq.as_char() == '=' && tokens.len() > 2 =>
        {
            Ok(Some(
                tokens[2..]
                    .iter()
                    .map(|t| t.to_string())
                    .collect::<Vec<_>>()
                    .join(""),
            ))
        }
        _ => Err(USAGE.into()),
    }
}

fn expand(item: TokenStream, worker: Option<String>) -> Result<TokenStream, String> {
    let (impl_block, self_ty) = add_params_type(item)?;
    let manifest_dir =
        std::env::var("CARGO_MANIFEST_DIR").map_err(|_| "CARGO_MANIFEST_DIR is not set")?;
    let path = ferritron_manifest::locate(std::path::Path::new(&manifest_dir))?;
    let file = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let manifest = manifest::parse(&text).map_err(|e| format!("{file}: {e}"))?;
    let root: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| format!("{file}: {e}"))?;
    let view = view::parse(&root, std::path::Path::new(&manifest_dir))
        .map_err(|e| format!("{file}: {e}"))?;
    let locales = locales::collect(std::path::Path::new(&manifest_dir), &manifest)?;
    // PX-5: `[build] shuffle_layout`: the order of the parameters in memory follows the build
    // seed of a shipping build (`FERRITRON_BUILD_SEED`); other builds keep the written order.
    let shuffle = ferritron_manifest::build_settings(&text)
        .map_err(|e| format!("{file}: {e}"))?
        .shuffle_layout
        .then(|| std::env::var("FERRITRON_BUILD_SEED").ok())
        .flatten()
        .map(|seed| manifest::seed_of(&seed));
    let mut generated =
        manifest::generate_with(&manifest, &self_ty, &path.display().to_string(), shuffle);
    let (view_items, view_method) = view
        .as_ref()
        .map(|v| view::generate(v, &self_ty))
        .unwrap_or_default();
    generated.push_str(&view_items);
    let parallel = if manifest.parallel {
        "const PARALLEL: bool = true;"
    } else {
        ""
    };
    let process = format!(
        "const AUTOMATION: u8 = {}; const CONTROL_BLOCK: u32 = {};",
        manifest.automation, manifest.control_block
    );
    let mcp = if manifest.mcp {
        "const MCP: bool = true;"
    } else {
        ""
    };
    // (2.1) Parts of the core that are features: the build says what to do when one is off.
    if manifest.mcp {
        generated.push_str("::ferritron::__require_mcp!();\n");
    }
    if manifest.isolate {
        generated.push_str(
            "::ferritron::__require_isolation!(\"[isolation] mode = \\\"process\\\"\");\n",
        );
    }
    if view.as_ref().is_some_and(|v| v.process) {
        generated.push_str("::ferritron::__require_isolation!(\"[view] process = true\");\n");
    }
    let quality = if manifest.quality {
        "const QUALITY: bool = true;"
    } else {
        ""
    };
    let worker = match &worker {
        Some(w) => {
            generated.push_str(&format!(
                "const _: fn() = || {{ fn __ferritron_worker_check<W: ::ferritron::Worker<Plugin = {self_ty}>>() {{}} __ferritron_worker_check::<{w}>(); }};
"
            ));
            format!(
                "fn make_worker(params: &::std::sync::Arc<dyn ::core::any::Any + ::core::marker::Send + ::core::marker::Sync>, instance: &::ferritron::InstanceHandle) -> ::core::option::Option<::std::boxed::Box<dyn ::ferritron::worker::WorkerObj>> {{ ::ferritron::worker::make::<{w}>(params, instance) }}"
            )
        }
        None => String::new(),
    };
    let presets = if manifest.presets.is_empty() {
        ""
    } else {
        "fn presets() -> &'static [::ferritron::Preset] { &__FERRITRON_PRESETS }
    fn program_param() -> ::core::option::Option<&'static ::ferritron::ParamInfo> { ::core::option::Option::Some(&__FERRITRON_PROGRAM) }"
    };
    let ara = if manifest.ara {
        generated.push_str("::ferritron::__require_ara!();\n");
        "fn ara() -> ::core::option::Option<&'static ::ferritron::abi::AraApi> { ::core::option::Option::Some(::ferritron::ara::api::<Self>()) }"
    } else {
        ""
    };
    generated.push_str(&locales::generate(
        &locales,
        &self_ty,
        &format!(
            "{view_method}\n    {parallel}\n    {process}\n    {mcp}\n    {quality}\n    {ara}
    {worker}
    {presets}"
        ),
    ));
    let generated: TokenStream = generated
        .parse()
        .map_err(|e| format!("internal codegen error: {e}"))?;
    let mut out = impl_block;
    out.extend(generated);
    Ok(out)
}

/// Inserts `type Params = Params;` into the impl block unless already present,
/// and returns the implementing type as source text.
fn add_params_type(item: TokenStream) -> Result<(TokenStream, String), String> {
    const USAGE: &str =
        "#[ferritron::plugin] must be placed on `impl Process for YourPlugin { ... }`";
    let mut tokens: Vec<TokenTree> = item.into_iter().collect();

    let for_pos = tokens
        .iter()
        .position(|t| matches!(t, TokenTree::Ident(i) if i.to_string() == "for"))
        .ok_or(USAGE)?;
    let Some(TokenTree::Group(body)) = tokens.last() else {
        return Err(USAGE.into());
    };
    if body.delimiter() != Delimiter::Brace {
        return Err(USAGE.into());
    }
    let self_ty: String = tokens[for_pos + 1..tokens.len() - 1]
        .iter()
        .map(|t| t.to_string())
        .collect();
    if self_ty.is_empty() {
        return Err(USAGE.into());
    }

    let inner: Vec<TokenTree> = body.stream().into_iter().collect();
    let declares_params = inner
        .windows(2)
        .any(|w| matches!((&w[0], &w[1]), (TokenTree::Ident(a), TokenTree::Ident(b)) if a.to_string() == "type" && b.to_string() == "Params"));
    if !declares_params {
        let mut stream: TokenStream = "type Params = Params;".parse().unwrap();
        stream.extend(inner);
        let span = body.span();
        let mut group = Group::new(Delimiter::Brace, stream);
        group.set_span(span);
        *tokens.last_mut().unwrap() = TokenTree::Group(group);
    }
    Ok((tokens.into_iter().collect(), self_ty))
}
