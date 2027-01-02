use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tokenscope_config::agent_customizations::{
    self as files,
    library::{
        self, assets, manifest, removal, SkillDeployment, SkillLibraryItem, SkillSourceInfo,
    },
    CustomizationId,
};
use tokenscope_config::{
    default_summary_cache_dir, load_default_update_network_config, skill_sources,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct DeploymentDto {
    pub provider: String,
    pub root: String,
    pub path: String,
    pub enabled: bool,
    pub linked: bool,
    pub sync_mode: String,
    pub editable: bool,
    pub builtin: bool,
}

impl From<SkillDeployment> for DeploymentDto {
    fn from(d: SkillDeployment) -> Self {
        Self {
            provider: d.provider,
            root: d.root,
            path: d.path,
            enabled: d.enabled,
            linked: d.linked,
            sync_mode: d.sync_mode,
            editable: d.editable,
            builtin: d.builtin,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SourceDto {
    pub source_type: String,
    pub source_group: String,
    pub source_ref: Option<String>,
    pub resolved_url: Option<String>,
    pub subpath: Option<String>,
    pub revision: Option<String>,
}

impl From<SkillSourceInfo> for SourceDto {
    fn from(s: SkillSourceInfo) -> Self {
        Self {
            source_type: s.source_type,
            source_group: s.source_group,
            source_ref: s.source_ref,
            resolved_url: s.resolved_url,
            subpath: s.subpath,
            revision: s.revision,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SummaryDto {
    pub brief: String,
    pub overview: String,
    pub scenarios: String,
    pub usage_guide: String,
    pub model: String,
    pub updated_at_ms: i64,
    pub stale: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct DiagnosticDto {
    pub code: String,
    pub severity: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SkillDto {
    pub key: String,
    pub name: String,
    pub primary_id: CustomizationId,
    pub path: String,
    pub exists: bool,
    pub editable: bool,
    pub builtin: bool,
    pub linked: bool,
    pub enabled: bool,
    pub description: String,
    pub summary: Option<SummaryDto>,
    pub source: SourceDto,
    pub deployments: Vec<DeploymentDto>,
    pub frontmatter_tokens: usize,
    pub body_tokens: usize,
    pub total_tokens: usize,
    pub diagnostics_count: usize,
    pub diag_severity: String,
    pub diagnostics_text: String,
    pub diagnostics: Vec<DiagnosticDto>,
    pub version: Option<String>,
    pub model: Option<String>,
    pub license: Option<String>,
    pub allowed_tools: Vec<String>,
    pub tags: Vec<String>,
}

impl From<SkillLibraryItem> for SkillDto {
    fn from(item: SkillLibraryItem) -> Self {
        let diagnostics_count = item.diagnostics.len();
        let has_error = item.diagnostics.iter().any(|d| d.severity == "error");
        let diag_severity = if has_error {
            "error"
        } else if diagnostics_count > 0 {
            "warning"
        } else {
            ""
        }
        .to_owned();
        let diagnostics_text = item
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect::<Vec<_>>()
            .join("；");
        let diagnostics = item
            .diagnostics
            .iter()
            .map(|d| DiagnosticDto {
                code: d.code.to_owned(),
                severity: d.severity.to_owned(),
                message: d.message.clone(),
            })
            .collect();
        Self {
            key: item.key,
            name: item.name,
            primary_id: item.primary_id,
            path: item.path,
            exists: item.exists,
            editable: item.editable,
            builtin: item.builtin,
            linked: item.linked,
            enabled: item.enabled,
            description: item.description,
            summary: item.summary.map(|s| SummaryDto {
                brief: s.brief,
                overview: s.overview,
                scenarios: s.scenarios,
                usage_guide: s.usage_guide,
                model: s.model,
                updated_at_ms: s.updated_at_ms,
                stale: s.stale,
            }),
            source: item.source.into(),
            deployments: item.deployments.into_iter().map(Into::into).collect(),
            frontmatter_tokens: item.token_estimate.frontmatter_tokens,
            body_tokens: item.token_estimate.body_tokens,
            total_tokens: item.token_estimate.total_tokens,
            diagnostics_count,
            diag_severity,
            diagnostics_text,
            diagnostics,
            version: item.frontmatter_meta.version,
            model: item.frontmatter_meta.model,
            license: item.frontmatter_meta.license,
            allowed_tools: item.frontmatter_meta.allowed_tools,
            tags: item.frontmatter_meta.tags,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AssetDto {
    pub path: String,
    pub size_bytes: u64,
    pub text_previewable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct TrashedDto {
    pub slot_path: String,
    pub original_root_path: String,
    pub skill_name: String,
    pub trashed_at_ms: i64,
    pub is_link: bool,
    pub exists_conflict: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CandidateDto {
    pub path: String,
    pub name: String,
    pub preview: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct UpdateItemDto {
    pub key: String,
    pub status: String,
    pub detail: String,
    pub updated_at_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct DetectedSourceDto {
    pub key: String,
    pub id: CustomizationId,
    pub detected_source: Option<String>,
    pub detected_via: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ManifestItemDto {
    pub name: String,
    pub status: String,
    pub url: Option<String>,
    pub subpath: Option<String>,
    pub enabled_providers: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Action {
    List,
    Read {
        id: CustomizationId,
    },
    Save {
        id: CustomizationId,
        expected: Option<String>,
        content: String,
    },
    Create {
        name: String,
        description: String,
        body: String,
        providers: Vec<String>,
        sync_modes: HashMap<String, String>,
    },
    Rename {
        id: CustomizationId,
        name: String,
    },
    ToggleProvider {
        id: CustomizationId,
        provider: String,
        enabled: bool,
        sync_mode: String,
    },
    ToggleAll {
        id: CustomizationId,
        enabled: bool,
        providers: Vec<String>,
        sync_modes: HashMap<String, String>,
    },
    BulkToggle {
        targets: Vec<(CustomizationId, bool)>,
        providers: Vec<String>,
        sync_modes: HashMap<String, String>,
    },
    ChangeSyncMode {
        provider: String,
        sync_mode: String,
        keys: Vec<String>,
    },
    PreviewRemove {
        key: String,
    },
    Delete {
        key: String,
        expected_paths: Vec<String>,
    },
    ListTrashed,
    RestoreTrashed {
        slot_path: String,
    },
    PurgeTrashed {
        slot_path: String,
    },
    ListAssets {
        id: CustomizationId,
    },
    ReadAsset {
        id: CustomizationId,
        relative_path: String,
    },
    ImportLocal {
        path: String,
        name: String,
    },
    InspectSource {
        input: String,
    },
    InstallSource {
        input: String,
        candidate_path: String,
        name: String,
        providers: Vec<String>,
        sync_modes: HashMap<String, String>,
    },
    DetectSource {
        id: CustomizationId,
    },
    DetectSourcesBatch {
        targets: Vec<(String, CustomizationId)>,
    },
    AdoptSource {
        id: CustomizationId,
        source_input: String,
        candidate_path: Option<String>,
    },
    CheckUpdates {
        targets: Vec<(String, CustomizationId)>,
    },
    UpdateSkill {
        key: String,
        id: CustomizationId,
    },
    BulkUpdate {
        targets: Vec<(String, CustomizationId)>,
    },
    GenerateSummary {
        id: CustomizationId,
    },
    ExportManifest,
    PreviewManifest {
        raw_json: String,
    },
    ListPresets,
    SavePreset {
        name: String,
    },
    DeletePreset {
        name: String,
    },
    ApplyPreset {
        name: String,
        sync_modes: HashMap<String, String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PresetDto {
    pub name: String,
    pub count: usize,
    pub estimated_tokens: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct View {
    pub items: Vec<SkillDto>,
    pub installed_providers: Vec<String>,
    pub selected_content: Option<String>,
    pub selected_id: Option<CustomizationId>,
    pub assets: Vec<AssetDto>,
    pub asset_path: String,
    pub asset_content: String,
    pub removal_key: String,
    pub removal_paths: Vec<String>,
    pub trashed: Vec<TrashedDto>,
    pub inspect_input: String,
    pub candidates: Vec<CandidateDto>,
    pub updates: Vec<UpdateItemDto>,
    pub detected_single: Option<String>,
    pub detected_sources: Vec<DetectedSourceDto>,
    pub manifest_json: String,
    pub manifest_preview: String,
    pub manifest_items: Vec<ManifestItemDto>,
    pub presets: Vec<PresetDto>,
    pub checked_at_ms: Option<i64>,
    pub notice: String,
}

fn load_library(demo: bool) -> Result<(Vec<SkillDto>, Vec<String>), String> {
    let cache = if demo {
        None
    } else {
        default_summary_cache_dir()
    };
    let lib = library::build_skill_library(cache.as_deref())?;
    Ok((
        lib.items.into_iter().map(Into::into).collect(),
        lib.installed_providers
            .into_iter()
            .map(str::to_owned)
            .collect(),
    ))
}

fn create_skill_in_library(
    name: &str,
    description: &str,
    custom_body: &str,
    providers: &[String],
    sync_modes: &HashMap<String, String>,
) -> Result<(CustomizationId, Option<String>), String> {
    let clean = name.trim();
    if !files::valid_skill_name(clean) {
        return Err(
            "技能名需为合法名称（字母、数字、连字符/下划线，最长 64 字符，不可包含路径分隔符）"
                .into(),
        );
    }
    let home = files::home()?;
    let tokenscope_home =
        tokenscope_config::tokenscope_home().unwrap_or_else(|_| home.join(".tokenscope"));
    let dir = tokenscope_home.join("skills").join(clean);
    if dir.exists() {
        return Err(format!("技能「{clean}」已存在"));
    }
    fs::create_dir_all(&dir).map_err(|e| format!("创建技能目录失败：{e}"))?;
    let desc = if description.trim().is_empty() {
        clean
    } else {
        description.trim()
    };
    let body_content = if custom_body.trim().is_empty() {
        format!(
            "# {clean}\n\n{desc}\n\n## 使用步骤\n\n1. 确认目标范围。\n2. 执行检查并汇总结果。\n"
        )
    } else {
        custom_body.trim_end().to_owned() + "\n"
    };
    let content = format!("---\nname: {clean}\ndescription: {desc}\n---\n\n{body_content}");
    let skill_md = dir.join("SKILL.md");
    fs::write(&skill_md, content).map_err(|e| format!("写入 SKILL.md 失败：{e}"))?;
    let primary_id = CustomizationId {
        provider: "library".into(),
        root: "tokenscope-skills".into(),
        name: clean.into(),
    };
    let mut deploy_warning = None;
    if !providers.is_empty() {
        if let Err(err) = library::set_skill_all_enabled(
            &primary_id,
            true,
            "link",
            providers.to_vec(),
            sync_modes,
        ) {
            deploy_warning = Some(format!("已创建技能，但同步到部分工具失败：{err}"));
        }
    }
    Ok((primary_id, deploy_warning))
}

fn valid_dir_name(path: &Path) -> Result<String, String> {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "无法从目录路径推断技能名".into())
}

pub(crate) fn run(action: Action, demo: bool) -> Result<View, String> {
    let mut view = View::default();
    let proxy = if demo {
        None
    } else {
        Some(tokenscope_config::load_default_update_network_config())
    };
    match action {
        Action::List => {}
        Action::Read { id } => {
            view.selected_content = files::read(&id)?;
            view.selected_id = Some(id.clone());
            if let Ok(list) = assets::list_skill_assets(&id) {
                view.assets = list
                    .into_iter()
                    .map(|a| AssetDto {
                        path: a.path,
                        size_bytes: a.size_bytes,
                        text_previewable: a.text_previewable,
                    })
                    .collect();
            }
        }
        Action::Save {
            id,
            expected,
            content,
        } => {
            files::save(&id, expected, content.clone())?;
            view.selected_content = Some(content);
            view.selected_id = Some(id);
            view.notice = "SKILL.md 已保存".into();
        }
        Action::Create {
            name,
            description,
            body,
            providers,
            sync_modes,
        } => {
            let (id, warning) =
                create_skill_in_library(&name, &description, &body, &providers, &sync_modes)?;
            view.selected_content = files::read(&id)?;
            view.selected_id = Some(id);
            view.notice = warning.unwrap_or_else(|| format!("已创建技能「{}」", name.trim()));
        }
        Action::Rename { id, name } => {
            let entry = files::rename_item(&id, name.trim())?;
            view.selected_id = Some(entry.id.clone());
            view.selected_content = files::read(&entry.id)?;
            view.notice = format!("已重命名为「{}」", entry.id.name);
        }
        Action::ToggleProvider {
            id,
            provider,
            enabled,
            sync_mode,
        } => {
            library::set_skill_provider_enabled(&id, &provider, enabled, &sync_mode)?;
            view.notice = if enabled {
                format!("已在 {provider} 启用")
            } else {
                format!("已在 {provider} 停用")
            };
        }
        Action::ToggleAll {
            id,
            enabled,
            providers,
            sync_modes,
        } => {
            library::set_skill_all_enabled(&id, enabled, "link", providers, &sync_modes)?;
            view.notice = if enabled {
                "已为全部目标工具启用".into()
            } else {
                "已为全部目标工具停用".into()
            };
        }
        Action::BulkToggle {
            targets,
            providers,
            sync_modes,
        } => {
            let mut ok = 0usize;
            let mut errors = Vec::new();
            for (id, enabled) in targets {
                let name = id.name.clone();
                match library::set_skill_all_enabled(
                    &id,
                    enabled,
                    "link",
                    providers.clone(),
                    &sync_modes,
                ) {
                    Ok(_) => ok += 1,
                    Err(err) => errors.push(format!("{name}: {err}")),
                }
            }
            if errors.is_empty() {
                view.notice = format!("批量操作完成：共处理 {ok} 个技能");
            } else {
                view.notice = format!(
                    "批量操作部分完成：成功 {ok} · 失败 {}（{}）",
                    errors.len(),
                    errors.into_iter().take(2).collect::<Vec<_>>().join("；")
                );
            }
        }
        Action::ChangeSyncMode {
            provider,
            sync_mode,
            keys,
        } => {
            let count = library::apply_provider_sync_mode(&provider, &sync_mode, &keys)?;
            view.notice = format!("已转换 {count} 个部署的同步方式");
        }
        Action::PreviewRemove { key } => {
            view.removal_paths = removal::preview_removal(&key)?;
            view.removal_key = key;
        }
        Action::Delete {
            key,
            expected_paths,
        } => {
            let moved = removal::delete_skill(&key, &expected_paths)?;
            view.notice = format!("已移入回收站（{} 处部署）", moved.len());
            view.trashed = removal::list_trashed()?
                .into_iter()
                .map(|t| TrashedDto {
                    slot_path: t.slot_path,
                    original_root_path: t.original_root_path,
                    skill_name: t.skill_name,
                    trashed_at_ms: t.trashed_at_ms,
                    is_link: t.is_link,
                    exists_conflict: t.exists_conflict,
                })
                .collect();
        }
        Action::ListTrashed => {
            view.trashed = removal::list_trashed()?
                .into_iter()
                .map(|t| TrashedDto {
                    slot_path: t.slot_path,
                    original_root_path: t.original_root_path,
                    skill_name: t.skill_name,
                    trashed_at_ms: t.trashed_at_ms,
                    is_link: t.is_link,
                    exists_conflict: t.exists_conflict,
                })
                .collect();
        }
        Action::RestoreTrashed { slot_path } => {
            let restored = removal::restore_trashed(&slot_path)?;
            view.notice = format!("已恢复至 {restored}");
            view.trashed = removal::list_trashed()?
                .into_iter()
                .map(|t| TrashedDto {
                    slot_path: t.slot_path,
                    original_root_path: t.original_root_path,
                    skill_name: t.skill_name,
                    trashed_at_ms: t.trashed_at_ms,
                    is_link: t.is_link,
                    exists_conflict: t.exists_conflict,
                })
                .collect();
        }
        Action::PurgeTrashed { slot_path } => {
            removal::purge_trashed(&slot_path)?;
            view.notice = "已彻底清理回收站条目".into();
            view.trashed = removal::list_trashed()?
                .into_iter()
                .map(|t| TrashedDto {
                    slot_path: t.slot_path,
                    original_root_path: t.original_root_path,
                    skill_name: t.skill_name,
                    trashed_at_ms: t.trashed_at_ms,
                    is_link: t.is_link,
                    exists_conflict: t.exists_conflict,
                })
                .collect();
        }
        Action::ListAssets { id } => {
            view.assets = assets::list_skill_assets(&id)?
                .into_iter()
                .map(|a| AssetDto {
                    path: a.path,
                    size_bytes: a.size_bytes,
                    text_previewable: a.text_previewable,
                })
                .collect();
        }
        Action::ReadAsset { id, relative_path } => {
            view.asset_content = assets::read_skill_asset(&id, &relative_path)?;
            view.asset_path = relative_path;
        }
        Action::ImportLocal { path, name } => {
            let skill_name = if name.trim().is_empty() {
                valid_dir_name(Path::new(&path))?
            } else {
                name.trim().to_owned()
            };
            skill_sources::import_local(&path, &skill_name)?;
            view.notice = format!("已导入本地技能「{skill_name}」");
        }
        Action::InspectSource { input } => {
            if demo {
                return Err("离线样例模式不支持联网拉取技能仓库".into());
            }
            let inspected = skill_sources::inspect(&input, proxy.as_ref())?;
            view.inspect_input = input;
            view.candidates = inspected
                .candidates
                .into_iter()
                .map(|c| CandidateDto {
                    path: c.path,
                    name: c.name,
                    preview: c.preview,
                })
                .collect();
        }
        Action::InstallSource {
            input,
            candidate_path,
            name,
            providers,
            sync_modes,
        } => {
            if demo {
                return Err("离线样例模式不支持联网安装技能".into());
            }
            let inspected = skill_sources::inspect(&input, proxy.as_ref())?;
            let id = CustomizationId {
                provider: "library".into(),
                root: "tokenscope-skills".into(),
                name: name.clone(),
            };
            skill_sources::install_source(
                &id,
                inspected.source,
                &inspected.revision,
                &candidate_path,
                Some(&providers),
                Some(&sync_modes),
                proxy.as_ref(),
            )?;
            view.notice = format!("已安装技能「{name}」");
        }
        Action::DetectSource { id } => {
            let detected = skill_sources::detect_source(&id, proxy.as_ref())?;
            view.detected_single = detected.clone();
            view.selected_id = Some(id);
            view.notice = match detected {
                Some(url) => format!("检测到来源：{url}"),
                None => "未自动检测到远端来源，请手动输入仓库地址".into(),
            };
        }
        Action::DetectSourcesBatch { targets } => {
            let ids: Vec<_> = targets.iter().map(|(_, id)| id.clone()).collect();
            let results = skill_sources::detect_sources_batch(&ids, proxy.as_ref());
            let mut found = 0usize;
            for ((key, _), res) in targets.into_iter().zip(results) {
                if res.detected_source.is_some() {
                    found += 1;
                }
                view.detected_sources.push(DetectedSourceDto {
                    key,
                    id: res.id,
                    detected_source: res.detected_source,
                    detected_via: res.detected_via,
                    error: res.error,
                });
            }
            view.notice = format!("来源扫描完成：发现 {found} 个可绑定来源");
        }
        Action::AdoptSource {
            id,
            source_input,
            candidate_path,
        } => {
            if demo {
                return Err("离线样例模式不支持绑定远端来源".into());
            }
            let info = skill_sources::adopt_source(
                &id,
                source_input.trim(),
                candidate_path.as_deref(),
                proxy.as_ref(),
            )?;
            view.selected_id = Some(id);
            view.notice = format!("已绑定来源：{}", info.detail);
        }
        Action::CheckUpdates { targets } => {
            if demo {
                return Err("离线样例模式不支持联网检查更新".into());
            }
            let cfg = load_default_update_network_config();
            let ids: Vec<_> = targets.iter().map(|(_, id)| id.clone()).collect();
            let results = skill_sources::check_batch(&ids, Some(&cfg));
            let mut updates = Vec::new();
            let mut available = 0usize;
            for ((key, _), res) in targets.into_iter().zip(results) {
                match res {
                    Ok(info) => {
                        if info.status == "update_available" {
                            available += 1;
                        }
                        updates.push(UpdateItemDto {
                            key,
                            status: info.status,
                            detail: info.detail,
                            updated_at_ms: None,
                        });
                    }
                    Err(err) => updates.push(UpdateItemDto {
                        key,
                        status: "error".into(),
                        detail: err,
                        updated_at_ms: None,
                    }),
                }
            }
            view.checked_at_ms = Some(chrono::Utc::now().timestamp_millis());
            view.notice = format!("更新检查完成：发现 {available} 个可更新技能");
            view.updates = updates;
        }
        Action::UpdateSkill { key, id } => {
            if demo {
                return Err("离线样例模式不支持联网更新技能".into());
            }
            match skill_sources::update(&id, proxy.as_ref()) {
                Ok(outcome) => {
                    let ts = outcome
                        .updated_at_ms
                        .map(|ms| ms as i64)
                        .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
                    view.updates.push(UpdateItemDto {
                        key,
                        status: "up_to_date".into(),
                        detail: outcome.detail.clone(),
                        updated_at_ms: Some(ts),
                    });
                    view.notice = format!("已更新「{}」：{}", id.name, outcome.detail);
                }
                Err(err) => {
                    view.updates.push(UpdateItemDto {
                        key,
                        status: "error".into(),
                        detail: err.clone(),
                        updated_at_ms: None,
                    });
                    return Err(format!("更新「{}」失败：{err}", id.name));
                }
            }
        }
        Action::BulkUpdate { targets } => {
            if demo {
                return Err("离线样例模式不支持联网更新技能".into());
            }
            let mut ok = 0usize;
            let mut fail = 0usize;
            for (key, id) in targets {
                match skill_sources::update(&id, proxy.as_ref()) {
                    Ok(outcome) => {
                        ok += 1;
                        let ts = outcome
                            .updated_at_ms
                            .map(|ms| ms as i64)
                            .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
                        view.updates.push(UpdateItemDto {
                            key,
                            status: "up_to_date".into(),
                            detail: outcome.detail,
                            updated_at_ms: Some(ts),
                        });
                    }
                    Err(err) => {
                        fail += 1;
                        view.updates.push(UpdateItemDto {
                            key,
                            status: "error".into(),
                            detail: err,
                            updated_at_ms: None,
                        });
                    }
                }
            }
            view.notice = format!("批量更新完成：成功 {ok} · 失败 {fail}");
        }
        Action::GenerateSummary { id } => {
            if demo {
                return Err("离线样例模式不支持调用 AI 生成摘要".into());
            }
            let summary = crate::ai_ops::generate_skill_summary(&id)?;
            view.selected_id = Some(id);
            view.notice = format!("已使用 {} 生成技能中文摘要", summary.model);
        }
        Action::ExportManifest => {
            let cache = if demo {
                None
            } else {
                default_summary_cache_dir()
            };
            view.manifest_json = manifest::export_manifest(cache.as_deref())?;
            view.notice = "已生成技能清单 JSON".into();
        }
        Action::PreviewManifest { raw_json } => {
            let preview = manifest::preview_import(&raw_json)?;
            let mut lines = vec![format!(
                "共 {} 项 · 已安装 {} · 缺少远端 {} · 仅本地缺失 {}",
                preview.total, preview.installed, preview.missing_remote, preview.missing_local
            )];
            view.manifest_items = preview
                .items
                .iter()
                .map(|item| ManifestItemDto {
                    name: item.name.clone(),
                    status: item.status.to_owned(),
                    url: item.url.clone(),
                    subpath: item.subpath.clone(),
                    enabled_providers: item.enabled_providers.clone(),
                })
                .collect();
            for item in preview.items.iter().take(30) {
                let status = match item.status {
                    "installed" => "已安装",
                    "missing_remote" => "待从远端安装",
                    _ => "需本地导入",
                };
                lines.push(format!("- [{}] {}", status, item.name));
            }
            view.manifest_preview = lines.join("\n");
            view.notice = "清单差异预览完成".into();
        }
        Action::ListPresets => {
            let (items, _) = load_library(demo)?;
            view.presets = preset_dtos(&read_presets(demo)?, &items);
        }
        Action::SavePreset { name } => {
            let clean = name.trim().to_owned();
            if clean.is_empty() {
                return Err("请输入预设名称".into());
            }
            let (items, _) = load_library(demo)?;
            let mut matrix = std::collections::BTreeMap::new();
            for item in items.iter().filter(|i| !i.builtin) {
                let enabled: Vec<String> = item
                    .deployments
                    .iter()
                    .filter(|d| d.enabled)
                    .map(|d| d.provider.clone())
                    .collect();
                if !enabled.is_empty() {
                    matrix.insert(item.key.clone(), enabled);
                }
            }
            let preset = manifest::SkillPreset {
                name: clean.clone(),
                enabled_matrix: matrix,
                updated_at_ms: chrono::Utc::now().timestamp_millis(),
            };
            let mut list = read_presets(demo)?;
            if let Some(existing) = list.iter_mut().find(|p| p.name == clean) {
                *existing = preset;
            } else {
                list.push(preset);
            }
            write_presets(demo, &list)?;
            view.presets = preset_dtos(&list, &items);
            view.notice = format!("已保存场景预设「{clean}」");
        }
        Action::DeletePreset { name } => {
            let mut list = read_presets(demo)?;
            list.retain(|p| p.name != name);
            write_presets(demo, &list)?;
            let (items, _) = load_library(demo)?;
            view.presets = preset_dtos(&list, &items);
            view.notice = format!("已删除场景预设「{name}」");
        }
        Action::ApplyPreset { name, sync_modes } => {
            let list = read_presets(demo)?;
            let Some(preset) = list.iter().find(|p| p.name == name) else {
                return Err("未找到指定预设".into());
            };
            let (items, installed) = load_library(demo)?;
            let mut updated = 0usize;
            for item in items.iter().filter(|i| !i.builtin) {
                let target_providers = preset
                    .enabled_matrix
                    .get(&item.key)
                    .cloned()
                    .unwrap_or_default();
                for provider in &installed {
                    let want = target_providers.contains(provider);
                    let currently = item
                        .deployments
                        .iter()
                        .any(|d| &d.provider == provider && d.enabled);
                    if want != currently {
                        let mode = sync_modes
                            .get(provider)
                            .map(String::as_str)
                            .unwrap_or("link");
                        library::set_skill_provider_enabled(
                            &item.primary_id,
                            provider,
                            want,
                            mode,
                        )?;
                        updated += 1;
                    }
                }
            }
            view.presets = preset_dtos(&list, &items);
            view.notice = format!("已应用预设「{name}」（变更 {updated} 处部署）");
        }
    }
    let (items, installed) = load_library(demo)?;
    view.items = items;
    view.installed_providers = installed;
    Ok(view)
}

fn preset_dtos(presets: &[manifest::SkillPreset], items: &[SkillDto]) -> Vec<PresetDto> {
    presets
        .iter()
        .map(|p| {
            let estimated_tokens = p
                .enabled_matrix
                .keys()
                .filter_map(|key| items.iter().find(|i| &i.key == key))
                .map(|i| i.frontmatter_tokens)
                .sum();
            PresetDto {
                name: p.name.clone(),
                count: p.enabled_matrix.len(),
                estimated_tokens,
            }
        })
        .collect()
}

fn presets_path(demo: bool) -> Result<std::path::PathBuf, String> {
    if demo {
        Ok(files::home()?
            .join(".tokenscope")
            .join("skill-presets.json"))
    } else {
        tokenscope_config::default_presets_path().ok_or_else(|| "无法确定预设存储路径".to_owned())
    }
}

fn read_presets(demo: bool) -> Result<Vec<manifest::SkillPreset>, String> {
    let path = presets_path(demo)?;
    manifest::load_presets(&path)
}

fn write_presets(demo: bool, presets: &[manifest::SkillPreset]) -> Result<(), String> {
    let _guard = if demo {
        None
    } else {
        Some(manifest::lock_presets()?)
    };
    let path = presets_path(demo)?;
    manifest::save_presets(&path, presets)?;
    Ok(())
}
