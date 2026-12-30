use crate::{
    args::ParsedArgs,
    output::{print_ok, CliError},
};
use serde::Serialize;
use tokenscope_config::{
    agent_customizations::{display_path, library, mcp, roots, skill_provider_installed},
    cli_bin_dir, default_desktop_local_data_dir, default_presets_path, default_summary_cache_dir,
    load_default_update_network_config, tokenscope_home,
    update_network::UpdateProxyMode,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RepoStatus {
    tokenscope_home: String,
    central_skills_dir: String,
    central_mcp_path: String,
    cli_bin_dir: String,
    desktop_local_data_dir: Option<String>,
    presets_path: Option<String>,
    summary_cache_dir: Option<String>,
    skills_count: usize,
    bound_skills_count: usize,
    builtin_skills_count: usize,
    mcp_servers_count: usize,
    mcp_central_count: usize,
    installed_skill_providers: Vec<&'static str>,
    update_proxy_mode: &'static str,
    update_proxy_url: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentStatus {
    provider: &'static str,
    skill_installed: bool,
    skill_roots: Vec<SkillRootInfo>,
    mcp_installed: bool,
    mcp_ready: bool,
    mcp_path: String,
    mcp_format: String,
    mcp_error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SkillRootInfo {
    id: &'static str,
    path: String,
    builtin: bool,
}

fn proxy_mode_label(mode: UpdateProxyMode) -> &'static str {
    match mode {
        UpdateProxyMode::System => "system",
        UpdateProxyMode::Custom => "custom",
        UpdateProxyMode::Direct => "direct",
    }
}

pub fn run_repo(json_mode: bool, tail: &[String]) -> Result<(), CliError> {
    let Some(sub) = tail.first().map(String::as_str) else {
        return Err(CliError::usage("用法：tokenscope-cli repo status"));
    };
    if sub != "status" {
        return Err(CliError::usage(format!("未知 repo 子命令：{sub}")));
    }
    let _ = ParsedArgs::parse(&tail[1..], &[], &[])?;

    let home = tokenscope_home()?;
    let bin_dir = cli_bin_dir()?;
    let cache_dir = default_summary_cache_dir();
    let skill_lib = library::build_skill_library(cache_dir.as_deref())?;
    let mcp_lib = mcp::list_library(None)?;
    let proxy = load_default_update_network_config();

    let builtin_skills_count = skill_lib.items.iter().filter(|i| i.builtin).count();
    let user_skills: Vec<_> = skill_lib.items.iter().filter(|i| !i.builtin).collect();
    let bound_skills_count = user_skills
        .iter()
        .filter(|i| i.source.resolved_url.is_some() && i.source.revision.is_some())
        .count();
    let mcp_central_count = mcp_lib.items.iter().filter(|i| i.in_central).count();

    let status = RepoStatus {
        tokenscope_home: display_path(&home),
        central_skills_dir: display_path(&home.join("skills")),
        central_mcp_path: mcp_lib.central_path,
        cli_bin_dir: display_path(&bin_dir),
        desktop_local_data_dir: default_desktop_local_data_dir().map(|p| display_path(&p)),
        presets_path: default_presets_path().map(|p| display_path(&p)),
        summary_cache_dir: cache_dir.map(|p| display_path(&p)),
        skills_count: user_skills.len(),
        bound_skills_count,
        builtin_skills_count,
        mcp_servers_count: mcp_lib.items.len(),
        mcp_central_count,
        installed_skill_providers: skill_lib.installed_providers,
        update_proxy_mode: proxy_mode_label(proxy.mode),
        update_proxy_url: (!proxy.url.is_empty()).then_some(proxy.url),
    };

    print_ok(json_mode, &status, |s| {
        println!("TokenScope 中央库: {}", s.tokenscope_home);
        println!(
            "  Skills 目录:     {} ({} 用户 / {} 已绑定 / {} 内置)",
            s.central_skills_dir, s.skills_count, s.bound_skills_count, s.builtin_skills_count
        );
        println!(
            "  MCP 统一库:      {} ({} 总计 / {} 在中央库)",
            s.central_mcp_path, s.mcp_servers_count, s.mcp_central_count
        );
        println!("  CLI 目录:        {}", s.cli_bin_dir);
        println!(
            "  已检测 Agent:    {}",
            s.installed_skill_providers.join(", ")
        );
        match &s.update_proxy_url {
            Some(url) => println!("  更新代理:        {} ({url})", s.update_proxy_mode),
            None => println!("  更新代理:        {}", s.update_proxy_mode),
        }
    })
}

pub fn run_agents(json_mode: bool, tail: &[String]) -> Result<(), CliError> {
    let Some(sub) = tail.first().map(String::as_str) else {
        return Err(CliError::usage("用法：tokenscope-cli agents list"));
    };
    if sub != "list" {
        return Err(CliError::usage(format!("未知 agents 子命令：{sub}")));
    }
    let _ = ParsedArgs::parse(&tail[1..], &[], &[])?;

    let mcp_lib = mcp::list_library(None)?;
    let mut rows = Vec::new();
    for provider in mcp::PROVIDERS {
        let skill_installed = if library::PROVIDERS.contains(provider) {
            skill_provider_installed(provider)
        } else {
            false
        };
        let skill_roots = if library::PROVIDERS.contains(provider) {
            roots(provider)
                .unwrap_or_default()
                .into_iter()
                .filter(|r| r.kind == "skill")
                .map(|r| SkillRootInfo {
                    builtin: r.is_builtin(),
                    id: r.id,
                    path: display_path(&r.path),
                })
                .collect()
        } else {
            Vec::new()
        };
        let mcp_status = mcp_lib.providers.iter().find(|p| p.provider == *provider);
        rows.push(AgentStatus {
            provider,
            skill_installed,
            skill_roots,
            mcp_installed: mcp_status.is_some_and(|p| p.installed),
            mcp_ready: mcp_status.is_some_and(|p| p.ready),
            mcp_path: mcp_status.map(|p| p.path.clone()).unwrap_or_default(),
            mcp_format: mcp_status.map(|p| p.format.clone()).unwrap_or_default(),
            mcp_error: mcp_status.and_then(|p| p.error.clone()),
        });
    }

    print_ok(json_mode, &rows, |agents| {
        for a in agents {
            let skill_flag = if a.skill_installed { "yes" } else { "no" };
            let mcp_flag = if a.mcp_ready {
                "ready"
            } else if a.mcp_installed {
                "installed(not ready)"
            } else {
                "no"
            };
            println!(
                "{:<15} skills={:<3} mcp={:<20} {}",
                a.provider, skill_flag, mcp_flag, a.mcp_path
            );
            if let Some(err) = &a.mcp_error {
                println!("  ! mcp error: {err}");
            }
        }
    })
}
