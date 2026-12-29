# Holo Box 1.1.1

Holo Box 是独立的非官方粉丝项目。请在下方 Assets 中按设备选择文件。macOS、Windows 与 Android 提供应用或安装包。iPhone 提供待签名的设备构建。本次没有上架任何应用商店。

## 选择文件

| 设备 | 文件 | 安装与限制 |
| --- | --- | --- |
| Apple 芯片 Mac | `Holo-Box-macOS-arm64.zip` | macOS 12 起。解压得到 Holo Box.app。仅本地签名，尚未使用 Developer ID 签名和 Apple 公证。其他 Mac 可能阻止打开。保留正在使用的旧版及资料备份。 |
| Windows x64 | `Holo-Box-Windows-x64-Setup.exe` | 建议 Windows 10 或 11，使用 WebView2。安装器未签名。系统可能显示未知发布者。 |
| Android | `Holo-Box-Android.apk` | Android 8 起，ARM64 或 x86_64，需近期版本的 Android System WebView。使用固定发行密钥签名。保留同一签名才能直接覆盖更新。 |
| iPhone | `Holo-Box-iPhone-unsigned.ipa` | iOS 16 起，ARM64。请沿用原 Apple 账户和侧载工具重新签名安装，无法直接点击安装。 |

请先比对本页随附的 `SHA256SUMS.txt`。Mac 可以运行 `shasum -a 256 文件路径`，Windows 可以在 PowerShell 运行 `Get-FileHash -Algorithm SHA256 文件路径`。文件不匹配时停止安装。不要为安装软件关闭系统安全保护。

Android 发行证书 SHA-256 为 `f36b2c11004071aa3fb00f10ae85521c82c9f377078de487fc8df10561ba3296`。请勿混用自动化测试产生的临时签名版本。

## 构建与源码

四端使用同一份 [v1.1.1 源码](https://github.com/asdjfknhasklfcjm/holo-box/tree/v1.1.1)。桌面版包含独立的[媒体工具和许可说明](https://github.com/asdjfknhasklfcjm/holo-box/blob/v1.1.1/src-tauri/resources/notices/Third-Party-Notices.txt)。

## 本版变化

- 在「设置 → 设备互联」中配对电脑和手机。修复同一字幕组开关相同、关联成员或账号角色不同时的同步判断，同时保留本机采集状态。请将两端都升级至 1.1.1。
- 「订阅与来源」增加连接诊断，完善 YouTube、B 站来源的备用请求。
- 改善 iPhone 播放与配对码输入。1.1.0 用户可在「设置 → 帮助与关于」检查更新。1.0.0 用户请手动下载安装包，保留原有数据。

## 使用前须知

Android 15 实验性 16 KB 模拟器搭配旧版 WebView 曾发生系统运行库退出。建议先更新 Android System WebView。iPhone 与 Android 仍需要在真实手机上验证通知、播放与电量表现。

已有用户先从「设置 → 数据与隐私」备份。媒体原件另存。默认各端独立，主动配对后部分资料在局域网内同步。已有独立采集服务的 Mac 请一并升级服务。手机应用内备份在卸载时可能被一并删除。首次安装请保留网络连接，部分信息源需要等待下一轮刷新。

手机支持本地视频选择、时间点、图片与表格导出。整段视频下载、常驻本地路径和桌面媒体工具保留在电脑端。手机定时提醒只对已有明确时间的项目生效。系统省电、网络或通知权限可能造成延迟。手机重启后请打开一次应用重建提醒。新帖和临时开播需在运行中采集。

参阅 [使用说明](https://github.com/asdjfknhasklfcjm/holo-box/blob/main/README.md)、[验证记录及限制](https://github.com/asdjfknhasklfcjm/holo-box/blob/v1.1.1/TESTING.md)、[构建和签名](https://github.com/asdjfknhasklfcjm/holo-box/blob/v1.1.1/BUILDING.md) 与 [资料及隐私](https://github.com/asdjfknhasklfcjm/holo-box/blob/v1.1.1/PRIVACY.md)。Holo Box 是独立粉丝项目。
