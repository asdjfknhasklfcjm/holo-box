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

## 更新 Mac 上的独立采集服务

默认使用应用内采集即可。本机已安装独立采集服务时，请用同版本应用更新它。确认下载和同步已经结束，创建个人资料备份，完整退出 Holo Box。在项目根目录运行下列命令，末尾改成解压后的应用实际路径。

```bash
python3 scripts/install-collector-macos.py "Holo Box.app"
```

脚本在当前用户下安装登录后自启的本机服务。地址是 `127.0.0.1:17683`，不会自动对外提供跨设备连接。首次安装通过 SQLite 备份接口复制已有桌面资料。有独立采集库时继续使用它。启动文件、令牌与已有数据库的更新前副本保存在 `~/Library/Application Support/com.holobox.collector/service-backups` 下。请保护副本与原始文件。

服务启动或验证失败时会尝试还原程序与启动配置，保留现有数据。遇到错误先核对脚本提示，再处理服务，切勿用单个数据库覆盖另一版本的资料。可用 `python3 -B scripts/test-collector-upgrade.py` 在临时目录测试复制、失败恢复和升级锁。测试不会向系统注册服务。

## 用空白资料检查打包后的界面

完成 `pnpm build` 后，可以在装有 Playwright 与相应 WebKit、Chromium 浏览器的环境运行 `node scripts/check-rendered.mjs`。如果 Playwright 位于独立测试目录，将 `HB_PLAYWRIGHT` 设为该目录中 `playwright` 或 `playwright-core` 包的绝对路径。`HB_CHROMIUM` 可指向兼容的 Chromium 可执行文件。测试依赖无需加入应用安装包。

测试直接读取 dist 中的生产文件，拦截外部请求并使用空白资料模拟本地接口。检查首次语言、模拟保存失败、四语切换、重新打开、手机导航和横屏菜单等。它无法检查真机签名、网络来源与原生播放器，原生构建测试单独执行。

## 在自己的 iPhone 上试用

1. 安装完整 Xcode、命令行工具及所需 iOS 平台。在本机 Xcode 登录开发账号，确认可使用的团队。模拟器可以先用已生成的模拟器版本。请参照 [Apple 设备调试说明](https://developer.apple.com/documentation/xcode/running-your-app-in-simulator-or-on-a-device)。
2. 需要签名的设备版应从对应发布标签生成。完成上面的依赖准备，在 Mac 运行 `bash scripts/package-mobile.sh ios` 生成本地工程。脚本默认不使用证书。运行前检查生成目录没有未备份的原生定制。
3. 打开 `src-tauri/gen/apple` 中生成的工程，在 iOS 应用目标的 Signing & Capabilities 中选择团队和自动签名，确保该团队拥有应用标识。改标识会产生独立的安装身份和本地数据目录。注册设备后可选自己的 iPhone 进行调试。测试分发或上架时要另行准备应用记录、签名、版本及构建编号，并确认最终归档包含隐私清单。参照 [Tauri iOS 签名说明](https://v2.tauri.app/distribute/sign/ios/)。
4. 若团队和开发证书已在本机配置，可先在本机终端运行 `python3 scripts/check-ios-export.py --preflight`。从 Xcode 取得团队编号并在自己的终端设置 `APPLE_DEVELOPMENT_TEAM`，然后运行 `bash scripts/package-mobile.sh ios-device`。工具只尝试导出本机开发包，使用 Tauri 的 `debugging` 模式，校验签名团队、版本、隐私清单与开发描述文件后写入 `output/native`。设备资格由 Xcode 决定。开发包包含注册设备信息，留在本机使用。已有自订工程请确认 `PrivacyInfo.xcprivacy` 已加入 iOS 目标的资源阶段。参照 [Tauri 构建选项](https://v2.tauri.app/reference/cli/#ios-build) 和 [Apple 注册设备说明](https://developer.apple.com/help/account/devices/register-a-single-device)。
5. 设备版压缩包用于检查归档内容。仅更改扩展名无法安装。请勿在代码、工单或聊天里保存账号口令、私钥和描述文件。

## 验证和交付

- Actions 的 Native packaging 仅支持手动运行。可选择 `all`、`windows`、`ios` 或 `android`。单独复检可选 `windows-check`、`ios-check` 或 `android-check`，填写当前仓库受信任构建记录的数字 run ID。Windows 和 iOS 还要在 `installer_hash` 中填入对应安装器或模拟器压缩包的小写 SHA-256。Android 可选择 4 KB 或 16 KB 内存页的模拟器。用未签名的测试构建选择 `renderer` 或 `large-pages` 时，专用模拟器还会安装单独的测试工具，验证直播封面绘制与页面进程退出后的恢复。构建产生的 APK 用一次性测试密钥安装，不能用于日常升级。也可指定本仓库 Android 发行附件的数字编号 `android_asset` 和 `installer_hash`，先校验文件与发行证书，再在模拟器测试已签名的 APK。此模式不安装测试工具。工作流只有仓库内容和构建记录的读取权限。
- 验证 Android 覆盖升级时选择 `android-check` 和 `upgrade`。将本仓库可信的新、旧两次构建编号分别填入 `android_run` 和 `android_previous_run`。旧构建需具备相同的应用标识、更低的版本号和相应的界面操作。模拟器使用同一份一次性签名，断网设置语言和我推、创建备份、覆盖安装，再核对我推和恢复操作。整个试验不读写个人设备。
- 请使用 [Android 官方签名流程](https://developer.android.com/studio/publish/app-signing)保留稳定的签名身份。发布前核对 APK 签名证书、应用标识、版本号与校验值。iOS 设备归档请参考 [Apple 分发流程](https://developer.apple.com/documentation/xcode/distributing-your-app-for-beta-testing-and-releases)。
- 请对交付文件重新计算 SHA-256。模拟器截图与测试用的个人资料不随安装包发布。GitHub 自动生成的源码压缩包不包含编译后的媒体组件、模型或签名。
- 向第三方分发前核对媒体组件与素材许可和所需源代码。详见 [媒体组件说明](src-tauri/resources/media-tools/NOTICE.txt)、[yt-dlp 许可证](https://github.com/yt-dlp/yt-dlp#license) 和 [FFmpeg 分发说明](https://ffmpeg.org/legal.html)。
