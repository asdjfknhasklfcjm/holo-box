# 从源码构建

参考 [Tauri 2 环境要求](https://v2.tauri.app/start/prerequisites/)。使用 Node.js 24、pnpm 11.25.0、Rust stable、Python 3。还要安装相应平台的系统工具。macOS 的原生播放器和菜单使用 Swift。

在项目根目录准备依赖。下列示例使用 Bash。

```bash
pnpm install --frozen-lockfile
pnpm build
node --test scripts/test-*.mjs
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings
```

常规测试不依赖个人账号或真实数据。需要私有副本、外网、特定设备、模型或历史网页的测试单独启用。请在隔离目录中运行，不要把数据库原件交给测试。桌面开发可用 `pnpm tauri dev`，注意同一应用标识可能共用正式数据。

## 生成各端文件

在对应平台执行。输出位于 `output/native/`。桌面打包前自动准备并校验媒体组件，首次需要联网。

| 目标 | 运行方式 | 注意 |
| --- | --- | --- |
| macOS Apple Silicon | `bash scripts/package-macos.sh` | 本机临时签名。公开分发需要对应的[签名与公证步骤](https://v2.tauri.app/distribute/sign/macos/)。 |
| Windows x64 | PowerShell 中运行 `./scripts/package-windows.ps1` | 需要 MSVC 工具链及 WebView2。输出 NSIS 安装包。 |
| Android ARM64 / x86_64 | `bash scripts/package-mobile.sh android` | 使用 JDK 21，设置 ANDROID_HOME 和 NDK_HOME。生成未签名 APK 与 AAB。APK 需用自己的发行密钥签名后才能安装。 |
| iPhone ARM64 | `bash scripts/package-mobile.sh ios` | 使用含 iOS SDK 的 Xcode、xcodegen、libimobiledevice、ios-deploy。生成设备构建和 Apple Silicon 模拟器构建。设备安装需要有效的团队、应用标识与描述文件。 |

移动端工程从 Tauri 模板生成，配置写在 `src-tauri/tauri.*.conf.json`、`scripts/prepare-mobile.py` 及 `src-tauri/portable`。升级模板后应在干净副本重新生成。不把本地的打包密钥、账号、个人路径或签名配置放进此仓库。

## 验证和交付

- Actions 的 Native packaging 仅支持手动运行。可指定 all、windows、ios、android 或复检既有 Android 安装包。复检填写当前仓库构建记录的数字 run ID。CI 只能读取源码和构建产物。Android 模拟器测试签名为每次生成的临时密钥，不能用于安装升级。
- 请使用 [Android 官方签名流程](https://developer.android.com/studio/publish/app-signing)保留稳定的签名身份。发布前核对 APK 签名证书、应用标识、版本号与校验值。iOS 设备归档请参考 [Apple 分发流程](https://developer.apple.com/documentation/xcode/distributing-your-app-for-beta-testing-and-releases)。
- 请对交付文件重新计算 SHA-256。模拟器截图与测试用的个人资料不随安装包发布。GitHub 自动生成的源码压缩包不包含编译后的媒体组件、模型或签名。
- 向第三方分发前核对媒体组件与素材许可和所需源代码。详见 [媒体组件说明](src-tauri/resources/media-tools/NOTICE.txt)、[yt-dlp 许可证](https://github.com/yt-dlp/yt-dlp#license) 和 [FFmpeg 分发说明](https://ffmpeg.org/legal.html)。
