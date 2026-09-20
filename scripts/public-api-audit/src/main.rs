use quote::ToTokens;
use std::{collections::BTreeMap, path::PathBuf, process::Command};
use syn::{ImplItem, Item, TraitItem, Visibility};
fn public(v: &Visibility) -> bool {
    matches!(v, Visibility::Public(_))
}
fn text(t: impl ToTokens) -> String {
    t.into_token_stream().to_string()
}
fn walk(items: &[Item], prefix: &str, out: &mut BTreeMap<String, String>) {
    for i in items {
        match i {
            Item::Fn(x) if public(&x.vis) => {
                out.insert(format!("{prefix}fn:{}", x.sig.ident), text(&x.sig));
            }
            Item::Struct(x) if public(&x.vis) => {
                let fields = x
                    .fields
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| public(&f.vis))
                    .map(|(n, f)| {
                        format!(
                            "{}:{}",
                            f.ident
                                .as_ref()
                                .map(ToString::to_string)
                                .unwrap_or(n.to_string()),
                            text(&f.ty)
                        )
                    })
                    .collect::<Vec<_>>();
                out.insert(
                    format!("{prefix}struct:{}", x.ident),
                    format!(
                        "{}|{:?}|private_fields={}|{}",
                        text(&x.generics),
                        fields,
                        x.fields.iter().any(|f| !public(&f.vis)),
                        match x.fields {
                            syn::Fields::Named(_) => "named",
                            syn::Fields::Unnamed(_) => "tuple",
                            _ => "unit",
                        }
                    ),
                );
            }
            Item::Enum(x) if public(&x.vis) => {
                out.insert(format!("{prefix}enum:{}", x.ident), text(x));
            }
            Item::Type(x) if public(&x.vis) => {
                out.insert(
                    format!("{prefix}type:{}", x.ident),
                    format!("{}|{}", text(&x.generics), text(&x.ty)),
                );
            }
            Item::Const(x) if public(&x.vis) => {
                out.insert(
                    format!("{prefix}const:{}", x.ident),
                    format!("{}|{}", text(&x.ty), text(&x.expr)),
                );
            }
            Item::Trait(x) if public(&x.vis) => {
                out.insert(
                    format!("{prefix}trait:{}", x.ident),
                    format!(
                        "{}|{}|{}|{}",
                        text(&x.generics),
                        text(&x.supertraits),
                        x.unsafety.is_some(),
                        x.auto_token.is_some()
                    ),
                );
                for t in &x.items {
                    match t {
                        TraitItem::Fn(m) => {
                            out.insert(
                                format!("{prefix}trait:{}::fn:{}", x.ident, m.sig.ident),
                                format!("{}|required={}", text(&m.sig), m.default.is_none()),
                            );
                        }
                        TraitItem::Type(m) => {
                            out.insert(
                                format!("{prefix}trait:{}::type:{}", x.ident, m.ident),
                                text(m),
                            );
                        }
                        TraitItem::Const(m) => {
                            out.insert(
                                format!("{prefix}trait:{}::const:{}", x.ident, m.ident),
                                text(m),
                            );
                        }
                        _ => {}
                    }
                }
            }
            Item::Impl(x) => {
                let p = format!(
                    "{prefix}impl:{}:{}:",
                    text(&x.self_ty),
                    x.trait_
                        .as_ref()
                        .map(|(_, p, _)| text(p))
                        .unwrap_or_default()
                );
                for t in &x.items {
                    match t {
                        ImplItem::Fn(m) if public(&m.vis) || x.trait_.is_some() => {
                            out.insert(format!("{p}fn:{}", m.sig.ident), text(&m.sig));
                        }
                        ImplItem::Const(m) if public(&m.vis) || x.trait_.is_some() => {
                            out.insert(
                                format!("{p}const:{}", m.ident),
                                format!("{}|{}", text(&m.ty), text(&m.expr)),
                            );
                        }
                        ImplItem::Type(m) if public(&m.vis) || x.trait_.is_some() => {
                            out.insert(format!("{p}type:{}", m.ident), text(&m.ty));
                        }
                        _ => {}
                    }
                }
            }
            Item::Mod(x) => {
                if x.attrs
                    .iter()
                    .any(|a| a.path().is_ident("cfg") && text(&a.meta) == "cfg (test)")
                {
                    continue;
                }
                if let Some((_, items)) = &x.content {
                    walk(items, &format!("{prefix}{}::", x.ident), out)
                }
            }
            _ => {}
        }
    }
}
fn main() {
    let root = PathBuf::from(std::env::args().nth(1).unwrap());
    let output = Command::new("git")
        .args(["diff", "--name-only", "-z"])
        .current_dir(&root)
        .output()
        .unwrap();
    let mut checked = 0;
    let mut breaks = Vec::new();
    let mut additions = Vec::new();
    for rel in output
        .stdout
        .split(|c| *c == 0)
        .filter(|s| s.ends_with(b".rs"))
    {
        let rel = std::str::from_utf8(rel).unwrap();
        let old = Command::new("git")
            .args(["show", &format!("HEAD:{rel}")])
            .current_dir(&root)
            .output()
            .unwrap();
        let new = std::fs::read_to_string(root.join(rel)).unwrap();
        let mut a = BTreeMap::new();
        let mut b = BTreeMap::new();
        walk(
            &syn::parse_file(std::str::from_utf8(&old.stdout).unwrap())
                .unwrap()
                .items,
            "",
            &mut a,
        );
        walk(&syn::parse_file(&new).unwrap().items, "", &mut b);
        checked += a.len();
        for (key, sig) in &a {
            if b.get(key) != Some(sig) {
                breaks.push(
                    serde_json::json!({"file":rel,"item":key,"baseline":sig,"current":b.get(key)}),
                );
            }
        }
        for (key, sig) in &b {
            if !a.contains_key(key) {
                additions.push(serde_json::json!({"file":rel,"item":key,"signature":sig}));
            }
        }
    }
    println!("{}",serde_json::to_string_pretty(&serde_json::json!({"baseline":"HEAD","existing_signatures_checked":checked,"breaking_changes":breaks,"additions":additions})).unwrap());
    if !breaks.is_empty()
        || additions.iter().any(|a| {
            a["item"].as_str().unwrap_or("").contains("trait:")
                && a["signature"]
                    .as_str()
                    .unwrap_or("")
                    .contains("required=true")
        })
    {
        std::process::exit(1)
    }
}
