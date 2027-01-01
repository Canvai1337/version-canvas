# 版本画布 · V0.1.1

在一张横向画布上查看本地项目。沿主线和分支找回一次修改，打开当时的文件，比较两份文稿，或查清一项任务存到了哪个工作树。

**[下载 Windows x64 便携版](https://github.com/Canvai1337/version-canvas/releases/latest/download/version-canvas-g2-stable-v0.1.1-windows-x64.zip)** · [发布说明与校验文件](https://github.com/Canvai1337/version-canvas/releases/latest) · [反馈问题](https://github.com/Canvai1337/version-canvas/issues/new/choose)

![分支示意图。主线从初稿走到交付，支线从初稿分出并带着两次修改合回。](docs/timeline.svg)

## V0.1.1 更新

- **自动整理项目库。** 仓库下的普通子目录默认收起，点项目卡片的「子目录」即可展开。也可以直接搜索，或选择「单独显示」。原文件位置不变。
- **减少待确认。** 同名文件夹默认分开，版本线索和普通工具建议留在「项目整理 → 整理线索」。明确提问、未存稿变动、写入结果不明和副本校验失败才会提醒。
- **看清要处理的项目。** 提示里显示位置和任务名称，同一工作树内同一任务的相关文件归成一条。

从 V0.1 升级时，请先保存手头的修改，从托盘退出版本画布，备份旧程序和旁边的「本机数据」。将新版解压到新文件夹，核对后只替换原安装目录里的 `version-canvas.exe`，保留原有数据目录。重开后到「设置 → 关于」核对版本号。

## 第一次使用

1. 需要 Windows x64 和 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)。如需浏览 Git 历史或存档，请安装 [Git for Windows](https://git-scm.com/download/win)。
2. 在发布页下载便携 ZIP 和 `SHA256SUMS.txt`，核对摘要后解压到自己有写入权限的新文件夹。保留文件名 `version-canvas.exe`，不要覆盖旧安装，也不要放进项目仓库。
3. 双击程序，点「选择项目目录」，预览范围后确认添加。首次打开是空库。普通文件夹可以直接建索引，不会自动初始化 Git。
4. 打开一个项目，切换「发展路线」「成果版本」和「Git 历史」。首次连接 Git 时核对仓库与工作树，只连接可信项目。

在下载目录用 PowerShell 核对 ZIP 的 SHA-256，把输出与校验文件中的值逐字比较。

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\version-canvas-g2-stable-v0.1.1-windows-x64.zip
```

## 在画布上工作

| 想做什么 | 操作 |
| --- | --- |
| 找一次修改 | 按 `Ctrl + F`，输入文件名、标题或提交号，按回车定位，再按回车找下一条 |
| 看另一条路线 | 选中节点，左右键沿线移动，上下键移到相邻路线。点分支名称只移动视图 |
| 比较文稿 | 在「成果版本」里打开文稿，点「对比前一份」，按 `F7` 前往下一处差异 |
| 对照视频 | 打开两个版本，分别调整播放位置，切换声音或添加批注 |
| 核实任务 | 按 `Ctrl + J` 打开「任务与存档」，确认任务、工作目录和存档状态 |
| 修改偏好 | 按 `Ctrl + ,` 打开设置。左侧搜索或选分类，右侧滚动调整，按 `Esc` 回到原画布。版本号在「关于」中 |

文件修改时间只提供排序线索。需要确认两版的继承关系时，请查看 Git 历史和文件差异。

## 数据、备份和迁移

- 程序把索引和配置保存在程序旁的「本机数据」中。关闭主窗口后仍驻留托盘，彻底退出请使用托盘菜单。
- 可从旧便携版 1.6.3 至 1.6.5 导入扫描范围。先预览再确认，旧程序与原件保留，旧版的自动备份权限不会直接沿用。
- 首次连接默认采用 B 模式，任务只生成存档建议。开启 C 模式前核对仓库、工作树和权限。避免让多个工具同时自动写入同一工作树。
- 历史和工作文件分别恢复到新目录。历史备份限可完整读取的普通 SHA-1 仓库，单次最多 65,536 个对象、96 MiB 原始对象。暂存区状态可能需要重新整理。请独立备份重要原件、大型素材及 Git LFS 内容。
- 版本画布无需登录 GitHub。软件更新默认定期查询公开发行信息，可在设置中改为手动检查。V0.1.1 的便携程序未签名，自动安装停用，请从发布页手动下载。校验值用于核对文件完整性。
- [V0.1.1 发布说明](docs/releases/v0.1.1.md) · [V0.1 发布说明](docs/releases/v0.1.0.md)。反馈问题前请隐去本机路径、凭据、项目内容和个人信息。

## 从源码构建

需要 Windows x64、Rust stable MSVC、Visual Studio C++ 构建工具和 Windows SDK。运行以下命令生成正式渠道便携程序。

```powershell
cargo build --locked --manifest-path app/Cargo.toml --release --target x86_64-pc-windows-msvc --features official
```

将 `app/target/x86_64-pc-windows-msvc/release/version-canvas.exe` 单独复制到可写的新目录。若设置了 `CARGO_TARGET_DIR`，请从指定构建目录取文件。省略 `official` 会生成独立开发构建。

开发测试使用 Node.js 24、jsdom 26 和独立临时目录。在可加载 jsdom 的环境里运行以下命令。

```powershell
cargo test --locked --manifest-path app/Cargo.toml --release --target x86_64-pc-windows-msvc
$tests = Get-ChildItem .code -Filter '*.test.cjs' -File | Select-Object -ExpandProperty FullName
node --test @tests .code/workspace.integration.cjs
```
