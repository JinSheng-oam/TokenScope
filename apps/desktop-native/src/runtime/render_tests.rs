use super::*;
use crate::{Analysis, Navigation, Page};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{LogicalPosition, PhysicalSize, PlatformError};
use std::fs;
use std::time::Instant;

struct TestPlatform(Rc<MinimalSoftwareWindow>);

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

fn frame(window: &AppWindow, name: &str) {
    for _ in 0..3 {
        slint::platform::update_timers_and_animations();
        window.window().take_snapshot().unwrap();
    }
    let Some(path) = std::env::var_os("TOKENSCOPE_CAPTURE_DIR") else {
        return;
    };
    let path = PathBuf::from(path);
    fs::create_dir_all(&path).unwrap();
    let buffer = window.window().take_snapshot().unwrap();
    let mut rgba = buffer.as_bytes().to_vec();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    let file = fs::File::create(path.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(file, buffer.width(), buffer.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&rgba)
        .unwrap();
}

fn click(window: &AppWindow, left: f32, top: f32) {
    let position = LogicalPosition::new(left, top);
    let button = slint::platform::PointerEventButton::Left;
    window
        .window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    window
        .window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    window
        .window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    slint::platform::update_timers_and_animations();
}

fn finish_load(state: &Rc<RefCell<RuntimeState>>, window: &AppWindow) {
    let start = Instant::now();
    while window.get_loading() || window.get_refreshing() {
        assert!(start.elapsed() < Duration::from_secs(5));
        let event = state
            .borrow()
            .controller
            .recv_timeout(Duration::from_secs(2))
            .unwrap();
        state.borrow_mut().handle_event(window, event);
    }
    assert!(!window.get_error_visible(), "{}", window.get_error_text());
}

fn finish_share(state: &Rc<RefCell<RuntimeState>>, window: &AppWindow) {
    let studio = window.global::<crate::Share>();
    let started = Instant::now();
    while studio.get_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "分享图超时");
        state.borrow_mut().poll_share(window);
        std::thread::park_timeout(Duration::from_millis(15));
    }
    assert_eq!(studio.get_message(), "");
}

#[test]
fn native_dashboard_interactions() {
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(render_and_test)
        .unwrap()
        .join()
        .unwrap();
}

fn render_and_test() {
    let host = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(TestPlatform(host.clone()))).unwrap();
    let temp = std::env::temp_dir().join(format!(
        "tokenscope-ui-test-{}-{}",
        std::process::id(),
        Local::now().timestamp_nanos_opt().unwrap()
    ));
    let path = temp.join("preferences.json");
    let (window, state) = create_window(DataMode::Demo, Some(path.clone()), None).unwrap();
    window.show().unwrap();
    let navigation = window.global::<Navigation>();
    navigation.set_custom_frame(true);
    host.set_size(PhysicalSize::new(1200, 800));
    finish_load(&state, &window);
    frame(&window, "overview");
    state.borrow_mut().begin_layout_editing(&window);
    frame(&window, "overview-edit-curve");
    state.borrow_mut().set_trend_view_mode(&window, "heatmap");
    frame(&window, "overview-edit-heatmap");
    state.borrow_mut().set_trend_view_mode(&window, "curve");
    state.borrow_mut().cancel_layout_edit(&window);
    assert_eq!(navigation.get_current().id, Page::Overview);
    assert_eq!(window.get_cards().row_count(), 5);
    let theme = window.global::<Theme>();
    for name in [
        "dashboard",
        "share",
        "closeWindow",
        "download",
        "chevronDown",
        "eyeOff",
    ] {
        assert!(
            theme.invoke_icon(name.into()).size().width > 0,
            "missing icon: {name}"
        );
    }
    assert_eq!(window.get_trend().curve_points.row_count(), 287);
    click(&window, 754.0, 22.0);
    finish_load(&state, &window);
    frame(&window, "week");
    assert_eq!(window.get_range_selected(), "7d");
    assert_eq!(window.get_trend().curve_points.row_count(), 7);
    window.invoke_range_requested("all".into());
    finish_load(&state, &window);
    navigation.invoke_action("privacy".into());
    assert!(window
        .get_project_rows()
        .row_data(0)
        .unwrap()
        .name
        .starts_with("项目 #"));
    assert!(window
        .get_session_rows()
        .row_data(0)
        .unwrap()
        .name
        .starts_with("会话 #"));
    assert!(
        preferences::load_from_path(&path)
            .preferences
            .display
            .privacy
    );
    navigation.invoke_theme_change("dark".into());
    frame(&window, "privacy-dark");
    navigation.invoke_action("privacy".into());
    navigation.invoke_theme_change("light".into());
    navigation.invoke_action("collapse".into());
    host.set_size(PhysicalSize::new(900, 620));
    frame(&window, "compact");
    navigation.invoke_action("collapse".into());
    host.set_size(PhysicalSize::new(1200, 800));
    frame(&window, "restored");
    let analysis = window.global::<Analysis>();
    click(&window, 1144.0, 82.0);
    assert!(window.get_export_open());
    frame(&window, "export-menu");
    click(&window, 250.0, 300.0);
    assert!(!window.get_export_open());
    click(&window, 1115.0, 266.0);
    assert_eq!(navigation.get_current().id, Page::Models);
    assert_eq!(analysis.get_rows().row_count(), 4);
    frame(&window, "models");
    let first = analysis.get_rows().row_data(0).unwrap();
    navigation.invoke_inspect(Page::Models, first.key.clone());
    assert!(analysis.get_details());
    assert_eq!(analysis.get_detail_name(), first.name);
    frame(&window, "model-details");
    window.invoke_dismiss_popups();
    analysis.invoke_change("page".into(), 2);
    assert_eq!(analysis.get_rows().row_data(0).unwrap().position, 5);
    analysis.invoke_search(first.name.clone());
    assert_eq!(analysis.get_paging().page, 1);
    assert!(analysis.get_rows().row_count() > 0);
    analysis.invoke_search("这个模型没有数据".into());
    assert_eq!(analysis.get_rows().row_count(), 0);
    analysis.invoke_search(Default::default());
    analysis.invoke_change("sort".into(), 1);
    assert_eq!(analysis.get_sort(), 1);
    navigation.invoke_navigate(Page::Projects);
    assert!(analysis.get_paging().pages >= 2);
    frame(&window, "projects");
    analysis.invoke_change("size".into(), 20);
    assert_eq!(analysis.get_paging().size, 20);
    navigation.invoke_action("privacy".into());
    assert!(analysis
        .get_rows()
        .row_data(0)
        .unwrap()
        .name
        .starts_with("项目 #"));
    navigation.invoke_action("privacy".into());
    navigation.invoke_navigate(Page::Tools);
    frame(&window, "tools");
    assert!(analysis.get_rows().row_count() > 0);
    navigation.invoke_navigate(Page::Quota);
    frame(&window, "quota");
    assert!(analysis.get_codex().row_count() > 0);
    assert!(analysis.get_antigravity().row_count() > 0);
    navigation.invoke_navigate(Page::Devices);
    frame(&window, "devices");
    let remote = analysis
        .get_rows()
        .iter()
        .find(|row| row.key.starts_with("device:"))
        .unwrap()
        .key;
    analysis.invoke_command("scope".into(), remote.clone());
    assert_eq!(window.get_selected_device_id(), remote);
    assert_eq!(navigation.get_current().id, Page::Overview);
    navigation.invoke_navigate(Page::Sessions);
    assert_eq!(analysis.get_sessions().row_count(), 0);
    navigation.invoke_navigate(Page::Quota);
    assert_eq!(analysis.get_codex().row_count(), 0);
    state.borrow_mut().select_device(&window, "all");
    navigation.invoke_navigate(Page::Sessions);
    frame(&window, "sessions");
    let count = analysis.get_sessions().row_count();
    assert!(count >= 5);
    let history = window.global::<crate::HistoryUi>();
    let completed = analysis
        .get_sessions()
        .iter()
        .find(|item| item.tool == "Codex" && item.tone != 4)
        .unwrap();
    navigation.invoke_inspect(Page::Sessions, completed.key.clone());
    assert!(analysis.get_details());
    history.invoke_command("open".into(), 0);
    assert!(history.get_open() && history.get_writable());
    assert_eq!(history.get_lines().row_count(), 4);
    frame(&window, "history");
    history.invoke_command("delete".into(), 0);
    assert!(!history.get_error().is_empty());
    history.invoke_command("edit".into(), 0);
    history.set_draft("  ".into());
    history.invoke_command("save".into(), 0);
    assert!(!history.get_error().is_empty());
    history.set_draft("示例\n已编辑".into());
    frame(&window, "history-edit");
    history.invoke_command("save".into(), 0);
    assert_eq!(
        history.get_lines().row_data(0).unwrap().text,
        "示例\n已编辑"
    );
    history.invoke_command("confirm".into(), 1);
    history.invoke_command("delete".into(), 1);
    assert_eq!(history.get_total(), 3);
    history.invoke_command("close".into(), 0);
    assert_eq!(history.get_lines().row_count(), 0);
    assert!(history.get_draft().is_empty());
    navigation.invoke_inspect(Page::Sessions, completed.key.clone());
    history.invoke_command("open".into(), 0);
    assert_eq!(history.get_total(), 3);
    history.invoke_command("remove".into(), 0);
    history.invoke_command("escape".into(), 0);
    assert!(history.get_open());
    history.invoke_command("close".into(), 0);
    analysis.invoke_change("tool".into(), 1);
    assert!((1..count).contains(&analysis.get_sessions().row_count()));
    analysis.invoke_change("clear".into(), 0);
    analysis.invoke_search("重构".into());
    assert_eq!(analysis.get_sessions().row_count(), 1);
    let session = analysis.get_sessions().row_data(0).unwrap();
    navigation.invoke_inspect(Page::Sessions, session.key.clone());
    assert!(analysis.get_details());
    frame(&window, "session-details");
    history.invoke_command("open".into(), 0);
    assert!(history.get_generating() && !history.get_writable());
    history.invoke_command("edit".into(), 0);
    assert!(history.get_draft().is_empty());
    navigation.invoke_action("privacy".into());
    assert!(!history.get_open());
    assert!(history.get_name().is_empty());
    assert_eq!(history.get_lines().row_count(), 0);
    history.invoke_command("open".into(), 0);
    assert!(!history.get_open());
    assert!(!analysis.get_details());
    assert_eq!(analysis.get_sessions().row_count(), count);
    assert!(analysis
        .get_sessions()
        .row_data(0)
        .unwrap()
        .name
        .starts_with("会话 #"));
    navigation.invoke_action("privacy".into());
    analysis.invoke_change("sort".into(), 2);
    assert!(!analysis.get_ascending());
    analysis.invoke_change("sort".into(), 2);
    assert!(analysis.get_ascending());
    navigation.invoke_navigate(Page::Overview);
    let studio = window.global::<crate::Share>();
    navigation.invoke_action("share".into());
    assert!(window.get_share_open());
    finish_share(&state, &window);
    assert_eq!(studio.get_pixel_width(), 1360);
    assert_eq!(studio.get_picture().size().width, 560);
    frame(&window, "share");
    studio.invoke_change("layout".into(), 1);
    studio.invoke_change("theme".into(), 1);
    studio.invoke_change("range".into(), 1);
    studio.invoke_change("trend".into(), 1);
    studio.invoke_change("flag".into(), 7);
    studio.invoke_change("flag".into(), 8);
    finish_share(&state, &window);
    assert_eq!(studio.get_pixel_width(), 2160);
    assert_eq!(window.get_range_selected(), "all");
    frame(&window, "share-wide");
    studio.invoke_change("layout".into(), 2);
    studio.invoke_change("theme".into(), 2);
    studio.invoke_change("trend".into(), 2);
    studio.invoke_change("scope".into(), 1);
    finish_share(&state, &window);
    assert_eq!(studio.get_pixel_width(), 1200);
    studio.invoke_action("close".into());
    assert!(!window.get_share_open());
    assert_eq!(studio.get_picture().size().width, 0);
    navigation.invoke_action("privacy".into());
    navigation.invoke_action("share".into());
    studio.invoke_change("flag".into(), 7);
    assert_eq!(studio.get_flags().row_data(7), Some(true));
    studio.invoke_action("close".into());
    navigation.invoke_action("privacy".into());
    navigation.invoke_navigate(Page::Settings);
    frame(&window, "settings");
    let accounts = window.global::<crate::Accounts>();
    assert_eq!(accounts.get_budgets().row_count(), 3);
    assert_eq!(accounts.get_subscriptions().row_count(), 3);
    accounts.invoke_command("preset".into(), "1".into(), true);
    assert_eq!(accounts.get_name(), "Claude Max");
    assert_eq!(accounts.get_amount(), "725");
    accounts.invoke_command("cancel".into(), "".into(), true);
    click(&window, 307.0, 214.0);
    frame(&window, "budget");
    accounts.invoke_command("edit".into(), "".into(), false);
    accounts.set_amount("0".into());
    accounts.set_name("演示预算".into());
    accounts.invoke_command("save".into(), "".into(), false);
    assert!(!accounts.get_error().is_empty());
    accounts.set_amount("72.5".into());
    accounts.invoke_command("save".into(), "".into(), false);
    finish_load(&state, &window);
    assert_eq!(accounts.get_budgets().row_count(), 4);
    let rule = accounts.get_budgets().row_data(3).unwrap();
    accounts.invoke_command("delete".into(), rule.key.clone(), false);
    assert_eq!(accounts.get_budgets().row_count(), 4);
    accounts.invoke_command("confirm".into(), rule.key.clone(), false);
    accounts.invoke_command("delete".into(), rule.key, false);
    finish_load(&state, &window);
    assert_eq!(accounts.get_budgets().row_count(), 3);
    accounts.invoke_command("edit".into(), "".into(), true);
    accounts.set_amount("145".into());
    accounts.set_name("演示订阅".into());
    accounts.set_day(15);
    accounts.invoke_command("save".into(), "".into(), true);
    finish_load(&state, &window);
    assert_eq!(accounts.get_subscriptions().row_count(), 4);
    let config = crate::finance::Config::get(
        &DataMode::Demo,
        &preferences::load_from_path(&path).preferences,
    );
    assert_eq!(config.plans[3].monthly_price_microusd, 20_000_000);
    assert_eq!(config.plans[3].billing_day, Some(15));
    accounts.set_threshold("3".into());
    accounts.invoke_setting("threshold".into(), true);
    assert_eq!(accounts.get_threshold(), "20");
    accounts.set_threshold("18".into());
    accounts.invoke_setting("threshold".into(), true);
    assert_eq!(accounts.get_threshold(), "18");
    let preferences_ui = window.global::<crate::PreferencesUi>();
    assert!(preferences_ui.get_diagnostics().row_count() >= 8);
    preferences_ui.invoke_change("toolbox".into(), 0);
    assert_eq!(navigation.get_items().row_count(), 8);
    assert_eq!(
        navigation.get_items().row_data(7).unwrap().id,
        Page::Settings
    );
    preferences_ui.invoke_change("navigation".into(), 1);
    preferences_ui.invoke_change("scale".into(), 3);
    preferences_ui.invoke_change("refresh".into(), 5);
    preferences_ui.invoke_change("rolling".into(), 1);
    preferences_ui.invoke_change("billing".into(), 31);
    finish_load(&state, &window);
    assert!(navigation.get_horizontal());
    assert_eq!(preferences_ui.get_refresh_seconds(), 0);
    assert_eq!(theme.get_scale(), 1.2);
    assert!(theme.get_rolling());
    preferences_ui.set_exchange("7.150123".into());
    preferences_ui.invoke_action("rate".into());
    assert_eq!(
        state.borrow().settings.display_currency().rate_millionths,
        7_150_123
    );
    preferences_ui.invoke_change("currency".into(), 0);
    preferences_ui.invoke_change("decimals".into(), 4);
    assert_eq!(state.borrow().settings.display_currency().decimal_places, 4);
    assert_eq!(
        state.borrow().settings.display_currency().rate_millionths,
        1_000_000
    );
    let saved = preferences::load_from_path(&path).preferences.display;
    assert!(saved.horizontal && saved.rolling && !saved.toolbox);
    assert_eq!(saved.billing_day, 31);
    assert_eq!(saved.rate_millionths, 7_150_123);
    frame(&window, "settings-horizontal");
    navigation.invoke_navigate(Page::Overview);
    frame(&window, "overview-horizontal");
    preferences_ui.invoke_change("toolbox".into(), 1);
    preferences_ui.invoke_change("scale".into(), 1);
    assert_eq!(navigation.get_toolbox().row_count(), 4);
    frame(&window, "top-navigation");
    host.set_size(PhysicalSize::new(830, 610));
    frame(&window, "top-compact");
    host.set_size(PhysicalSize::new(1280, 820));
    preferences_ui.invoke_change("navigation".into(), 0);
    preferences_ui.invoke_change("decimals".into(), 2);
    navigation.invoke_navigate(Page::Pricing);
    let prices = window.global::<crate::Pricing>();
    let deadline = Instant::now() + Duration::from_secs(6);
    while prices.get_loading() {
        assert!(Instant::now() < deadline);
        state.borrow_mut().poll_prices(&window);
        std::thread::yield_now();
    }
    assert_eq!(prices.get_paging().total, 11);
    assert!(prices.get_rows().row_data(0).unwrap().manual);
    frame(&window, "pricing");
    prices.invoke_select("page".into(), 2);
    assert_eq!(prices.get_rows().row_count(), 1);
    prices.invoke_search("haiku   anth".into());
    assert_eq!(prices.get_paging().total, 1);
    prices.invoke_command("reset".into(), "".into());
    prices.invoke_command("edit".into(), "".into());
    prices.set_vendor("custom".into());
    prices.set_identifier("native-code".into());
    prices.set_input("1.0000000007".into());
    prices.set_output("0".into());
    prices.invoke_command("save".into(), "".into());
    assert!(!prices.get_validation().is_empty());
    prices.set_input("0.000000001".into());
    prices.invoke_command("save".into(), "".into());
    assert_eq!(prices.get_paging().total, 12);
    prices.invoke_command("manual".into(), "".into());
    assert_eq!(prices.get_rows().row_count(), 2);
    prices.invoke_command("edit".into(), "custom/native-code".into());
    assert_eq!(prices.get_input(), "0.000000001");
    prices.set_output("2".into());
    prices.invoke_command("save".into(), "".into());
    assert_eq!(prices.get_paging().total, 2);
    assert_eq!(
        preferences::load_from_path(&path).preferences.pricing["demo"].manual_entries[0]
            .output_rate_nanos,
        Some(2_000_000_000)
    );
    prices.invoke_command("confirm".into(), "custom/native-code".into());
    prices.invoke_command("delete".into(), "custom/native-code".into());
    prices.invoke_command("reset".into(), "".into());
    assert_eq!(prices.get_paging().total, 11);
    preferences_ui.invoke_change("currency".into(), 1);
    prices.invoke_command("edit".into(), "custom/internal-coder-v2".into());
    frame(&window, "pricing-edit");

    navigation.invoke_navigate(Page::Instructions);
    let instr = window.global::<crate::InstructionsUi>();
    let wait_instr = |state: &Rc<RefCell<RuntimeState>>, window: &AppWindow| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while instr.get_busy() {
            assert!(Instant::now() < deadline, "instructions worker timed out");
            state.borrow_mut().poll_instructions(window);
            std::thread::yield_now();
        }
    };
    wait_instr(&state, &window);
    assert!(instr.get_available() && instr.get_shared_loaded());
    assert!(instr.get_shared_targets().row_count() >= 5);
    assert_eq!(instr.get_shared_selected_count(), 2);
    frame(&window, "instructions-shared");

    // Edit draft -> verify unsaved guard blocks leaving page
    let orig_draft = instr.get_shared_draft();
    instr.set_shared_draft("# 修改测试\n".into());
    instr.invoke_draft_edited("# 修改测试\n".into());
    assert!(instr.get_shared_dirty());
    navigation.invoke_navigate(Page::Overview);
    assert_eq!(navigation.get_current().id, Page::Instructions);
    assert_eq!(instr.get_confirm_kind(), "leave-page");
    instr.invoke_command("confirm-cancel".into(), "".into());
    assert!(instr.get_confirm_kind().is_empty());

    // Save draft, preview, apply, restore
    instr.invoke_shared_command("save".into(), "".into());
    wait_instr(&state, &window);
    assert!(!instr.get_shared_dirty());
    instr.invoke_shared_command("preview".into(), "".into());
    wait_instr(&state, &window);
    assert_eq!(instr.get_shared_changes().row_count(), 2);
    frame(&window, "instructions-preview");
    instr.invoke_shared_command("apply".into(), "".into());
    wait_instr(&state, &window);
    assert!(instr.get_shared_has_initialized_selected());
    instr.set_shared_draft(orig_draft.clone());
    instr.invoke_draft_edited(orig_draft);
    instr.invoke_shared_command("save".into(), "".into());
    wait_instr(&state, &window);

    // Switch to local instructions tab
    instr.invoke_command("subtab".into(), "1".into());
    wait_instr(&state, &window);
    assert!(!instr.get_shared_tab());
    assert!(instr.get_entries().row_count() >= 2);
    frame(&window, "instructions-local");

    // Switch provider to Claude Code
    instr.invoke_command("provider".into(), "1".into());
    wait_instr(&state, &window);
    assert_eq!(instr.get_provider_index(), 1);
    instr.invoke_command("provider".into(), "0".into());
    wait_instr(&state, &window);

    navigation.invoke_navigate(Page::Skills);
    let skills = window.global::<crate::SkillsUi>();
    let wait_skills = |state: &Rc<RefCell<RuntimeState>>, window: &AppWindow| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while skills.get_busy() {
            assert!(Instant::now() < deadline, "skills worker timed out");
            state.borrow_mut().poll_skills(window);
            std::thread::yield_now();
        }
    };
    wait_skills(&state, &window);
    assert!(skills.get_available() && skills.get_loaded());
    assert!(skills.get_total_count() >= 4);
    frame(&window, "skills");

    let first_skill = skills.get_rows().row_data(0).unwrap();
    skills.invoke_command("open".into(), first_skill.key);
    wait_skills(&state, &window);
    assert!(skills.get_detail_open());
    assert!(!skills.get_detail_content().is_empty());
    frame(&window, "skills-detail");
    skills.invoke_command("close-detail".into(), "".into());
    assert!(!skills.get_detail_open());

    skills.invoke_command("view-mode".into(), "1".into());
    frame(&window, "skills-list");
    skills.invoke_command("view-mode".into(), "2".into());
    frame(&window, "skills-grouped");
    skills.invoke_command("open-tools".into(), "0".into());
    assert_eq!(skills.get_panel(), "tools");
    assert_eq!(skills.get_tools_tab(), 0);
    frame(&window, "skills-tools");
    skills.invoke_command("open-trash".into(), "".into());
    wait_skills(&state, &window);
    assert_eq!(skills.get_panel(), "tools");
    assert_eq!(skills.get_tools_tab(), 2);
    skills.invoke_command("open-presets".into(), "".into());
    wait_skills(&state, &window);
    assert_eq!(skills.get_panel(), "tools");
    assert_eq!(skills.get_tools_tab(), 3);
    skills.set_preset_name("日常开发".into());
    skills.invoke_command("save-preset".into(), "".into());
    wait_skills(&state, &window);
    assert_eq!(skills.get_presets().row_count(), 1);
    skills.invoke_command("delete-preset".into(), "日常开发".into());
    wait_skills(&state, &window);
    assert_eq!(skills.get_presets().row_count(), 0);
    skills.invoke_command("view-mode".into(), "0".into());
    skills.invoke_command("panel".into(), "".into());

    navigation.invoke_navigate(Page::Mcp);
    let mcp = window.global::<crate::McpUi>();
    let wait_mcp = |state: &Rc<RefCell<RuntimeState>>, window: &AppWindow| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while mcp.get_busy() {
            assert!(Instant::now() < deadline, "mcp worker timed out");
            state.borrow_mut().poll_mcp(window);
            std::thread::yield_now();
        }
    };
    wait_mcp(&state, &window);
    assert!(mcp.get_available() && mcp.get_loaded());
    assert!(mcp.get_total_count() >= 1);
    frame(&window, "mcp");

    // Add a new stdio MCP server and verify it appears
    mcp.invoke_command("new".into(), "".into());
    mcp.set_edit_name("demo-notes".into());
    mcp.set_edit_command("npx".into());
    mcp.set_edit_args("-y sample-notes".into());
    mcp.invoke_command("save".into(), "".into());
    wait_mcp(&state, &window);
    assert!(mcp.get_total_count() >= 2);

    // Switch to raw config mode
    mcp.invoke_command("mode".into(), "1".into());
    wait_mcp(&state, &window);
    assert!(mcp.get_raw_mode());
    assert!(!mcp.get_raw_draft().is_empty());
    frame(&window, "mcp-raw");

    // Switch back and delete demo-notes
    mcp.invoke_command("mode".into(), "0".into());
    wait_mcp(&state, &window);
    mcp.invoke_command("delete-confirm".into(), "demo-notes".into());
    mcp.invoke_command("delete-confirm-yes".into(), "".into());
    wait_mcp(&state, &window);

    window.hide().unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_dir(temp).unwrap();
}
