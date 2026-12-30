use crate::{
    args::ParsedArgs,
    output::{print_ok, CliError},
};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
};
use tokenscope_config::agent_customizations::mcp::{
    self, McpLibrary, McpLibraryItem, McpServerEntry,
};

fn validate_mcp_providers(providers: &[String]) -> Result<(), CliError> {
    for p in providers {
        if !mcp::PROVIDERS.contains(&p.as_str()) {
            return Err(CliError::usage(format!(
                "不支持的 MCP Agent：{p}（支持：{}）",
                mcp::PROVIDERS.join(", ")
            )));
        }
    }
    Ok(())
}

fn read_json_input(source: &str) -> Result<String, CliError> {
    if source == "-" {
        let mut buf = String::new();
        io::stdin()
            .take(2 * 1024 * 1024)
            .read_to_string(&mut buf)
            .map_err(|e| CliError::runtime(format!("读取标准输入失败：{e}")))?;
        Ok(buf)
    } else {
        let meta =
            fs::metadata(source).map_err(|e| CliError::runtime(format!("读取文件失败：{e}")))?;
        if meta.len() > 2 * 1024 * 1024 {
            return Err(CliError::usage("JSON 输入超过 2 MiB 上限"));
        }
        fs::read_to_string(source).map_err(|e| CliError::runtime(format!("读取文件失败：{e}")))
    }
}

fn parse_kv(raw: &str, label: &str) -> Result<(String, String), CliError> {
    let Some((k, v)) = raw.split_once('=') else {
        return Err(CliError::usage(format!(
            "{label} 参数必须为 KEY=VALUE 格式"
        )));
    };
    let key = k.trim();
    if key.is_empty() {
        return Err(CliError::usage(format!("{label} 键名不能为空")));
    }
    Ok((key.to_owned(), v.to_owned()))
}

fn find_item<'a>(lib: &'a McpLibrary, name: &str) -> Result<&'a McpLibraryItem, CliError> {
    lib.items
        .iter()
        .find(|i| i.name == name || i.key == name)
        .ok_or_else(|| CliError::not_found(format!("找不到 MCP 服务器：{name}")))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct McpListRow {
    name: String,
    transport: String,
    in_central: bool,
    enabled: bool,
    has_divergence: bool,
    deployed_to: Vec<String>,
    env_keys: Vec<String>,
    header_keys: Vec<String>,
    command: Option<String>,
    url: Option<String>,
}

pub fn run(json_mode: bool, tail: &[String]) -> Result<(), CliError> {
    let Some(sub) = tail.first().map(String::as_str) else {
        return Err(CliError::usage(
            "缺少 mcp 子命令（list|show|upsert|enable|disable|remove|import）",
        ));
    };
    let rest = &tail[1..];
    match sub {
        "list" => cmd_list(json_mode, rest),
        "show" => cmd_show(json_mode, rest),
        "upsert" => cmd_upsert(json_mode, rest),
        "enable" => cmd_toggle(json_mode, rest, true),
        "disable" => cmd_toggle(json_mode, rest, false),
        "remove" => cmd_remove(json_mode, rest),
        "import" => cmd_import(json_mode, rest),
        other => Err(CliError::usage(format!("未知 mcp 子命令：{other}"))),
    }
}

fn cmd_list(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &["provider", "profile"], &["include-secrets"])?;
    if !args.positionals.is_empty() {
        return Err(CliError::usage("mcp list 不接受位置参数"));
    }
    let provider_filter = args.opt("provider");
    if let Some(p) = provider_filter {
        validate_mcp_providers(&[p.to_owned()])?;
    }
    let include_secrets = args.has_flag("include-secrets");
    let lib = mcp::list_library(args.opt("profile"))?;
    let lib = if include_secrets {
        lib
    } else {
        mcp::redact_library(&lib)
    };

    if json_mode {
        let filtered_items: Vec<_> = lib
            .items
            .into_iter()
            .filter(|item| {
                provider_filter.is_none_or(|p| item.deployments.iter().any(|d| d.provider == p))
            })
            .collect();
        let payload = McpLibrary {
            central_path: lib.central_path,
            items: filtered_items,
            providers: lib.providers,
        };
        return print_ok(true, &payload, |_| {});
    }

    let rows: Vec<McpListRow> = lib
        .items
        .into_iter()
        .filter(|item| {
            provider_filter.is_none_or(|p| item.deployments.iter().any(|d| d.provider == p))
        })
        .map(|item| {
            let mut deployed_to: Vec<String> = item
                .deployments
                .iter()
                .filter(|d| d.enabled)
                .map(|d| d.provider.clone())
                .collect();
            deployed_to.sort();
            deployed_to.dedup();
            McpListRow {
                name: item.name,
                transport: item.canonical.transport,
                in_central: item.in_central,
                enabled: item.enabled,
                has_divergence: item.has_divergence,
                deployed_to,
                env_keys: item.canonical.env.keys().cloned().collect(),
                header_keys: item.canonical.headers.keys().cloned().collect(),
                command: item.canonical.command,
                url: item.canonical.url,
            }
        })
        .collect();
    print_ok(false, &rows, |list| {
        if list.is_empty() {
            println!("（没有匹配的 MCP 服务器）");
            return;
        }
        for r in list {
            let agents = if r.deployed_to.is_empty() {
                "-".to_owned()
            } else {
                r.deployed_to.join(",")
            };
            let central = if r.in_central { "central" } else { "local" };
            let div = if r.has_divergence { " [diverged]" } else { "" };
            println!(
                "{:<24} {:<6} {:<7} agents={}{div}",
                r.name, r.transport, central, agents
            );
        }
    })
}

fn cmd_show(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &["provider", "profile"], &["include-secrets"])?;
    let [name] = args.positionals.as_slice() else {
        return Err(CliError::usage(
            "用法：tokenscope-cli mcp show <name> [--provider P] [--include-secrets]",
        ));
    };
    let provider_filter = args.opt("provider");
    if let Some(p) = provider_filter {
        validate_mcp_providers(&[p.to_owned()])?;
    }
    let include_secrets = args.has_flag("include-secrets");
    let lib = mcp::list_library(args.opt("profile"))?;
    let lib = if include_secrets {
        lib
    } else {
        mcp::redact_library(&lib)
    };
    let item = find_item(&lib, name)?;
    if let Some(p) = provider_filter {
        let dep = item
            .deployments
            .iter()
            .find(|d| d.provider == p)
            .ok_or_else(|| CliError::not_found(format!("{name} 未部署到 {p}")))?;
        return print_ok(json_mode, dep, |d| {
            println!(
                "{} @ {} [{}]",
                d.name,
                d.provider,
                if d.enabled { "enabled" } else { "disabled" }
            );
            println!("  transport: {}", d.transport);
            if let Some(cmd) = &d.entry.command {
                println!("  command:   {} {}", cmd, d.entry.args.join(" "));
            }
            if let Some(url) = &d.entry.url {
                println!("  url:       {url}");
            }
            if !d.entry.env.is_empty() {
                println!(
                    "  env:       {}",
                    d.entry.env.keys().cloned().collect::<Vec<_>>().join(", ")
                );
            }
            if !d.entry.headers.is_empty() {
                println!(
                    "  headers:   {}",
                    d.entry
                        .headers
                        .keys()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
        });
    }
    print_ok(json_mode, item, |i| {
        println!(
            "{} [{}]",
            i.name,
            if i.in_central {
                "central"
            } else {
                "provider-only"
            }
        );
        println!("  transport: {}", i.canonical.transport);
        if let Some(cmd) = &i.canonical.command {
            println!("  command:   {} {}", cmd, i.canonical.args.join(" "));
        }
        if let Some(url) = &i.canonical.url {
            println!("  url:       {url}");
        }
        if !i.canonical.env.is_empty() {
            println!(
                "  env keys:  {}",
                i.canonical
                    .env
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if !i.canonical.headers.is_empty() {
            println!(
                "  headers:   {}",
                i.canonical
                    .headers
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        for d in &i.deployments {
            let state = if d.enabled { "on" } else { "off" };
            let diff = if d.differs_from_canonical {
                " (diff)"
            } else {
                ""
            };
            println!(
                "    - {:<15} {:<3} {}{diff}",
                d.provider, state, d.transport
            );
        }
    })
}

fn cmd_upsert(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(
        raw,
        &[
            "from-json",
            "transport",
            "command",
            "arg",
            "url",
            "cwd",
            "env",
            "header",
            "agent",
            "provider-override",
            "rename-from",
            "profile",
        ],
        &["disabled", "no-central", "include-secrets"],
    )?;
    let [name] = args.positionals.as_slice() else {
        return Err(CliError::usage(
            "用法：tokenscope-cli mcp upsert <name> (--from-json <file|-> | --transport stdio|http|sse ...) [--agent A]... [--provider-override P] [--no-central]",
        ));
    };
    let agents = args.opts("agent");
    validate_mcp_providers(agents)?;
    let provider_override = args.opt("provider-override");
    if args.has_flag("no-central") && agents.is_empty() && provider_override.is_none() {
        return Err(CliError::usage(
            "--no-central 需要 --agent 或 --provider-override",
        ));
    }
    if let Some(p) = provider_override {
        validate_mcp_providers(&[p.to_owned()])?;
    }
    let profile = args.opt("profile");
    let include_secrets = args.has_flag("include-secrets");

    let entry = if let Some(src) = args.opt("from-json") {
        let raw_json = read_json_input(src)?;
        let mut parsed = mcp::parse_json_entries(&raw_json)?;
        let mut item = match parsed.len() {
            1 => parsed.pop().unwrap(),
            0 => return Err(CliError::usage("JSON 中未包含 MCP 服务器定义")),
            _ => parsed
                .into_iter()
                .find(|e| e.name == *name)
                .ok_or_else(|| CliError::usage("JSON 包含多个 MCP 服务器，且没有匹配名称的条目"))?,
        };
        item.name = name.clone();
        item
    } else {
        let transport = args
            .opt("transport")
            .ok_or_else(|| {
                CliError::usage("缺少 --transport stdio|http|sse（或改用 --from-json）")
            })?
            .to_ascii_lowercase();
        let command = args.opt("command").map(str::to_owned);
        let url = args.opt("url").map(str::to_owned);
        if transport == "stdio" && command.is_none() {
            return Err(CliError::usage("stdio 传输方式必须指定 --command"));
        }
        if matches!(transport.as_str(), "http" | "sse") && url.is_none() {
            return Err(CliError::usage(format!(
                "{transport} 传输方式必须指定 --url"
            )));
        }
        let mut env = BTreeMap::new();
        for kv in args.opts("env") {
            let (k, v) = parse_kv(kv, "--env")?;
            env.insert(k, v);
        }
        let mut headers = BTreeMap::new();
        for kv in args.opts("header") {
            let (k, v) = parse_kv(kv, "--header")?;
            headers.insert(k, v);
        }
        McpServerEntry {
            name: name.clone(),
            transport,
            command,
            args: args.opts("arg").to_vec(),
            url,
            env,
            headers,
            cwd: args.opt("cwd").map(str::to_owned),
            enabled: !args.has_flag("disabled"),
            has_extra_fields: false,
        }
    };

    let original_name = args.opt("rename-from").or(Some(name.as_str()));
    let lib = if let Some(provider) = provider_override {
        mcp::save_provider_server(provider, original_name, entry, profile)?
    } else {
        let save_to_central = !args.has_flag("no-central");
        mcp::save_library_server(
            original_name,
            entry,
            agents,
            &[],
            None,
            profile,
            save_to_central,
        )?
    };
    let lib = if include_secrets {
        lib
    } else {
        mcp::redact_library(&lib)
    };
    let item = find_item(&lib, name)?;
    print_ok(json_mode, item, |i| {
        println!("已保存 MCP 服务器：{}", i.name);
    })
}

fn cmd_toggle(json_mode: bool, raw: &[String], enabled: bool) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &["agent", "profile"], &["all", "include-secrets"])?;
    let [name] = args.positionals.as_slice() else {
        return Err(CliError::usage(format!(
            "用法：tokenscope-cli mcp {} <name> (--agent A... | --all)",
            if enabled { "enable" } else { "disable" }
        )));
    };
    let agents = args.opts("agent");
    let all = args.has_flag("all");
    if all && !agents.is_empty() {
        return Err(CliError::usage("不能同时传 --agent 和 --all"));
    }
    if !all && agents.is_empty() {
        return Err(CliError::usage("请指定至少一个 --agent 或传 --all"));
    }
    validate_mcp_providers(agents)?;
    let profile = args.opt("profile");
    let include_secrets = args.has_flag("include-secrets");

    let current = mcp::list_library(profile)?;
    let existing = find_item(&current, name)?;
    let source_entry = existing.canonical.clone();
    let name = existing.name.clone();

    let updated = if all {
        let targets: Vec<String> = current
            .providers
            .iter()
            .filter(|p| p.installed && p.ready)
            .map(|p| p.provider.clone())
            .collect();
        mcp::set_all_enabled(&name, source_entry, &targets, profile, enabled)?
    } else {
        let mut last = current;
        for agent in agents {
            last = mcp::set_provider_enabled(&name, source_entry.clone(), agent, profile, enabled)?;
        }
        last
    };
    let updated = if include_secrets {
        updated
    } else {
        mcp::redact_library(&updated)
    };
    let item = find_item(&updated, &name)?;
    print_ok(json_mode, item, |i| {
        println!(
            "已{} MCP 服务器：{}",
            if enabled { "启用" } else { "停用" },
            i.name
        );
    })
}

fn cmd_remove(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(
        raw,
        &["agent", "profile"],
        &["delete-central", "dry-run", "yes", "include-secrets"],
    )?;
    let [name] = args.positionals.as_slice() else {
        return Err(CliError::usage(
            "用法：tokenscope-cli mcp remove <name> [--agent A]... [--delete-central] [--dry-run] [--yes]",
        ));
    };
    let agents = args.opts("agent");
    validate_mcp_providers(agents)?;
    let delete_central = args.has_flag("delete-central");
    let profile = args.opt("profile");
    let include_secrets = args.has_flag("include-secrets");

    let current = mcp::list_library(profile)?;
    let existing = find_item(&current, name)?;
    let name = &existing.name;
    let target_providers: Vec<String> = if agents.is_empty() {
        existing
            .deployments
            .iter()
            .map(|d| d.provider.clone())
            .collect()
    } else {
        agents.to_vec()
    };

    let scope = json!({
        "name": name,
        "providers": target_providers,
        "deleteCentral": delete_central,
    });
    if args.has_flag("dry-run") {
        return print_ok(
            json_mode,
            &json!({ "dryRun": true, "scope": scope }),
            |_| {
                println!(
                    "将移除 MCP（dry-run）：{name} (providers: {}, central: {delete_central})",
                    target_providers.join(", ")
                );
            },
        );
    }
    if !args.has_flag("yes") {
        return Err(CliError::confirm_required(
            "移除 MCP 配置需要显式传 --yes（建议先 --dry-run 预览）",
        )
        .with_details(scope));
    }

    let updated = mcp::delete_library_server(name, agents, profile, delete_central)?;
    let updated = if include_secrets {
        updated
    } else {
        mcp::redact_library(&updated)
    };
    print_ok(
        json_mode,
        &json!({ "removed": scope, "remainingCount": updated.items.len() }),
        |_| {
            println!("已移除 MCP 服务器：{name}");
        },
    )
}

fn cmd_import(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(
        raw,
        &["agent", "profile"],
        &["no-central", "overwrite", "include-secrets"],
    )?;
    let [source] = args.positionals.as_slice() else {
        return Err(CliError::usage(
            "用法：tokenscope-cli mcp import <file|-> [--agent A]... [--no-central] [--overwrite]",
        ));
    };
    let agents = args.opts("agent");
    validate_mcp_providers(agents)?;
    let include_secrets = args.has_flag("include-secrets");
    if args.has_flag("no-central") && agents.is_empty() {
        return Err(CliError::usage("--no-central 需要至少一个 --agent"));
    }
    let raw_json = read_json_input(source)?;
    let entries = mcp::parse_json_entries(&raw_json)?;
    if entries.is_empty() {
        return Err(CliError::usage("JSON 中没有可导入的 MCP 服务器"));
    }
    let result = mcp::import_library_batch(
        entries,
        agents,
        args.opt("profile"),
        !args.has_flag("no-central"),
        args.has_flag("overwrite"),
    )?;
    let result = if include_secrets {
        result
    } else {
        mcp::redact_batch_import_result(&result)
    };
    print_ok(json_mode, &result, |r| {
        println!(
            "导入完成：成功 {}（{}），跳过 {}（{}）",
            r.imported_names.len(),
            r.imported_names.join(", "),
            r.skipped_names.len(),
            r.skipped_names.join(", ")
        );
    })
}
