# Holo Box 1.0.0

Holo Box 是独立的非官方粉丝项目。请在下方 Assets 中按设备选择文件。macOS、Windows 与 Android 提供应用或安装包。iPhone 提供待签名的设备构建和模拟器构建。本次没有上架任何应用商店。

## 选择文件

| 设备 | 文件 | 安装与限制 |
| --- | --- | --- |
| Apple 芯片 Mac | `Holo-Box-macOS-arm64.zip` | macOS 12 起。解压得到 Holo Box.app。仅本地签名，尚未使用 Developer ID 签名和 Apple 公证。其他 Mac 可能阻止打开。保留正在使用的旧版及资料备份。 |
| Windows x64 | `Holo-Box-Windows-x64-Setup.exe` | 建议 Windows 10 或 11，使用 WebView2。安装器未签名。系统可能显示未知发布者。 |
| Android | `Holo-Box-Android.apk` | Android 8 起，ARM64 或 x86_64，需近期版本的 Android System WebView。使用固定发行密钥签名。保留同一签名才能直接覆盖更新。 |
| iPhone | `Holo-Box-iOS-Device-unsigned.zip` | iOS 16 起，ARM64。包含尚未签名的 .app，需用开发团队和匹配的描述文件完成签名。不能直接在手机上打开安装。 |
| Apple 芯片 Mac 上的 iPhone 模拟器 | `Holo-Box-iOS-Simulator-arm64.zip` | 先在 Xcode 启动模拟器，再将解压的 .app 拖入。 |
| 准备 Android 商店提交 | `Holo-Box-Android-unsigned.aab` | 未签名的应用包，留作发行准备。日常安装请选 APK。 |

请先比对本页随附的 `SHA256SUMS.txt`。Mac 可以运行 `shasum -a 256 文件路径`，Windows 可以在 PowerShell 运行 `Get-FileHash -Algorithm SHA256 文件路径`。文件不匹配时停止安装。不要为安装软件关闭系统安全保护。

Android 发行证书 SHA-256 为 `f36b2c11004071aa3fb00f10ae85521c82c9f377078de487fc8df10561ba3296`。请勿混用自动化测试产生的临时签名版本。

## 构建与源码

Mac、Windows、iPhone 对应 [v1.0.0](https://github.com/asdjfknhasklfcjm/holo-box/tree/v1.0.0)。Android 请用 [v1.0.0-android.2](https://github.com/asdjfknhasklfcjm/holo-box/tree/v1.0.0-android.2)（[源码 ZIP](https://github.com/asdjfknhasklfcjm/holo-box/archive/refs/tags/v1.0.0-android.2.zip)），版本名 1.0.0，构建号 10001。预发布检查发现单场直播的封面有时会缺一块，已针对 Android 修复。装过构建 10000 的用户可用相同签名的新版 APK 直接更新，无需卸载。GitHub 自动附上的通用源码包保留原始标签内容。

桌面版包含独立的媒体工具。参阅[组件许可与来源](https://github.com/asdjfknhasklfcjm/holo-box/blob/main/src-tauri/resources/notices/Third-Party-Notices.txt)及[各端打包清单与校验值](https://github.com/asdjfknhasklfcjm/holo-box/blob/v1.0.0/scripts/prepare-media-tools.py)。1.0.0 包内 Mac 版 FFmpeg 源码链接更正为 [FFmpeg 9.0.2](https://github.com/FFmpeg/FFmpeg/tree/n9.0.2) 与 [Apple 芯片版构建脚本、依赖和补丁](https://github.com/aagedal/ffmpeg-apple-silicon/tree/v9.0.2-1)。Windows 版见 [FFmpeg 9.1 源码](https://github.com/FFmpeg/FFmpeg/tree/74e4393595cf2b5857f0da925c4e0dd74ea306e5)。

## 本版变化

- 首次使用或在「设置 → 通用 → 语言」选择简体中文、繁體中文、English 或日本語。翻译按目标语言分别缓存。二创优先级、日期格式、通知和导出也随语言调整。原帖、人物账号、卡号和个人笔记保持原样。
- 「发现」保留 X 话题的短期时效。「本周小报」回顾近七天已收录且仍符合条件的作品。明确删除、来源关闭、成员变更和屏蔽仍会立即生效。升级前已清除的历史无法凭空还原。
- 手机版使用底部导航、可收起的筛选与详情、画册双指缩放、Shorts 上下滑动、日历和素材的触屏编辑。点击「更多」打开所有常规入口。
- 离线浏览减少重复写入。修复恢复中断、失败后仍显示保存成功、翻译串语言、断点续传文件变化及来源重试等问题。

## 使用前须知

Android 15 实验性 16 KB 模拟器搭配旧版 WebView 曾发生系统运行库退出。建议先更新 Android System WebView。iPhone 与 Android 仍需要在真实手机上验证通知、播放与电量表现。

已有用户先从「设置 → 数据与隐私」备份。媒体原件另存。各端资料独立，不会把本机资料自动上传。已有独立采集服务的 Mac 请一并升级服务。手机应用内备份在卸载时可能被一并删除。首次安装请保留网络连接，部分信息源需要等待下一轮刷新。

手机支持本地视频选择、时间点、图片与表格导出。整段视频下载、常驻本地路径和桌面媒体工具保留在电脑端。手机定时提醒只对已有明确时间的项目生效。系统省电、网络或通知权限可能造成延迟。手机重启后请打开一次应用重建提醒。新帖和临时开播需在运行中采集。

参阅 [使用说明](https://github.com/asdjfknhasklfcjm/holo-box/blob/main/README.md)、[验证记录及限制](https://github.com/asdjfknhasklfcjm/holo-box/blob/v1.0.0-android.2/TESTING.md)、[构建和签名](https://github.com/asdjfknhasklfcjm/holo-box/blob/v1.0.0-android.2/BUILDING.md) 与 [资料及隐私](https://github.com/asdjfknhasklfcjm/holo-box/blob/v1.0.0/PRIVACY.md)。Holo Box 是独立粉丝项目。
