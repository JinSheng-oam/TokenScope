use crate::{
    agent::{start_agent_inner, stop_agent_for_update},
    state::{AgentProcess, AppLifecycle},
};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tauri::{
    ipc::Channel,
    utils::{config::BundleType, platform::bundle_type},
    AppHandle, Manager,
};
use tauri_plugin_updater::UpdaterExt;

const REPOSITORY: &str = "https://github.com/JinSheng-oam/TokenScope";
const RELEASES: &str = "https://github.com/JinSheng-oam/TokenScope/releases";
pub(crate) const API_REPOSITORY: &str = "https://api.github.com/repos/JinSheng-oam/TokenScope";
const TIMEOUT: Duration = Duration::from_secs(8);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const UPDATE_MANIFEST: &str = "latest.json";

#[derive(Default)]
pub(crate) struct ProjectInstall(AtomicBool);

struct InstallGuard<'a>(&'a AtomicBool);

impl Drop for InstallGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
}

#[derive(Serialize)]
pub(crate) struct ProjectUpdate {
    latest_version: String,
    update_available: bool,
    can_install: bool,
}

impl Release {
    fn compare(&self, current: &Version, install_supported: bool) -> Result<ProjectUpdate, String> {
        let tag = self.tag_name.strip_prefix('v').unwrap_or(&self.tag_name);
        let latest = Version::parse(tag).map_err(|_| "GitHub 发布标签不是有效的版本号")?;
        let update_available = latest.cmp_precedence(current).is_gt();
        Ok(ProjectUpdate {
            latest_version: latest.to_string(),
            update_available,
            can_install: update_available
                && install_supported
                && self.tag_name.starts_with('v')
                && latest.pre.is_empty()
                && latest.build.is_empty()
                && self
                    .assets
                    .iter()
                    .any(|asset| asset.name == UPDATE_MANIFEST),
        })
    }
}

fn update_target(app: &AppHandle) -> Option<(String, &'static str)> {
    let updater = app.config().plugins.0.get("updater")?;
    if cfg!(debug_assertions) || updater.get("pubkey")?.as_str()?.trim().is_empty() {
        return None;
    }
    let (installer, suffix) = match bundle_type()? {
        BundleType::Msi => ("msi", ".msi"),
        BundleType::Nsis => ("nsis", "-setup.exe"),
        BundleType::AppImage => ("appimage", ".AppImage"),
        BundleType::Deb => ("deb", ".deb"),
        BundleType::App => ("app", ".app.tar.gz"),
        _ => return None,
    };
    Some((
        format!("{}-{installer}", tauri_plugin_updater::target()?),
        suffix,
    ))
}

#[derive(Deserialize)]
struct LatestManifest {
    version: String,
}

#[tauri::command]
pub(crate) async fn check_project_update(app: AppHandle) -> Result<Option<ProjectUpdate>, String> {
    let network = crate::update_network::load_config(&app);
    let client = crate::update_network::build_update_check_client(&network)?;
    let current = app.package_info().version.clone();
    let install_supported = update_target(&app).is_some();

    // Prefer direct latest.json asset download to avoid unauthenticated GitHub API rate limits (60/h).
    if let Ok(manifest_resp) = client
        .get(format!("{RELEASES}/latest/download/{UPDATE_MANIFEST}"))
        .send()
        .await
    {
        if manifest_resp.status().is_success() {
            if let Ok(manifest) = manifest_resp.json::<LatestManifest>().await {
                let raw = manifest
                    .version
                    .strip_prefix('v')
                    .unwrap_or(&manifest.version);
                if let Ok(latest) = Version::parse(raw) {
                    let update_available = latest.cmp_precedence(&current).is_gt();
                    return Ok(Some(ProjectUpdate {
                        latest_version: latest.to_string(),
                        update_available,
                        can_install: update_available
                            && install_supported
                            && latest.pre.is_empty()
                            && latest.build.is_empty(),
                    }));
                }
            }
        }
    }

    let response = client
        .get(format!("{API_REPOSITORY}/releases/latest"))
        .send()
        .await
        .map_err(|_| "无法连接 GitHub，请检查网络后重试")?;
    let release = match response.status().as_u16() {
        200 => response
            .json::<Release>()
            .await
            .map_err(|_| "无法读取 GitHub 发布信息")?,
        404 => {
            // GitHub also returns 404 when the repository is not publicly accessible.
            let repository = client
                .get(API_REPOSITORY)
                .send()
                .await
                .map_err(|_| "无法连接 GitHub，请检查网络后重试")?;
            return match repository.status().as_u16() {
                200 => Ok(None),
                404 => Err("GitHub 仓库目前无法公开访问".into()),
                status => Err(format!("GitHub 更新查询失败（HTTP {status}）")),
            };
        }
        status => return Err(format!("GitHub 更新查询失败（HTTP {status}）")),
    };
    release
        .compare(&app.package_info().version, update_target(&app).is_some())
        .map(Some)
}

#[derive(Clone, Serialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub(crate) enum InstallProgress {
    Downloading { received: u64, total: Option<u64> },
    Installing,
}

#[tauri::command]
pub(crate) async fn install_project_update(
    app: AppHandle,
    version: String,
    progress: Channel<InstallProgress>,
) -> Result<(), String> {
    let (target, suffix) = update_target(&app).ok_or("当前安装方式只能手动更新")?;
    let version = Version::parse(&version).map_err(|_| "更新版本号无效")?;
    if !version.cmp_precedence(&app.package_info().version).is_gt()
        || !version.pre.is_empty()
        || !version.build.is_empty()
    {
        return Err("请选择较新的正式版本".into());
    }
    let install = app.state::<ProjectInstall>();
    install
        .0
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| "更新已在进行中")?;
    let _guard = InstallGuard(&install.0);

    let release_path = format!("/JinSheng-oam/TokenScope/releases/download/v{version}/");
    let endpoint = format!("https://github.com{release_path}{UPDATE_MANIFEST}")
        .parse()
        .map_err(|_| "更新清单地址无效")?;
    let network = crate::update_network::load_config(&app);
    let builder = app
        .updater_builder()
        .target(target)
        .timeout(TIMEOUT)
        .configure_client(|client| client.https_only(true))
        .endpoints(vec![endpoint])
        .map_err(|error| format!("无法初始化应用更新：{error}"))?;
    let builder = crate::update_network::apply_updater_proxy(builder, &network)?;
    let updater = builder
        .build()
        .map_err(|error| format!("无法初始化应用更新：{error}"))?;
    let mut update = updater
        .check()
        .await
        .map_err(|error| format!("无法读取此安装包的更新清单：{error}"))?
        .ok_or("此版本暂不可安装，请重新检查更新")?;
    if update.version != version.to_string()
        || !valid_download_url(&update.download_url, &release_path, suffix)
    {
        return Err("更新清单中的版本或安装包地址不匹配".into());
    }
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    let _ = progress.send(InstallProgress::Downloading {
        received: 0,
        total: None,
    });
    let mut received = 0_u64;
    let mut last_reported = None::<Instant>;
    let bytes = update
        .download(
            |chunk, total| {
                received += chunk as u64;
                if last_reported.is_none_or(|at| at.elapsed() >= Duration::from_millis(120)) {
                    last_reported = Some(Instant::now());
                    let _ = progress.send(InstallProgress::Downloading { received, total });
                }
            },
            || {},
        )
        .await
        .map_err(|error| format!("下载或校验更新失败：{error}"))?;

    let _ = progress.send(InstallProgress::Installing);
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || apply_update(&handle, update, &bytes))
        .await
        .map_err(|error| format!("应用更新任务异常：{error}"))?
}

fn valid_download_url(url: &reqwest::Url, release_path: &str, suffix: &str) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("github.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.path().strip_prefix(release_path).is_some_and(|name| {
            if suffix == ".app.tar.gz" {
                name == "TokenScope.app.tar.gz"
            } else {
                name.starts_with("TokenScope_") && name.ends_with(suffix) && !name.contains('/')
            }
        })
}

fn apply_update(
    app: &AppHandle,
    update: tauri_plugin_updater::Update,
    bytes: &[u8],
) -> Result<(), String> {
    let lifecycle = app.state::<AppLifecycle>();
    let process = app.state::<AgentProcess>();
    let had_child = {
        let child = process.child.lock().map_err(|_| "Agent 进程状态锁损坏")?;
        lifecycle.installing_update.store(true, Ordering::SeqCst);
        child.is_some()
    };
    let result = stop_agent_for_update(app, &process).and_then(|()| {
        update
            .install(bytes)
            .map_err(|error| format!("安装更新失败：{error}"))
    });
    if result.is_ok() {
        lifecycle.quit_requested.store(true, Ordering::SeqCst);
        app.request_restart();
    } else {
        lifecycle.installing_update.store(false, Ordering::SeqCst);
        if had_child {
            let zone = iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".to_owned());
            if let Err(error) = start_agent_inner(app, &zone, &process) {
                eprintln!("TokenScope Agent resume warning: {error}");
            }
        }
    }
    result
}

#[tauri::command]
pub(crate) async fn open_project_page(releases: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        open::that_detached(if releases { RELEASES } else { REPOSITORY })
            .map_err(|_| "无法打开默认浏览器".to_owned())
    })
    .await
    .map_err(|_| "无法打开默认浏览器".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_release_tags_using_semver_precedence() {
        let cases = [
            ("v0.10.0", "0.9.9", true),
            ("v0.10.0", "0.10.0-rc.1", true),
            ("0.10.0", "0.10.0+local", false),
            ("v0.9.9", "0.10.0", false),
        ];
        for (tag_name, current, update_available) in cases {
            let update = Release {
                tag_name: tag_name.into(),
                assets: vec![],
            }
            .compare(&Version::parse(current).unwrap(), true)
            .unwrap();
            assert_eq!(update.update_available, update_available);
        }
        assert!(Release {
            tag_name: "nightly".into(),
            assets: vec![],
        }
        .compare(&Version::new(0, 1, 0), true)
        .is_err());
    }

    #[test]
    fn only_offers_in_app_install_for_releases_with_update_manifest() {
        let current = Version::new(0, 1, 6);
        let mut release = Release {
            tag_name: "v0.1.7".into(),
            assets: vec![],
        };
        assert!(!release.compare(&current, true).unwrap().can_install);
        release.assets.push(ReleaseAsset {
            name: UPDATE_MANIFEST.into(),
        });
        assert!(release.compare(&current, true).unwrap().can_install);
        assert!(!release.compare(&current, false).unwrap().can_install);
        assert!(
            !release
                .compare(&Version::new(0, 1, 7), true)
                .unwrap()
                .can_install
        );
    }

    #[test]
    fn only_accepts_the_matching_installer_in_the_project_release() {
        let path = "/JinSheng-oam/TokenScope/releases/download/v0.1.7/";
        let valid = format!("https://github.com{path}TokenScope_0.1.7_x64-setup.exe");
        assert!(valid_download_url(
            &valid.parse().unwrap(),
            path,
            "-setup.exe"
        ));
        assert!(!valid_download_url(&valid.parse().unwrap(), path, ".msi"));
        let mac = format!("https://github.com{path}TokenScope.app.tar.gz");
        assert!(valid_download_url(
            &mac.parse().unwrap(),
            path,
            ".app.tar.gz"
        ));
        for invalid in [
            valid.replace("https:", "http:"),
            valid.replace("github.com", "example.org"),
            valid.replace("v0.1.7/", "v0.1.6/"),
            valid.replace("/TokenScope/releases", "/Mirror/releases"),
        ] {
            assert!(!valid_download_url(
                &invalid.parse().unwrap(),
                path,
                "-setup.exe"
            ));
        }
    }
}
