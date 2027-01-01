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
    pub stale: bool,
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
    pub total_tokens: usize,
    pub diagnostics_count: usize,
    pub diagnostics_text: String,
    pub version: Option<String>,
    pub tags: Vec<String>,
}

impl From<SkillLibraryItem> for SkillDto {
    fn from(item: SkillLibraryItem) -> Self {
        let diagnostics_count = item.diagnostics.len();
        let diagnostics_text = item
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect::<Vec<_>>()
            .join("；");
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
                stale: s.stale,
            }),
            source: item.source.into(),
            deployments: item.deployments.into_iter().map(Into::into).collect(),
            total_tokens: item.token_estimate.total_tokens,
            diagnostics_count,
            diagnostics_text,
            version: item.frontmatter_meta.version,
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
        providers: Vec<String>,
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
    },
    CheckUpdates {
        targets: Vec<(String, CustomizationId)>,
    },
    UpdateSkill {
        id: CustomizationId,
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
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PresetDto {
    pub name: String,
    pub count: usize,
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
    pub manifest_json: String,
    pub manifest_preview: String,
    pub presets: Vec<PresetDto>,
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
    providers: &[String],
) -> Result<CustomizationId, String> {
    let clean = name.trim();
    if clean.is_empty()
        || clean.len() > 64
        || clean.contains(['/', '\\', ':', '.'])
        || clean.chars().any(char::is_control)
    {
        return Err("技能名仅支持字母、数字、连字符与下划线（最长 64 字符）".into());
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
    let body = format!(
        "---\nname: {clean}\ndescription: {desc}\n---\n\n# {clean}\n\n{desc}\n\n## 使用步骤\n\n1. 确认目标范围。\n2. 执行检查并汇总结果。\n"
    );
    let skill_md = dir.join("SKILL.md");
    fs::write(&skill_md, body).map_err(|e| format!("写入 SKILL.md 失败：{e}"))?;
    let primary_id = CustomizationId {
        provider: "library".into(),
        root: "tokenscope-skills".into(),
        name: clean.into(),
    };
    if !providers.is_empty() {
        let _ = library::set_skill_all_enabled(
            &primary_id,
            true,
            "copy",
            providers.to_vec(),
            &HashMap::new(),
        );
    }
    Ok(primary_id)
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
            providers,
        } => {
            let id = create_skill_in_library(&name, &description, &providers)?;
            view.selected_content = files::read(&id)?;
            view.selected_id = Some(id);
            view.notice = format!("已创建技能「{}」", name.trim());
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
        } => {
            library::set_skill_all_enabled(&id, enabled, "copy", providers, &HashMap::new())?;
            view.notice = if enabled {
                "已为全部目标工具启用".into()
            } else {
                "已为全部目标工具停用".into()
            };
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
                None,
                proxy.as_ref(),
            )?;
            view.notice = format!("已安装技能「{name}」");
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
                        });
                    }
                    Err(err) => updates.push(UpdateItemDto {
                        key,
                        status: "error".into(),
                        detail: err,
                    }),
                }
            }
            view.notice = format!("更新检查完成：发现 {available} 个可更新技能");
            view.updates = updates;
        }
        Action::UpdateSkill { id } => {
            if demo {
                return Err("离线样例模式不支持联网更新技能".into());
            }
            let outcome = skill_sources::update(&id, proxy.as_ref())?;
            view.notice = format!("已更新「{}」：{}", id.name, outcome.detail);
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
            for item in preview.items.iter().take(30) {
                let status = match item.status {
                    "installed" => "已安装",
                    "missing_remote" => "待从远端安装",
                    _ => "缺失",
                };
                lines.push(format!("- [{}] {}", status, item.name));
            }
            view.manifest_preview = lines.join("\n");
            view.notice = "清单差异预览完成".into();
        }
        Action::ListPresets => {
            view.presets = read_presets(demo)?
                .into_iter()
                .map(|p| PresetDto {
                    name: p.name,
                    count: p.enabled_matrix.len(),
                })
                .collect();
        }
        Action::SavePreset { name } => {
            let clean = name.trim().to_owned();
            if clean.is_empty() {
                return Err("请输入预设名称".into());
            }
            let (items, _) = load_library(demo)?;
            let mut matrix = std::collections::BTreeMap::new();
            for item in items.into_iter().filter(|i| !i.builtin) {
                let enabled: Vec<String> = item
                    .deployments
                    .into_iter()
                    .filter(|d| d.enabled)
                    .map(|d| d.provider)
                    .collect();
                if !enabled.is_empty() {
                    matrix.insert(item.key, enabled);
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
            view.presets = list
                .into_iter()
                .map(|p| PresetDto {
                    name: p.name,
                    count: p.enabled_matrix.len(),
                })
                .collect();
            view.notice = format!("已保存场景预设「{clean}」");
        }
        Action::DeletePreset { name } => {
            let mut list = read_presets(demo)?;
            list.retain(|p| p.name != name);
            write_presets(demo, &list)?;
            view.presets = list
                .into_iter()
                .map(|p| PresetDto {
                    name: p.name,
                    count: p.enabled_matrix.len(),
                })
                .collect();
            view.notice = format!("已删除场景预设「{name}」");
        }
        Action::ApplyPreset { name } => {
            let list = read_presets(demo)?;
            let Some(preset) = list.iter().find(|p| p.name == name) else {
                return Err("未找到指定预设".into());
            };
            let (items, installed) = load_library(demo)?;
            let mut updated = 0usize;
            for item in items.into_iter().filter(|i| !i.builtin) {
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
                        let _ = library::set_skill_provider_enabled(
                            &item.primary_id,
                            provider,
                            want,
                            "copy",
                        );
                        updated += 1;
                    }
                }
            }
            view.presets = list
                .into_iter()
                .map(|p| PresetDto {
                    name: p.name,
                    count: p.enabled_matrix.len(),
                })
                .collect();
            view.notice = format!("已应用预设「{name}」（变更 {updated} 处部署）");
        }
    }
    let (items, installed) = load_library(demo)?;
    view.items = items;
    view.installed_providers = installed;
    Ok(view)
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
