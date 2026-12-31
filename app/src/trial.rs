//! 便携环境和试用隔离。区分安装代次、身份、数据目录、启动方式和窗口生命周期。
use crate::gitops::{self, Res};
use std::{
    env, fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};

pub const ZONE: &str = if crate::places::ACTIVE {
    "独立工作树"
} else {
    "试验项目"
};
pub const SEED: &str = "星屿便签";
pub const DATA: &str = if crate::places::ACTIVE {
    "本机数据"
} else {
    "开发数据"
};
pub const LOCK: &str = if crate::places::PUBLIC {
    ""
} else if crate::places::OFFICIAL {
    "仅限版本画布 G2 正式通道回归"
} else if cfg!(feature = "lab") {
    if crate::places::ACTIVE {
        "仅限版本画布 G2 空库回归"
    } else {
        "仅限版本画布 G2 自动回归"
    }
} else if crate::places::ACTIVE {
    "仅限版本画布 G2 空库预览"
} else {
    "仅限版本画布 G2 开发构建隔离试用"
};
pub const TITLE: &str = env!("VC_PRODUCT");
const FAMILY: &str = "Canvai1337/version-canvas.g2.stable";
pub fn matches_package(home: &Path) -> bool {
    let (file, expected) = if crate::places::PUBLIC {
        (home.join(DATA).join("程序系列"), FAMILY)
    } else {
        (home.join("隔离试用.txt"), LOCK)
    };
    match_marker(&file, expected)
}
fn match_marker(file: &Path, expected: &str) -> bool {
    use std::io::Read;
    let mut raw = String::new();
    crate::vault::file(file)
        .is_ok_and(|f| f.take(512).read_to_string(&mut raw).is_ok() && raw.len() < 512)
        && raw.trim_start_matches('\u{feff}').trim() == expected
}
fn initialize_public(home: &Path, exe: &Path) -> Res<()> {
    let _pin = crate::vault::Tree::new(home)?;
    if home.join("隔离试用.txt").symlink_metadata().is_ok()
        || home.join("扫描目录.txt").symlink_metadata().is_ok()
        || home.join("版本画布.exe").symlink_metadata().is_ok()
        || exe != home.join("version-canvas.exe")
    {
        return Err("请在全新目录中打开原名为 version-canvas.exe 的便携程序。".into());
    }
    let data = home.join("本机数据");
    if data.try_exists().map_err(|_| "无法检查数据位置。")? {
        if !plain(&data) || !match_marker(&data.join("程序系列"), FAMILY) {
            return Err(
                "已有数据目录属于其他版本或标识损坏。请保留原件，另选新的安装目录。".into(),
            );
        }
        return Ok(());
    }
    for name in [
        "设置.json",
        "独立工作树",
        "本机备份库",
        "恢复演练",
        "登记位置",
    ] {
        if home.join(name).symlink_metadata().is_ok() {
            return Err("检测到其他程序的数据。请在新的空文件夹中解压运行。".into());
        }
    }
    fs::create_dir(&data).map_err(|_| "无法创建本机数据。请解压到有写入权限的文件夹后再试。")?;
    let _pin = crate::vault::Tree::new(&data)?;
    use std::io::Write;
    fs::File::create_new(data.join("程序系列"))
        .and_then(|mut f| {
            f.write_all(FAMILY.as_bytes())?;
            f.sync_all()
        })
        .map_err(|_| "无法保存程序标识，请检查磁盘空间和目录权限。".to_string())
}
pub fn executable_dir() -> PathBuf {
    env::current_exe().unwrap().parent().unwrap().to_owned()
}

fn plain(p: &Path) -> bool {
    p.symlink_metadata()
        .is_ok_and(|m| m.file_attributes() & 0x400 == 0)
}
pub fn init_env() -> Res<PathBuf> {
    let home = executable_dir();
    #[cfg(feature = "lab")]
    crate::lab::require_sandbox(&home)?;
    if home.join("版本画布2.0.2试用.exe").exists()
        || home
            .join(if crate::places::ACTIVE {
                "开发数据"
            } else {
                "本机数据"
            })
            .exists()
        || home.join("试用数据").exists()
        || home.join("版本画布2.0.1试用.exe").exists()
        || home.join("版本画布2.0试用.exe").exists()
        || home.join("版本画布1.9试用.exe").exists()
        || home.join("版本画布1.8试用.exe").exists()
        || home.join("版本画布1.7.1试用.exe").exists()
        || home.join("版本画布1.7试用.exe").exists()
        || home.join("扫描目录.txt").exists()
        || home.join("版本画布.exe").exists()
        || (!crate::places::PUBLIC && !matches_package(&home))
        || home
            .ancestors()
            .any(|p| p.join(".git").exists() || !plain(p))
        || home
            .ancestors()
            .skip(1)
            .any(|p| p.join("隔离试用.txt").exists() || p.join("版本画布.exe").exists())
    {
        return Err("请在独立目录中运行，不能和其他版本或已有仓库混用。".into());
    }
    if crate::places::PUBLIC {
        initialize_public(&home, &env::current_exe().map_err(|_| "程序位置不可用。")?)?;
    }
    // 在 Tauri 创建任何线程前初始化，只影响本进程。
    for (n, _) in env::vars_os() {
        if n.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
            env::remove_var(n)
        }
    }
    for (k, v) in [
        ("CANVAS_TRIAL17", "1"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "NUL"),
        ("GIT_CONFIG_COUNT", "4"),
        ("GIT_CONFIG_KEY_0", "core.hooksPath"),
        ("GIT_CONFIG_VALUE_0", "NUL"),
        ("GIT_CONFIG_KEY_1", "core.fsmonitor"),
        ("GIT_CONFIG_VALUE_1", "false"),
        ("GIT_CONFIG_KEY_2", "core.autocrlf"),
        ("GIT_CONFIG_VALUE_2", "false"),
        ("GIT_CONFIG_KEY_3", "commit.gpgSign"),
        ("GIT_CONFIG_VALUE_3", "false"),
        ("GIT_NO_LAZY_FETCH", "1"),
        ("GIT_ALLOW_PROTOCOL", ""),
        ("GIT_ATTR_NOSYSTEM", "1"),
    ] {
        if !crate::places::PUBLIC || !matches!(k, "GIT_CONFIG_NOSYSTEM" | "GIT_CONFIG_GLOBAL") {
            env::set_var(k, v)
        }
    }
    let data = home.join(DATA);
    if crate::places::ACTIVE {
        if !crate::places::PUBLIC {
            dir(&home.join(crate::places::ORIGINALS))?;
        }
        dir(&home.join(crate::samples::LIB))?;
    }
    for p in [
        &data,
        &home.join(ZONE),
        &data.join("临时"),
        &data.join("WebView"),
    ] {
        dir(p)?
    }
    for name in [
        "项目.sqlite3",
        "项目.sqlite3-wal",
        "项目.sqlite3-shm",
        "项目.sqlite3-journal",
        "后台编号",
    ] {
        let file = data.join(name);
        if file.symlink_metadata().is_ok() && !plain(&file) {
            return Err("拒绝链接形式的数据文件".into());
        }
    }
    for name in ["设置.json", "设置.json.new"] {
        let file = home.join(name);
        if file.symlink_metadata().is_ok() && !plain(&file) {
            return Err("设置不能为链接".into());
        }
    }
    env::set_var("WEBVIEW2_USER_DATA_FOLDER", data.join("WebView"));
    env::set_var("CANVAS_AI_HOME", data.join("不接入真实会话"));
    env::set_var("TEMP", data.join("临时"));
    env::set_var("TMP", data.join("临时"));
    Ok(home.join(ZONE))
}
fn dir(p: &Path) -> Res<()> {
    if !p.exists() {
        fs::create_dir(p).map_err(|e| e.to_string())?
    }
    if !p.is_dir() || !plain(p) {
        return Err("目录不可用或存在重解析点".into());
    }
    Ok(())
}

// 仅初始化隔离样本；不识别用户拷入的其他仓库。配置与工作树反向链接须一致。
const CONFIG:&str="[core]\n\trepositoryformatversion = 0\n\tfilemode = false\n\tbare = false\n\tlogallrefupdates = true\n\tsymlinks = false\n\tignorecase = true\n[user]\n\tname = Canvas Trial\n\temail = trial@example.invalid\n";
pub fn bootstrap(root: &Path) -> Res<PathBuf> {
    let p = root.join(SEED);
    if !p.exists() {
        fs::create_dir(&p).map_err(|e| e.to_string())?;
        gitops::must(&p, &["init", "--template=", "-b", "main"], None)?;
        let write =
            |name: &str, text: &str| fs::write(p.join(name), text).map_err(|e| e.to_string());
        write(".git/config", CONFIG)?;
        write(
            ".gitignore",
            ".env*\ncredentials.json\n*.log\n*.key\n.cache/\ndist/\nnode_modules/\n",
        )?;
        write(
            "说明.md",
            "# 星屿便签 · 隔离练习\n\n在「任务与存档」登记任务，再修改这里，结束任务后预览存档建议。\n",
        )?;
        write("便签.txt", "周末去看海\n记得带相机\n")?;
        let save = |msg: &str| -> Res<()> {
            gitops::must(
                &p,
                &["add", "--", ".gitignore", "说明.md", "便签.txt"],
                None,
            )?;
            gitops::must(&p, &["commit", "-m", msg, "-m", "AI: Codex"], None)?;
            Ok(())
        };
        save("建立独立便签练习项目")?;
        write("便签.txt", "周末去看海\n记得带相机\n看看天气预报\n")?;
        save("补上出行提醒")?;
        gitops::must(&p, &["tag", "稳定起点"], None)?;
        gitops::must(&p, &["branch", "试-Codex-周末清单"], None)?;
    }
    validate(root, &p)?;
    Ok(p)
}

pub fn validate(root: &Path, p: &Path) -> Res<()> {
    if crate::places::ACTIVE {
        return crate::places::workspaces::authorized(p);
    }
    let err = "不在隔离试验区，或仓库位置、配置已改变，请核查。";
    if p.parent() != Some(root)
        || p.file_name()
            .is_none_or(|n| n.to_string_lossy().contains(':'))
        || !plain(root)
        || !plain(p)
        || !plain(&p.join(".git"))
    {
        return Err(err.into());
    }
    let seed = root.join(SEED);
    let git = seed.join(".git");
    if !plain(&seed)
        || !plain(&git)
        || !plain(&git.join("config"))
        || fs::read_to_string(git.join("config")).as_deref().ok() != Some(CONFIG)
    {
        return Err(err.into());
    }
    if !git.is_dir() || git.join("commondir").try_exists().unwrap_or(true) {
        return Err(err.into());
    }
    for name in [
        "objects",
        "refs",
        "info",
        "HEAD",
        "index",
        "worktrees",
        "objects/info",
        "refs/heads",
        "refs/tags",
        "refs/canvas",
        "refs/canvas/auto",
        "logs",
        "logs/refs",
        "logs/refs/heads",
        "logs/HEAD",
        "packed-refs",
        "config.worktree",
    ] {
        let d = git.join(name);
        if d.symlink_metadata().is_ok() && !plain(&d) {
            return Err(err.into());
        }
    }
    if git.join("objects/info/alternates").exists() {
        return Err(err.into());
    }
    if p != seed {
        let file = p.join(".git");
        let text = fs::read_to_string(&file).map_err(|_| err)?;
        let d = Path::new(text.trim().strip_prefix("gitdir: ").ok_or(err)?);
        if d.parent() != Some(&git.join("worktrees"))
            || !plain(d)
            || !plain(&d.join("commondir"))
            || !plain(&d.join("gitdir"))
            || ["HEAD", "index", "logs", "logs/HEAD", "config.worktree"]
                .iter()
                .any(|n| d.join(n).symlink_metadata().is_ok() && !plain(&d.join(n)))
            || fs::read_to_string(d.join("commondir"))
                .map_err(|_| err)?
                .trim()
                != "../.."
            || Path::new(
                fs::read_to_string(d.join("gitdir"))
                    .map_err(|_| err)?
                    .trim(),
            ) != file
        {
            return Err(err.into());
        }
    }
    Ok(())
}

pub fn known(root: &Path) -> Vec<PathBuf> {
    if crate::places::ACTIVE {
        return crate::places::workspaces::known();
    }
    let mut paths = vec![];
    if let Ok(list) = fs::read_dir(root) {
        for e in list.flatten() {
            let p = e.path();
            if validate(root, &p).is_ok() {
                paths.push(p)
            }
        }
    }
    paths.sort_by_key(|p| (p != &root.join(SEED), p.clone()));
    paths
}

use crate::{inventory, App};
pub fn monitor(app: App) {
    inventory::monitor(app)
}
// 仅托盘启动时保持本机接口和任务监测，首次显示再创建 WebView。
pub enum Page {
    Home,
    Tasks,
    Updates,
}
impl Page {
    fn event(&self) -> Option<&'static str> {
        match self {
            Self::Home => None,
            Self::Tasks => Some("canvas-open-tasks"),
            Self::Updates => Some("canvas-open-updates"),
        }
    }
}
pub fn window(
    h: &tauri::AppHandle,
    visible: bool,
    page: Page,
) -> tauri::Result<tauri::WebviewWindow> {
    use tauri::{Manager, WebviewWindowBuilder};
    let mut builder = WebviewWindowBuilder::from_config(h, &h.config().app.windows[0])?
        .data_directory(executable_dir().join(DATA).join("WebView"))
        .visible(visible)
        .focused(visible);
    #[cfg(feature = "lab")]
    {
        builder = builder.visible(false).focused(false).skip_taskbar(true);
    }
    builder = builder.initialization_script(format!(
        "window.canvasPortable={};window.canvasOfficial={};window.canvasVersion={};",
        crate::places::ACTIVE,
        crate::places::OFFICIAL,
        serde_json::json!(crate::update::VERSION)
    ));
    let life = h.state::<std::sync::Arc<crate::window_life::Lifetime>>();
    if life.previous() {
        builder = builder.initialization_script("window.canvasWaking=true;");
    }
    if let Some(event) = page.event() {
        builder = builder.initialization_script(format!("window.addEventListener('DOMContentLoaded',()=>window.dispatchEvent(new Event('{event}')),{{once:true}})"));
    }
    let w = builder.build()?;
    life.restore_bounds(&w);
    let handle = h.clone();
    w.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            if let Some(w) = handle.get_webview_window("main") {
                handle
                    .state::<std::sync::Arc<crate::window_life::Lifetime>>()
                    .hide(&w);
            }
        }
    });
    Ok(w)
}
pub fn reveal(h: &tauri::AppHandle, page: Page) {
    use tauri::Manager;
    h.state::<std::sync::Arc<crate::window_life::Lifetime>>()
        .show();
    if h.state::<std::sync::Arc<crate::update::Service>>()
        .installing()
    {
        return;
    }
    if let Some(w) = h.get_webview_window("main") {
        #[cfg(not(feature = "lab"))]
        {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
        if let Some(event) = page.event() {
            let _ = w.eval(format!("window.dispatchEvent(new Event('{event}'))"));
        }
    } else if let Err(error) = window(h, true, page) {
        rfd::MessageDialog::new()
            .set_title(TITLE)
            .set_description(error.to_string())
            .show();
    }
}
pub fn tray(t: &tauri::App, app: App) -> tauri::Result<()> {
    use tauri::Manager;
    use tauri::{
        menu::{Menu, MenuItem},
        tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    };
    let show = MenuItem::with_id(t, "show", format!("打开{TITLE}"), true, None::<&str>)?;
    let tasks = MenuItem::with_id(t, "tasks", "任务与存档", true, None::<&str>)?;
    let updates = MenuItem::with_id(t, "updates", "软件更新", true, None::<&str>)?;
    let quit = MenuItem::with_id(
        t,
        "quit",
        if crate::places::OFFICIAL {
            "退出版本画布"
        } else {
            "彻底退出试用版"
        },
        true,
        None::<&str>,
    )?;
    let menu = Menu::with_items(t, &[&show, &tasks, &updates, &quit])?;
    let second = t.handle().clone();
    let mut builder = TrayIconBuilder::with_id("canvas")
        .tooltip(TITLE)
        .menu(&menu)
        .show_menu_on_left_click(false);
    if let Some(icon) = t.default_window_icon() {
        builder = builder.icon(icon.clone())
    }
    builder
        .on_menu_event(move |h, event| match event.id.as_ref() {
            "quit" => {
                if h.state::<std::sync::Arc<crate::update::Service>>().busy() {
                    rfd::MessageDialog::new()
                        .set_title(TITLE)
                        .set_description("正在检查或下载更新，请稍后退出。可在设置中取消下载。")
                        .show();
                    return;
                }
                if let (Ok(_op), Ok(_work)) = (app.op.try_lock(), app.work.try_lock()) {
                    h.exit(0)
                } else {
                    rfd::MessageDialog::new()
                        .set_title(TITLE)
                        .set_description("正在核对或存档，请稍后再退出。")
                        .show();
                }
            }
            "tasks" => reveal(h, Page::Tasks),
            "updates" => reveal(h, Page::Updates),
            _ => reveal(h, Page::Home),
        })
        .on_tray_icon_event(move |_, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                reveal(&second, Page::Home)
            }
        })
        .build(t)?;
    Ok(())
}

#[cfg(test)]
#[path = "../../.code/edition_tests.rs"]
mod edition_tests;
