//! OpenJiuwen 插件宿主演示 — 对标 Java `demo-host/DemoHost.java`。
//!
//! 运行（从仓库根目录）：
//! ```bash
//! cargo build --release -p other_ctx -p jiuwen_search
//! cargo run --release -p openjiuwen-core --example plugin_demo -- .
//! ```

use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::Arc;

use jiuwen_ctx::create_jiuwen_builtin;
use openjiuwen_core::plugin::plugin_sdk::ModelPolicySnapshot;
use openjiuwen_core::plugin::{OpenJiuwenConfig, PluginConfig, PluginManager};

fn main() {
    if let Err(error) = run() {
        eprintln!("plugin_demo failed: {error}");
        exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let manifest = root.join("plugin.json");
    let host_config = root.join(".openjiuwen.json");

    let config = OpenJiuwenConfig::from_file(&host_config)?;

    let mut plugin_cfg = PluginConfig::from_file(&manifest)?;
    patch_workspace_install_paths(&root, &mut plugin_cfg);

    let mut manager = PluginManager::from_installs(plugin_cfg.plugins.installs);
    manager.register_builtin_context_engine(Arc::new(create_jiuwen_builtin()));

    let failures = manager.load_slots(&config.plugins);
    if !failures.is_empty() {
        for (slot, error) in &failures {
            eprintln!("slot `{slot}` failed: {error}");
        }
        return Err(format!("{failures:?}").into());
    }

    let policy = ModelPolicySnapshot {
        provider: "demo".into(),
        model_id: "demo-model".into(),
        api: "demo-api".into(),
        base_url: None,
        api_key: None,
        supports_images: false,
        reasoning: false,
        context_window: 8192,
        max_tokens: 1024,
        headers: None,
    };
    let session_id = "demo-session";
    let user_data_root = root.join("data");

    let context_plugin = if manager.external_library("context_engine").is_some() {
        let mut instance = manager.create_plugin_instance("context_engine")?;
        instance.init_external(session_id, &policy, &user_data_root)?;
        instance
    } else {
        manager.create_builtin_instance("context_engine", session_id, &policy, &user_data_root)?
    };

    let context_engine = context_plugin
        .as_context_engine()
        .ok_or("context_engine slot is not available")?;

    let compacted = context_engine.compact("hello openjiuwen")?;
    let assembled = context_engine.assemble("payload")?;

    let mut tool_plugin = manager.create_plugin_instance("tool_search")?;
    tool_plugin.init_external(session_id, &policy, &user_data_root)?;
    let tool_search = tool_plugin
        .as_tool_search()
        .ok_or("tool_search slot is not available")?;
    let search_result = tool_search.tool_search("weather tools")?;

    println!("context_engine slot = {}", config.plugins["context_engine"]);
    println!("compact.stable_prefix = {}", compacted.stable_prefix);
    println!("compact.mutable_part = {}", compacted.mutable_part);
    println!("compact.full = {}", compacted.full());
    println!("assemble.full = {}", assembled.full());
    println!("tool_search = {search_result}");

    Ok(())
}

fn patch_workspace_install_paths(root: &Path, cfg: &mut PluginConfig) {
    const INSTALLS: &[(&str, &str, &str)] = &[
        ("context_engine", "other", "other_ctx"),
        ("tool_search", "jiuwen", "jiuwen_search"),
    ];

    for (category, alias, crate_name) in INSTALLS {
        let Some(install) = cfg
            .plugins
            .installs
            .get_mut(*category)
            .and_then(|entries| entries.get_mut(*alias))
        else {
            continue;
        };
        install.install_path = Some(workspace_dylib(root, crate_name));
    }
}

fn workspace_dylib(root: &Path, crate_name: &str) -> PathBuf {
    root.join("target")
        .join("release")
        .join(dylib_file_name(crate_name))
}

fn dylib_file_name(crate_name: &str) -> String {
    if cfg!(target_os = "windows") {
        format!("{crate_name}.dll")
    } else if cfg!(target_os = "macos") {
        format!("lib{crate_name}.dylib")
    } else {
        format!("lib{crate_name}.so")
    }
}
