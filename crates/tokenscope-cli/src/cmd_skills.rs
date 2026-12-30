use crate::{
    args::ParsedArgs,
    output::{print_ok, CliError},
};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use tokenscope_config::{
    agent_customizations::{
        is_link,
        library::{
            self,
            manifest::{self, SkillPreset},
            removal, SkillLibraryItem,
        },
        roots, valid_skill_name, CustomizationId,
    },
    default_presets_path, default_summary_cache_dir, load_default_update_network_config,
    skill_sources,
};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn load_items(include_summary: bool) -> Result<Vec<SkillLibraryItem>, CliError> {
    let cache = include_summary.then(default_summary_cache_dir).flatten();
    let lib = library::build_skill_library(cache.as_deref())?;
    Ok(lib.items)
}

fn resolve_item<'a>(
    items: &'a [SkillLibraryItem],
    name_or_key: &str,
) -> Result<&'a SkillLibraryItem, CliError> {
    if let Some(item) = items
        .iter()
        .find(|i| i.key == name_or_key && !i.builtin)
        .or_else(|| items.iter().find(|i| i.key == name_or_key))
    {
        return Ok(item);
    }
    let user_matches: Vec<_> = items
        .iter()
        .filter(|i| !i.builtin && i.name == name_or_key)
        .collect();
    if user_matches.len() == 1 {
        return Ok(user_matches[0]);
    }
    let ci_matches: Vec<_> = items
        .iter()
        .filter(|i| !i.builtin && i.name.eq_ignore_ascii_case(name_or_key))
        .collect();
    if ci_matches.len() == 1 {
        return Ok(ci_matches[0]);
    }
    let any_matches: Vec<_> = items
        .iter()
        .filter(|i| i.name == name_or_key || i.name.eq_ignore_ascii_case(name_or_key))
        .collect();
    if any_matches.len() == 1 {
        return Ok(any_matches[0]);
    }
    if user_matches.len() > 1 || any_matches.len() > 1 {
        return Err(CliError::usage(format!(
            "技能名称不唯一：{name_or_key}，请使用完整 key"
        )));
    }
    Err(CliError::not_found(format!("找不到技能：{name_or_key}")))
}

fn is_local_source_ref(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    raw.starts_with("./")
        || raw.starts_with("../")
        || raw.starts_with(".\\")
        || raw.starts_with("..\\")
        || raw.starts_with('/')
        || raw.starts_with('\\')
        || raw.starts_with("~/")
        || raw.starts_with("~\\")
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/'))
}

fn validate_sync_mode(mode: &str) -> Result<&str, CliError> {
    match mode {
        "link" | "copy" => Ok(mode),
        other => Err(CliError::usage(format!(
            "不支持的同步模式：{other}（仅支持 link 或 copy）"
        ))),
    }
}

fn validate_skill_providers(providers: &[String]) -> Result<(), CliError> {
    for p in providers {
        if !library::PROVIDERS.contains(&p.as_str()) {
            return Err(CliError::usage(format!(
                "不支持的技能 Agent：{p}（支持：{}）",
                library::PROVIDERS.join(", ")
            )));
        }
    }
    Ok(())
}

fn check_deploy_conflicts(skill_name: &str, providers: &[String]) -> Result<(), CliError> {
    let mut conflicts = Vec::new();
    for provider in providers {
        let Ok(provider_roots) = roots(provider) else {
            continue;
        };
        for root in provider_roots
            .into_iter()
            .filter(|r| r.kind == "skill" && !r.is_builtin())
        {
            let target = root.path.join(skill_name);
            let Ok(meta) = fs::symlink_metadata(&target) else {
                continue;
            };
            if is_link(&target) && !target.exists() {
                continue;
            }
            if meta.is_dir()
                && (target.join("SKILL.md").is_file() || target.join("SKILL.md.disabled").is_file())
            {
                continue;
            }
            conflicts.push(json!({
                "provider": provider,
                "path": tokenscope_config::agent_customizations::display_path(&target),
                "reason": "exists and is not a skill directory"
            }));
        }
    }
    if !conflicts.is_empty() {
        return Err(CliError::conflict(format!(
            "拒绝部署 {}：目标位置存在 {} 个非技能文件/目录冲突",
            skill_name,
            conflicts.len()
        ))
        .with_details(json!({ "conflicts": conflicts })));
    }
    Ok(())
}

fn require_presets_path() -> Result<std::path::PathBuf, CliError> {
    default_presets_path().ok_or_else(|| CliError::runtime("无法确定场景预设配置文件路径"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SkillSummaryRow {
    key: String,
    name: String,
    builtin: bool,
    enabled: bool,
    source_type: String,
    source_group: String,
    bound: bool,
    deployed_to: Vec<String>,
    tags: Vec<String>,
    total_tokens: usize,
    diagnostics_count: usize,
    description: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SkillStatusRow {
    key: String,
    name: String,
    builtin: bool,
    path: String,
    source_type: String,
    resolved_url: Option<String>,
    subpath: Option<String>,
    revision: Option<String>,
    deployments: Vec<SkillDeployStatus>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SkillDeployStatus {
    provider: String,
    root: String,
    enabled: bool,
    linked: bool,
    sync_mode: String,
    path: String,
}

pub fn run(json_mode: bool, tail: &[String]) -> Result<(), CliError> {
    let Some(sub) = tail.first().map(String::as_str) else {
        return Err(CliError::usage(
            "缺少 skills 子命令（list|show|status|inspect|install|check|update|detect-source|bind-source|deploy|undeploy|remove|trash|presets|manifest）",
        ));
    };
    let rest = &tail[1..];
    match sub {
        "list" => cmd_list(json_mode, rest),
        "show" => cmd_show(json_mode, rest),
        "status" => cmd_status(json_mode, rest),
        "inspect" => cmd_inspect(json_mode, rest),
        "install" => cmd_install(json_mode, rest),
        "check" => cmd_check(json_mode, rest),
        "update" => cmd_update(json_mode, rest),
        "detect-source" => cmd_detect_source(json_mode, rest),
        "bind-source" => cmd_bind_source(json_mode, rest),
        "deploy" => cmd_deploy(json_mode, rest),
        "undeploy" => cmd_undeploy(json_mode, rest),
        "remove" => cmd_remove(json_mode, rest),
        "trash" => cmd_trash(json_mode, rest),
        "presets" => cmd_presets(json_mode, rest),
        "manifest" => cmd_manifest(json_mode, rest),
        other => Err(CliError::usage(format!("未知 skills 子命令：{other}"))),
    }
}

fn cmd_list(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(
        raw,
        &["provider", "source-type", "tag"],
        &["enabled-only", "include-builtin"],
    )?;
    if !args.positionals.is_empty() {
        return Err(CliError::usage("skills list 不接受位置参数"));
    }
    let provider_filter = args.opt("provider");
    if let Some(p) = provider_filter {
        validate_skill_providers(&[p.to_owned()])?;
    }
    let source_type_filter = args.opt("source-type");
    let tag_filter = args.opt("tag");
    let enabled_only = args.has_flag("enabled-only");
    let include_builtin = args.has_flag("include-builtin");

    let items = load_items(true)?;
    let rows: Vec<SkillSummaryRow> = items
        .into_iter()
        .filter(|i| include_builtin || !i.builtin)
        .filter(|i| !enabled_only || i.enabled)
        .filter(|i| {
            provider_filter
                .is_none_or(|p| i.deployments.iter().any(|d| d.provider == p && d.enabled))
        })
        .filter(|i| source_type_filter.is_none_or(|t| i.source.source_type == t))
        .filter(|i| {
            tag_filter.is_none_or(|tag| {
                i.frontmatter_meta
                    .tags
                    .iter()
                    .any(|t| t.eq_ignore_ascii_case(tag))
            })
        })
        .map(|i| {
            let mut deployed_to: Vec<String> = i
                .deployments
                .iter()
                .filter(|d| d.enabled)
                .map(|d| d.provider.clone())
                .collect();
            deployed_to.sort();
            deployed_to.dedup();
            SkillSummaryRow {
                key: i.key,
                name: i.name,
                builtin: i.builtin,
                enabled: i.enabled,
                bound: i.source.resolved_url.is_some() && i.source.revision.is_some(),
                source_type: i.source.source_type,
                source_group: i.source.source_group,
                deployed_to,
                tags: i.frontmatter_meta.tags,
                total_tokens: i.token_estimate.total_tokens,
                diagnostics_count: i.diagnostics.len(),
                description: i.description,
            }
        })
        .collect();

    print_ok(json_mode, &rows, |list| {
        if list.is_empty() {
            println!("（没有匹配的技能）");
            return;
        }
        for s in list {
            let agents = if s.deployed_to.is_empty() {
                "-".to_owned()
            } else {
                s.deployed_to.join(",")
            };
            let bound = if s.bound { "bound" } else { "unbound" };
            println!(
                "{:<30} {:<10} {:<7} agents={}",
                s.name, s.source_type, bound, agents
            );
        }
    })
}

fn cmd_show(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &[], &[])?;
    let [name] = args.positionals.as_slice() else {
        return Err(CliError::usage("用法：tokenscope-cli skills show <name>"));
    };
    let items = load_items(true)?;
    let item = resolve_item(&items, name)?;
    print_ok(json_mode, item, |s| {
        println!("{} ({})", s.name, s.key);
        println!("  路径:   {}", s.path);
        println!(
            "  来源:   {} / {}",
            s.source.source_type, s.source.source_group
        );
        if let Some(url) = &s.source.resolved_url {
            println!("  仓库:   {url}");
        }
        if let Some(rev) = &s.source.revision {
            println!("  版本:   {rev}");
        }
        println!("  估算:   {} tokens", s.token_estimate.total_tokens);
        println!("  部署:   {}", s.deployments.len());
        for d in &s.deployments {
            let state = if d.enabled { "enabled" } else { "disabled" };
            println!(
                "    - {:<12} {:<8} {} ({})",
                d.provider, state, d.sync_mode, d.path
            );
        }
    })
}

fn cmd_status(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &[], &[])?;
    let [name] = args.positionals.as_slice() else {
        return Err(CliError::usage("用法：tokenscope-cli skills status <name>"));
    };
    let items = load_items(false)?;
    let item = resolve_item(&items, name)?;
    let status = SkillStatusRow {
        key: item.key.clone(),
        name: item.name.clone(),
        builtin: item.builtin,
        path: item.path.clone(),
        source_type: item.source.source_type.clone(),
        resolved_url: item.source.resolved_url.clone(),
        subpath: item.source.subpath.clone(),
        revision: item.source.revision.clone(),
        deployments: item
            .deployments
            .iter()
            .map(|d| SkillDeployStatus {
                provider: d.provider.clone(),
                root: d.root.clone(),
                enabled: d.enabled,
                linked: d.linked,
                sync_mode: d.sync_mode.clone(),
                path: d.path.clone(),
            })
            .collect(),
    };
    print_ok(json_mode, &status, |s| {
        println!("{} [{}]", s.name, s.source_type);
        for d in &s.deployments {
            let state = if d.enabled { "on" } else { "off" };
            println!(
                "  {:<12} {:<3} {:<4} {}",
                d.provider, state, d.sync_mode, d.path
            );
        }
    })
}

fn cmd_inspect(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &[], &[])?;
    let [source] = args.positionals.as_slice() else {
        return Err(CliError::usage(
            "用法：tokenscope-cli skills inspect <source>",
        ));
    };
    let proxy = load_default_update_network_config();
    let inspection = skill_sources::inspect(source, Some(&proxy))?;
    print_ok(json_mode, &inspection, |ins| {
        println!("来源: {} @ {}", ins.source.url, ins.revision);
        for c in &ins.candidates {
            println!("  - {} ({})", c.name, c.path);
        }
    })
}

fn cmd_install(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &["name", "skill-path", "agent", "mode"], &["local"])?;
    let [source_ref] = args.positionals.as_slice() else {
        return Err(CliError::usage(
            "用法：tokenscope-cli skills install <source> [--name N] [--skill-path P] [--agent A]... [--mode link|copy] [--local]",
        ));
    };
    let agents = args.opts("agent");
    validate_skill_providers(agents)?;
    let mode = validate_sync_mode(args.opt("mode").unwrap_or("link"))?;

    if args.has_flag("local") || is_local_source_ref(source_ref) {
        let local_name = match args.opt("name") {
            Some(n) => n.to_owned(),
            None => Path::new(source_ref)
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_owned)
                .ok_or_else(|| CliError::usage("无法从本地路径推导技能名称，请传 --name"))?,
        };
        if !valid_skill_name(&local_name) {
            return Err(CliError::usage(format!("无效的技能名称：{local_name}")));
        }
        if !agents.is_empty() {
            check_deploy_conflicts(&local_name, agents)?;
        }
        skill_sources::import_local(source_ref, &local_name)?;
        let lib_id = CustomizationId {
            provider: "library".into(),
            root: "tokenscope-skills".into(),
            name: local_name.clone(),
        };
        for agent in agents {
            library::set_skill_provider_enabled(&lib_id, agent, true, mode)?;
        }
        let payload = json!({
            "kind": "local",
            "name": local_name,
            "deployedTo": agents,
            "syncMode": mode,
        });
        return print_ok(json_mode, &payload, |_| {
            println!("已导入本地技能：{local_name}");
            if !agents.is_empty() {
                println!("  已部署到：{}", agents.join(", "));
            }
        });
    }

    let proxy = load_default_update_network_config();
    let inspection = skill_sources::inspect(source_ref, Some(&proxy))?;
    let selected = if let Some(want_path) = args.opt("skill-path") {
        inspection
            .candidates
            .iter()
            .find(|c| c.path == want_path)
            .cloned()
            .ok_or_else(|| CliError::not_found(format!("来源中找不到候选路径：{want_path}")))?
    } else if inspection.candidates.len() == 1 {
        inspection.candidates[0].clone()
    } else {
        return Err(CliError::usage("来源包含多个候选技能，请指定 --skill-path")
            .with_code("AMBIGUOUS_CANDIDATE")
            .with_details(json!({ "candidates": inspection.candidates })));
    };

    let install_name = args
        .opt("name")
        .map(str::to_owned)
        .unwrap_or_else(|| selected.name.clone());
    if !valid_skill_name(&install_name) {
        return Err(CliError::usage(format!(
            "无效的技能名称：{install_name}；请通过 --name 指定合法名称"
        )));
    }
    if !agents.is_empty() {
        check_deploy_conflicts(&install_name, agents)?;
    }

    let id = CustomizationId {
        provider: "library".into(),
        root: "tokenscope-skills".into(),
        name: install_name.clone(),
    };
    let mut sync_modes = HashMap::new();
    for a in agents {
        sync_modes.insert(a.clone(), mode.to_owned());
    }
    let targets = (!agents.is_empty()).then_some(agents);
    skill_sources::install_source(
        &id,
        inspection.source.clone(),
        &inspection.revision,
        &selected.path,
        targets,
        Some(&sync_modes),
        Some(&proxy),
    )?;
    let payload = json!({
        "kind": "remote",
        "name": install_name,
        "source": inspection.source.url,
        "skillPath": selected.path,
        "revision": inspection.revision,
        "deployedTo": agents,
        "syncMode": mode,
    });
    print_ok(json_mode, &payload, |_| {
        println!("已安装技能：{install_name} ({})", inspection.revision);
        if !agents.is_empty() {
            println!("  已部署到：{}", agents.join(", "));
        }
    })
}

fn resolve_target_items<'a>(
    items: &'a [SkillLibraryItem],
    names: &[String],
    all: bool,
) -> Result<Vec<&'a SkillLibraryItem>, CliError> {
    if all && !names.is_empty() {
        return Err(CliError::usage("不能同时指定技能名称和 --all"));
    }
    if all {
        return Ok(items.iter().filter(|i| !i.builtin).collect());
    }
    if names.is_empty() {
        return Err(CliError::usage("请指定技能名称或传 --all"));
    }
    names.iter().map(|n| resolve_item(items, n)).collect()
}

fn cmd_check(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &[], &["all"])?;
    let items = load_items(false)?;
    let targets = resolve_target_items(
        &items,
        &args.positionals,
        args.has_flag("all") || args.positionals.is_empty(),
    )?;
    let ids: Vec<CustomizationId> = targets.iter().map(|i| i.primary_id.clone()).collect();
    let proxy = load_default_update_network_config();
    let results = skill_sources::check_batch(&ids, Some(&proxy));

    let rows: Vec<_> = targets
        .iter()
        .zip(results)
        .map(|(item, res)| match res {
            Ok(info) => json!({
                "key": item.key,
                "name": item.name,
                "ok": true,
                "info": info,
            }),
            Err(err) => json!({
                "key": item.key,
                "name": item.name,
                "ok": false,
                "error": err,
            }),
        })
        .collect();

    print_ok(json_mode, &rows, |list| {
        for r in list {
            let name = r["name"].as_str().unwrap_or("?");
            if r["ok"].as_bool() == Some(true) {
                let status = r["info"]["status"].as_str().unwrap_or("?");
                let detail = r["info"]["detail"].as_str().unwrap_or("");
                println!("{:<30} {:<16} {}", name, status, detail);
            } else {
                println!(
                    "{:<30} error            {}",
                    name,
                    r["error"].as_str().unwrap_or("")
                );
            }
        }
    })
}

fn cmd_update(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &[], &["all"])?;
    let items = load_items(false)?;
    let all = args.has_flag("all");
    let mut targets = resolve_target_items(&items, &args.positionals, all)?;
    if all {
        targets.retain(|item| item.source.source_type == "git");
    }
    let proxy = load_default_update_network_config();

    let mut rows = Vec::with_capacity(targets.len());
    let mut failed = 0usize;
    for item in targets {
        match skill_sources::update(&item.primary_id, Some(&proxy)) {
            Ok(outcome) => rows.push(json!({
                "key": item.key,
                "name": item.name,
                "ok": true,
                "refreshed": outcome.updated_at_ms.is_some(),
                "detail": outcome.detail,
                "updatedAtMs": outcome.updated_at_ms,
            })),
            Err(err) => {
                failed += 1;
                rows.push(json!({
                    "key": item.key,
                    "name": item.name,
                    "ok": false,
                    "error": err,
                }));
            }
        }
    }

    if failed > 0 {
        let errors = rows
            .iter()
            .filter_map(|row| {
                Some(format!(
                    "{}: {}",
                    row["name"].as_str()?,
                    row["error"].as_str()?
                ))
            })
            .collect::<Vec<_>>()
            .join("；");
        return Err(
            CliError::runtime(format!("{failed} 个技能更新失败：{errors}"))
                .with_details(json!({ "results": rows })),
        );
    }
    print_ok(json_mode, &rows, |list| {
        for r in list {
            let name = r["name"].as_str().unwrap_or("?");
            if r["ok"].as_bool() == Some(true) {
                let flag = if r["refreshed"].as_bool() == Some(true) {
                    "updated"
                } else {
                    "current"
                };
                println!(
                    "{:<30} {:<8} {}",
                    name,
                    flag,
                    r["detail"].as_str().unwrap_or("")
                );
            } else {
                println!(
                    "{:<30} failed   {}",
                    name,
                    r["error"].as_str().unwrap_or("")
                );
            }
        }
    })
}

fn cmd_detect_source(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &[], &["all"])?;
    let items = load_items(false)?;
    let targets = resolve_target_items(
        &items,
        &args.positionals,
        args.has_flag("all") || args.positionals.is_empty(),
    )?;
    let ids: Vec<CustomizationId> = targets.iter().map(|i| i.primary_id.clone()).collect();
    let proxy = load_default_update_network_config();
    let detected = skill_sources::detect_sources_batch(&ids, Some(&proxy));
    print_ok(json_mode, &detected, |list| {
        for d in list {
            if let Some(src) = &d.detected_source {
                println!(
                    "{:<30} {} ({})",
                    d.id.name,
                    src,
                    d.detected_via.as_deref().unwrap_or("-")
                );
            } else if let Some(err) = &d.error {
                println!("{:<30} error: {}", d.id.name, err);
            } else {
                println!("{:<30} (not detected)", d.id.name);
            }
        }
    })
}

fn cmd_bind_source(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &["candidate-path"], &[])?;
    let [name, source_input] = args.positionals.as_slice() else {
        return Err(CliError::usage(
            "用法：tokenscope-cli skills bind-source <name> <source> [--candidate-path P]",
        ));
    };
    let items = load_items(false)?;
    let item = resolve_item(&items, name)?;
    let proxy = load_default_update_network_config();
    let info = skill_sources::adopt_source(
        &item.primary_id,
        source_input,
        args.opt("candidate-path"),
        Some(&proxy),
    )?;
    print_ok(json_mode, &info, |i| {
        println!(
            "已绑定 {} -> {} ({})",
            item.name,
            i.source.as_deref().unwrap_or(source_input),
            i.status
        );
    })
}

fn cmd_deploy(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &["agent", "mode"], &[])?;
    let agents = args.opts("agent");
    if agents.is_empty() {
        return Err(CliError::usage(
            "skills deploy 至少需要一个 --agent <provider>",
        ));
    }
    if args.positionals.is_empty() {
        return Err(CliError::usage(
            "用法：tokenscope-cli skills deploy <name>... --agent A [--mode link|copy]",
        ));
    }
    validate_skill_providers(agents)?;
    let mode = validate_sync_mode(args.opt("mode").unwrap_or("link"))?;

    let items = load_items(false)?;
    let selected: Vec<_> = args
        .positionals
        .iter()
        .map(|n| resolve_item(&items, n))
        .collect::<Result<_, _>>()?;
    for item in &selected {
        check_deploy_conflicts(&item.name, agents)?;
    }

    let mut applied = Vec::new();
    for item in selected {
        for agent in agents {
            let enabled = library::set_skill_provider_enabled(&item.primary_id, agent, true, mode)?;
            applied.push(json!({
                "key": item.key,
                "name": item.name,
                "provider": agent,
                "enabled": enabled,
                "syncMode": mode,
            }));
        }
    }
    print_ok(json_mode, &applied, |rows| {
        for r in rows {
            println!(
                "已部署 {} -> {} ({})",
                r["name"].as_str().unwrap_or(""),
                r["provider"].as_str().unwrap_or(""),
                r["syncMode"].as_str().unwrap_or("")
            );
        }
    })
}

fn cmd_undeploy(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &["agent"], &[])?;
    let agents = args.opts("agent");
    if agents.is_empty() {
        return Err(CliError::usage(
            "skills undeploy 至少需要一个 --agent <provider>",
        ));
    }
    if args.positionals.is_empty() {
        return Err(CliError::usage(
            "用法：tokenscope-cli skills undeploy <name>... --agent A",
        ));
    }
    validate_skill_providers(agents)?;

    let items = load_items(false)?;
    let selected: Vec<_> = args
        .positionals
        .iter()
        .map(|n| resolve_item(&items, n))
        .collect::<Result<_, _>>()?;
    let mut applied = Vec::new();
    for item in selected {
        for agent in agents {
            let enabled =
                library::set_skill_provider_enabled(&item.primary_id, agent, false, "link")?;
            applied.push(json!({
                "key": item.key,
                "name": item.name,
                "provider": agent,
                "enabled": enabled,
            }));
        }
    }
    print_ok(json_mode, &applied, |rows| {
        for r in rows {
            println!(
                "已停用 {} @ {}",
                r["name"].as_str().unwrap_or(""),
                r["provider"].as_str().unwrap_or("")
            );
        }
    })
}

fn cmd_remove(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let args = ParsedArgs::parse(raw, &[], &["dry-run", "yes"])?;
    let [name] = args.positionals.as_slice() else {
        return Err(CliError::usage(
            "用法：tokenscope-cli skills remove <name> [--dry-run] [--yes]",
        ));
    };
    let items = load_items(false)?;
    let item = resolve_item(&items, name)?;
    if item.builtin {
        return Err(CliError::usage("内置技能不可删除"));
    }
    let paths = removal::preview_removal(&item.key)?;
    if args.has_flag("dry-run") {
        let payload = json!({ "key": item.key, "name": item.name, "dryRun": true, "paths": paths });
        return print_ok(json_mode, &payload, |_| {
            println!("将移入回收站（dry-run）：{}", item.name);
            for p in &paths {
                println!("  - {p}");
            }
        });
    }
    if !args.has_flag("yes") {
        return Err(CliError::confirm_required(
            "移入回收站需要显式传 --yes（建议先 --dry-run 预览）",
        )
        .with_details(json!({ "key": item.key, "paths": paths })));
    }
    let backups = removal::delete_skill(&item.key, &paths)?;
    let payload = json!({ "key": item.key, "name": item.name, "removedPaths": paths, "backupPaths": backups });
    print_ok(json_mode, &payload, |_| {
        println!("已将 {} 移入回收站（{} 处）", item.name, backups.len());
    })
}

fn cmd_trash(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let Some(sub) = raw.first().map(String::as_str) else {
        return Err(CliError::usage(
            "用法：tokenscope-cli skills trash <list|restore|purge>",
        ));
    };
    let tail = &raw[1..];
    match sub {
        "list" => {
            let _ = ParsedArgs::parse(tail, &[], &[])?;
            let entries = removal::list_trashed()?;
            print_ok(json_mode, &entries, |list| {
                if list.is_empty() {
                    println!("（回收站为空）");
                    return;
                }
                for e in list {
                    let conflict = if e.exists_conflict { " [conflict]" } else { "" };
                    println!("{}{conflict}  {}", e.skill_name, e.slot_path);
                }
            })
        }
        "restore" => {
            let args = ParsedArgs::parse(tail, &[], &[])?;
            let [slot] = args.positionals.as_slice() else {
                return Err(CliError::usage(
                    "用法：tokenscope-cli skills trash restore <slot-path>",
                ));
            };
            let restored = removal::restore_trashed(slot)?;
            let payload = json!({ "restoredPath": restored });
            print_ok(json_mode, &payload, |_| {
                println!("已恢复到：{restored}");
            })
        }
        "purge" => {
            let args = ParsedArgs::parse(tail, &[], &["yes"])?;
            let [slot] = args.positionals.as_slice() else {
                return Err(CliError::usage(
                    "用法：tokenscope-cli skills trash purge <slot-path> --yes",
                ));
            };
            if !args.has_flag("yes") {
                return Err(CliError::confirm_required(
                    "彻底清除回收站条目不可撤销，请传 --yes",
                ));
            }
            removal::purge_trashed(slot)?;
            let payload = json!({ "purgedSlot": slot });
            print_ok(json_mode, &payload, |_| {
                println!("已彻底清除：{slot}");
            })
        }
        other => Err(CliError::usage(format!("未知 trash 子命令：{other}"))),
    }
}

fn cmd_presets(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let Some(sub) = raw.first().map(String::as_str) else {
        return Err(CliError::usage(
            "用法：tokenscope-cli skills presets <list|save|delete|apply>",
        ));
    };
    let tail = &raw[1..];
    let path = require_presets_path()?;
    match sub {
        "list" => {
            let _ = ParsedArgs::parse(tail, &[], &[])?;
            let presets = manifest::load_presets(&path)?;
            print_ok(json_mode, &presets, |list| {
                if list.is_empty() {
                    println!("（暂无场景预设）");
                    return;
                }
                for p in list {
                    println!("{:<24} {} skills", p.name, p.enabled_matrix.len());
                }
            })
        }
        "save" => {
            let args = ParsedArgs::parse(tail, &[], &[])?;
            let [preset_name] = args.positionals.as_slice() else {
                return Err(CliError::usage(
                    "用法：tokenscope-cli skills presets save <preset-name>",
                ));
            };
            let trimmed = preset_name.trim();
            if trimmed.is_empty() {
                return Err(CliError::usage("预设名称不能为空"));
            }
            let items = load_items(false)?;
            let mut matrix = BTreeMap::new();
            for item in items.into_iter().filter(|i| !i.builtin) {
                let mut providers: Vec<String> = item
                    .deployments
                    .into_iter()
                    .filter(|d| d.enabled)
                    .map(|d| d.provider)
                    .collect();
                providers.sort();
                providers.dedup();
                matrix.insert(item.key, providers);
            }
            let _guard = manifest::lock_presets()?;
            let mut presets = manifest::load_presets(&path)?;
            let entry = SkillPreset {
                name: trimmed.to_owned(),
                enabled_matrix: matrix,
                updated_at_ms: now_ms(),
            };
            if let Some(slot) = presets.iter_mut().find(|p| p.name == trimmed) {
                *slot = entry.clone();
            } else {
                presets.push(entry.clone());
            }
            manifest::save_presets(&path, &presets)?;
            print_ok(json_mode, &entry, |p| {
                println!(
                    "已保存场景预设：{}（{} 个技能）",
                    p.name,
                    p.enabled_matrix.len()
                );
            })
        }
        "delete" => {
            let args = ParsedArgs::parse(tail, &[], &["yes"])?;
            let [preset_name] = args.positionals.as_slice() else {
                return Err(CliError::usage(
                    "用法：tokenscope-cli skills presets delete <preset-name> --yes",
                ));
            };
            if !args.has_flag("yes") {
                return Err(CliError::confirm_required("删除预设需要传 --yes"));
            }
            let _guard = manifest::lock_presets()?;
            let mut presets = manifest::load_presets(&path)?;
            let before = presets.len();
            presets.retain(|p| p.name != preset_name.as_str());
            if presets.len() == before {
                return Err(CliError::not_found(format!("找不到预设：{preset_name}")));
            }
            manifest::save_presets(&path, &presets)?;
            let payload = json!({ "deleted": preset_name });
            print_ok(json_mode, &payload, |_| {
                println!("已删除预设：{preset_name}");
            })
        }
        "apply" => {
            let args = ParsedArgs::parse(tail, &["mode"], &["dry-run"])?;
            let [preset_name] = args.positionals.as_slice() else {
                return Err(CliError::usage("用法：tokenscope-cli skills presets apply <preset-name> [--mode link|copy] [--dry-run]"));
            };
            let mode = validate_sync_mode(args.opt("mode").unwrap_or("link"))?;
            let dry_run = args.has_flag("dry-run");
            let presets = manifest::load_presets(&path)?;
            let preset = presets
                .into_iter()
                .find(|p| p.name == preset_name.as_str())
                .ok_or_else(|| CliError::not_found(format!("找不到预设：{preset_name}")))?;

            let lib = library::build_skill_library(None)?;
            let mut changes = Vec::new();
            for item in lib.items.iter().filter(|i| !i.builtin) {
                let Some(desired) = preset.enabled_matrix.get(&item.key) else {
                    continue;
                };
                for provider in &lib.installed_providers {
                    let currently = item
                        .deployments
                        .iter()
                        .any(|d| d.provider == *provider && d.enabled);
                    let want = desired.iter().any(|p| p == provider);
                    if currently == want {
                        continue;
                    }
                    if !dry_run {
                        library::set_skill_provider_enabled(
                            &item.primary_id,
                            provider,
                            want,
                            mode,
                        )?;
                    }
                    changes.push(json!({
                        "key": item.key,
                        "name": item.name,
                        "provider": provider,
                        "enabled": want,
                    }));
                }
            }
            let payload = json!({ "preset": preset.name, "dryRun": dry_run, "changes": changes });
            print_ok(json_mode, &payload, |_| {
                println!(
                    "预设 {} {}：{} 项变更",
                    preset.name,
                    if dry_run { "预览" } else { "已应用" },
                    changes.len()
                );
            })
        }
        other => Err(CliError::usage(format!("未知 presets 子命令：{other}"))),
    }
}

fn cmd_manifest(json_mode: bool, raw: &[String]) -> Result<(), CliError> {
    let Some(sub) = raw.first().map(String::as_str) else {
        return Err(CliError::usage(
            "用法：tokenscope-cli skills manifest <export|preview>",
        ));
    };
    let tail = &raw[1..];
    match sub {
        "export" => {
            let _ = ParsedArgs::parse(tail, &[], &[])?;
            let cache_dir = default_summary_cache_dir();
            let raw_json = manifest::export_manifest(cache_dir.as_deref())?;
            if json_mode {
                let val: serde_json::Value = serde_json::from_str(&raw_json)
                    .map_err(|e| CliError::runtime(format!("解析导出的清单失败：{e}")))?;
                print_ok(true, &val, |_| {})
            } else {
                println!("{raw_json}");
                Ok(())
            }
        }
        "preview" => {
            let args = ParsedArgs::parse(tail, &[], &[])?;
            let [file] = args.positionals.as_slice() else {
                return Err(CliError::usage(
                    "用法：tokenscope-cli skills manifest preview <file>",
                ));
            };
            let content = fs::read_to_string(file)
                .map_err(|e| CliError::runtime(format!("读取清单文件失败：{e}")))?;
            let preview = manifest::preview_import(&content)?;
            print_ok(json_mode, &preview, |p| {
                println!(
                    "清单总计 {}：已安装 {} / 可远程安装 {} / 缺失本地 {}",
                    p.total, p.installed, p.missing_remote, p.missing_local
                );
            })
        }
        other => Err(CliError::usage(format!("未知 manifest 子命令：{other}"))),
    }
}
