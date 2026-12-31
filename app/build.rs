use std::env;

// 公开发行元数据只跟随 Cargo 包版本。日常构建使用独立标识和内部构建号。
const BUILD: u32 = 56;
fn main() {
    let official = cfg!(feature = "official");
    let lab = cfg!(feature = "lab");
    let preview = cfg!(feature = "portable");
    let release = env!("CARGO_PKG_VERSION");
    let mut version = if official {
        release.to_string()
    } else {
        format!("{release}-dev.{BUILD}")
    };
    println!("cargo:rerun-if-env-changed=VC_LAB_VERSION");
    if lab {
        if let Ok(name) = env::var("VC_LAB_VERSION") {
            assert!(
                name.len() < 65
                    && name
                        .bytes()
                        .all(|v| v.is_ascii_alphanumeric() || b".-".contains(&v))
            );
            version = name;
        }
    }
    let id = match (official, preview, lab) {
        (true, _, false) => "com.canvai.version-canvas.g2",
        (true, _, true) => "local.version-canvas.g2.stable-test",
        (_, true, true) => "local.version-canvas.g2.testempty",
        (_, true, false) => "local.version-canvas.g2.preview",
        (_, false, true) => "local.version-canvas.g2.dev-test",
        _ => "local.version-canvas.g2.dev",
    };
    // 对外名称为 V0.1，程序版本和更新比较使用完整三段版本号。
    let display = if version == "0.1.0" { "0.1" } else { &version };
    let title = if official {
        format!("版本画布 V{display}")
    } else if preview {
        format!("版本画布 V{release} 空库预览")
    } else {
        format!("版本画布 V{release} 开发版")
    };
    let mut config: serde_json::Value =
        serde_json::from_str(include_str!("tauri.conf.json")).unwrap();
    config["productName"] = serde_json::json!(title);
    config["version"] = serde_json::json!(version);
    // 窗口标题与画布左上角一致，发行包身份仍保留版本和渠道。
    config["app"]["windows"][0]["title"] = serde_json::json!(if official {
        "版本画布"
    } else if preview {
        "版本画布 · 空库预览"
    } else {
        "版本画布 · 开发版"
    });
    config["identifier"] = serde_json::json!(id);
    env::set_var("TAURI_CONFIG", config.to_string());
    println!("cargo:rustc-env=TAURI_CONFIG={config}");
    println!("cargo:rustc-env=VC_DISPLAY_VERSION={version}");
    println!("cargo:rustc-env=VC_PRODUCT={title}");
    println!("cargo:rustc-env=VC_IDENTIFIER={id}");
    tauri_build::build()
}
