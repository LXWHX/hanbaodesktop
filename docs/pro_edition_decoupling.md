# 汉堡桌宠 Community ⇄ Pro 解耦与共存契约（方案 A）

本文档定义了开源底座（Community）与私有发行版（`hanbao-pro`）之间采用 **方案 A（独立身份 + 安装期自动替换 + 运行期跨版本互斥 + 自启单槽位接管 + 更新源隔离）** 的集成契约。

---

## 1. 数据目录共享

两个发行版共用 `%APPDATA%\hanbao\`（见 `crates/hanbao-storage/src/lib.rs`），从普通版升级到 Pro 时词本进度、剪贴板、双屏锚点与模块配置可无缝继承。

前提：**两个版本绝对不能同时运行**，由下述跨版本互斥体保证。

---

## 2. 跨版本单实例互斥

- 模块：`crates/hanbao-platform/src/single_instance.rs`
- 共享互斥体名称：`Local\HanbaoDesktop_Family_SingleInstance_v1`
- 启动入口：`apps/desktop/src-tauri/src/lib.rs` 在 `.setup()` 最顶部调用 `acquire_family_single_instance()`。
  - 若同版本已运行：`tauri-plugin-single-instance` 先一步唤醒旧窗口并退出新进程。
  - 若另一版本（Community 或 Pro）已运行：命名互斥体返回 `ERROR_ALREADY_EXISTS`，新进程直接 `std::process::exit(0)`，避免并发写入 `history.db` / `config.json` 与抢占 `Alt+Space`。

---

## 3. `ProExtension` 发行版元信息覆写

`apps/desktop/src-tauri/src/extension.rs` 提供 `DistributionMeta` 与默认方法，`hanbao-pro` 在实现 `ProExtension` 时覆写以下三个方法：

```rust
use hanbao_desktop_lib::{ProCapabilities, ProExtension};

pub struct HanbaoProExtension;

impl ProExtension for HanbaoProExtension {
    fn capabilities(&self) -> ProCapabilities {
        ProCapabilities {
            has_pro_pet: true,
            has_pet_game: true,
            has_wardrobe: true,
            has_social: true,
            distribution: "pro",
        }
    }

    fn autostart_app_name(&self) -> &'static str {
        hanbao_desktop_lib::AUTOSTART_PRO_APP_NAME // "Hanbao Pro"
    }

    fn legacy_autostart_names(&self) -> &'static [&'static str] {
        &[hanbao_desktop_lib::AUTOSTART_APP_NAME] // "Hanbao Desktop"
    }

    fn default_update_feed_url(&self) -> Option<&'static str> {
        // 指向 Pro 专属发布源，或返回 None 禁用默认社区版自动更新，防止降级覆盖
        None
    }
}
```

### 开机自启动互斥规则

- `crates/hanbao-platform/src/autostart.rs` 提供 `enable_for` / `disable_for` / `is_enabled_for` / `sync_for`。
- 启用当前版本自启时，自动删除 `legacy_autostart_names` 中的旧 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 键值，保证注册表中**最多只存在一条**汉堡自启项。
- 关闭自启时同样清理自身与 legacy 键值。

### 自动更新通道隔离

- `apps/desktop/src-tauri/src/updater.rs` 的 `check_for_updates` 优先读取用户在 `config.json` 中配置的 `general.update_feed_url`；若为空，则读取 `state.distribution_meta.default_update_feed_url`。
- 若 Pro 返回 `None` 且用户未手动填写自定义源，检查更新直接返回 `UpToDate`，绝不会请求社区版 GitHub Releases 造成反向降级覆盖。

---

## 4. Pro 侧 NSIS `installer-hooks.nsh` 模板

社区版 `apps/desktop/src-tauri/installer-hooks.nsh` 已在卸载时仅清理 `"Hanbao Desktop"` 自启项（不触碰 `"Hanbao Pro"`）。

私有 `hanbao-pro` 仓库在自己的 `app-pro/installer-hooks.nsh` 中可直接使用以下模板：

```nsis
!macro NSIS_HOOK_PREINSTALL
  ; 1. 强制结束可能正在运行的社区版与 Pro 进程
  nsExec::Exec 'taskkill /F /T /IM hanbao-desktop.exe'
  nsExec::Exec 'taskkill /F /T /IM hanbao-pro.exe'
  Sleep 1000

  ; 2. 静默卸载已安装的社区版（仅移除程序文件，保留 %APPDATA%\hanbao 用户数据）
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Hanbao Desktop" "UninstallString"
  StrCmp $0 "" +3 0
    nsExec::Exec '$0 /S'
    Sleep 1000

  ReadRegStr $0 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\Hanbao Desktop" "UninstallString"
  StrCmp $0 "" +3 0
    nsExec::Exec '$0 /S'
    Sleep 1000

  ; 3. 清理社区版自启项，避免残留双键
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Hanbao Desktop"
  ClearErrors
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec 'taskkill /F /T /IM hanbao-pro.exe'
  Sleep 1500
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Hanbao Pro"
  Sleep 1500
  Delete "$INSTDIR\hanbao-pro.exe"
  ClearErrors
!macroend
```

> 提示：若 Pro 使用不同的 NSIS 安装路径或 Uninstall 注册表键名，请同步调整上述 `ReadRegStr` 路径。
