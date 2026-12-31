//! 新安装只在尚不存在的模拟盘目录写入微型教学样本，扫描器本身不创建或修补原件。
use crate::{
    gitops::{must, Res},
    trial,
};
use std::{fs, io::Write, path::Path};
pub const LIB: &str = if crate::places::ACTIVE{"登记位置"}else{"发现样本"};
pub fn create(root: &Path) -> Res<()> {
    fs::create_dir(root).map_err(|_| "样本目录必须为新目录")?;
    for (path, text) in [
        (
            "工作盘/松林手记/Cargo.toml",
            "[package]\nname = \"pine-notes\"\nversion = \"0.3.0\"\n",
        ),
        (
            "工作盘/松林手记/src/main.rs",
            "// 旧笔记检索原型。仅供索引练习。\n",
        ),
        ("工作盘/松林手记/临摹工具/README.md", "独立参考项目：练习描线。"),
        (
            "工作盘/松林手记/临摹工具/package.json",
            "{\"name\":\"outline-lab\"}",
        ),
        (
            "工作盘/岛屿来信/岛屿来信_剪辑.drp",
            "作品样本 · 剪辑工程入口（占位）",
        ),
        ("工作盘/岛屿来信/分镜/开场_v1.md", "纸飞机飞过街角"),
        ("工作盘/岛屿来信/分镜/开场_v2.md", "纸飞机越过屋脊，转到码头"),
        ("工作盘/岛屿来信/配音/试读_03.wav", "音频样本占位"),
        ("工作盘/岛屿来信/纹理/旧城砖墙.png", "共享纹理示例 42 · 旧城砖墙"),
        ("工作盘/岛屿来信/字幕/主讲.srt", "字幕占位 · 仅供依赖演练"),
        (
            "工作盘/岛屿来信/工程依赖.json",
            r#"{"files":[
            {"path":"岛屿来信_剪辑.drp","role":"工程","required":true},
            {"path":"分镜/开场_v1.md","role":"过程","required":false},
            {"path":"分镜/开场_v2.md","role":"上游","required":true},
            {"path":"配音/原声母带.wav","role":"音轨","required":true},
            {"path":"配音/试读_03.wav","role":"过程","required":false},
            {"path":"纹理/旧城砖墙.png","role":"素材","required":true},
            {"path":"字幕/主讲.srt","role":"字幕","required":true},
            {"path":"../../下载区/岛屿来信_导出/岛屿来信_最终版.mp4","role":"交付","required":true}
        ]}"#,
        ),
        (
            "工作盘/南岸展厅/工程依赖.json",
            r#"{"files":[
            {"path":"南岸展厅_初稿.skp","role":"过程","required":false},
            {"path":"南岸展厅_方案二.skp","role":"工程","required":true},
            {"path":"贴图/砖墙副本.png","role":"素材","required":true}
        ]}"#,
        ),
        ("工作盘/南岸展厅/南岸展厅_初稿.skp", "展厅模型示例一"),
        ("工作盘/南岸展厅/南岸展厅_方案二.skp", "展厅模型示例二"),
        ("工作盘/南岸展厅/贴图/砖墙副本.png", "共享纹理示例 42 · 旧城砖墙"),
        ("工作盘/北区/方案/雨棚.skp", "独立雨棚甲"),
        ("旧档盘/南区/方案/雨棚.skp", "独立雨棚乙"),
        ("旧档盘/岛屿来信_旧稿/岛屿来信_粗剪_v1.mp4", "归档粗剪样本"),
        (
            "下载区/岛屿来信_导出/岛屿来信_最终版.mp4",
            "样本占位，只有文件名，没有验收记录",
        ),
        ("旧档盘/雨后灯塔/灯塔_旧版.blend1", "备份示例"),
        ("旧档盘/雨后灯塔/灯塔_v03.blend", "三维工程占位"),
        ("旧档盘/风铃少女/角色.cmo3", "编辑工程示例"),
        (
            "旧档盘/风铃少女/角色.model3.json",
            "{\"Version\":3,\"FileReferences\":{\"Moc\":\"角色.moc3\"}}",
        ),
        ("下载区/风铃少女_拆件/角色-v2.psd", "图像样本，具体输入关系未确认"),
        ("下载区/风铃少女_拆件/角色-v3.psd", "图像样本，保留早期版本"),
        ("下载区/湖畔/飞鸟_清晨.wav", "野外声音样本"),
        ("下载区/湖畔/手记.md", "仅有历史笔记"),
        ("工作盘/松林手记/node_modules/缓存依赖/package.json", "{}"),
        ("下载区/临时记录/预览.log", "缓存样本"),
        ("工作盘/松林手记/.env", "模拟排除物，无真实凭据"),
    ] {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::File::create_new(&file)
            .and_then(|mut f| f.write_all(text.as_bytes()))
            .map_err(|e| e.to_string())?;
    }
    // 不是真实媒体。模拟超过 Git 备份点上限的合成大文件。
    let mut large =
        fs::File::create_new(root.join("工作盘/岛屿来信/配音/原声母带.wav")).map_err(|e| e.to_string())?;
    large
        .write_all(b"CANVAS-SYNTHETIC-19")
        .and_then(|_| large.set_len(21 * 1024 * 1024))
        .map_err(|e| e.to_string())?;
    drop(large);
    let repo = root.join("工作盘/松林手记");
    for (p, files) in [
        (&repo, ["Cargo.toml", "src/main.rs"]),
        (&repo.join("临摹工具"), ["README.md", "package.json"]),
    ] {
        must(p, &["init", "--template=", "-b", "main"], None)?;
        must(p, &["add", "--", files[0], files[1]], None)?;
        must(
            p,
            &[
                "-c",
                "user.name=Canvas Sample",
                "-c",
                "user.email=demo@example.invalid",
                "commit",
                "-m",
                "保存独立教学样本",
                "-m",
                "AI: Codex",
            ],
            None,
        )?;
    }
    must(
        &repo,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "试-Codex-松林检索",
            "--",
            root.join("旧档盘/松林手记-检索试作")
                .to_str()
                .ok_or("样本路径不可用")?,
            "HEAD",
        ],
        None,
    )?;
    Ok(())
}
pub fn init(home: &Path) -> Res<()> {
    let root = home.join(LIB);
    if root.symlink_metadata().is_err() && !home.join(trial::DATA).join("项目库.sqlite3").exists() {
        if home != trial::executable_dir() {
            return Err("试用样本路径错误".into());
        }
        create(&root)?;
    }
    Ok(())
}
