# Holo Box 1.1.1 正式版

一款独立的 Hololive 粉丝应用。按成员看开播、回放、推文、作品与企划，给喜欢的画作做收藏，用素材待办给直播打时间点。支持简体中文、繁體中文、English、日本語。

[下载 Holo Box / Downloads](https://github.com/asdjfknhasklfcjm/holo-box/releases/latest) · [安装说明](RELEASE.md) · [数据与隐私](PRIVACY.md) · [构建](BUILDING.md) · [检验记录](TESTING.md)

## 第一次使用

1. 打开总览，在欢迎卡上切换语言，或者到「设置 → 通用 → 语言」更改。新用户按系统语言选择，老用户保留原有习惯。语言会影响应用文案、日期、消息翻译目标和推荐排序。原文、昵称、用户笔记和卡号始终保留。
2. 在「成员」点心形添加我推。星标用于关注企划或场次，书签用于收藏作品。官方账号也需要主动加为我推才进入我推消息。
3. 在「设置 → 订阅与来源」查看最近同步、添加自订主播或调整来源。第一次载入需要联网。部分服务限流时可继续看本机的已有内容。
4. 在「二创」查看切片、手书、粉丝说和本周小报。在「我推 → 画册」查看插画。小报按近七天回顾，发现页对 X 搜索结果使用更短的有效期。
5. 在「设置 → 数据与隐私」创建个人资料备份，尤其在升级或恢复资料前。个人备份不包含视频、图片原件和登录凭据，不能替代整机备份。

## 订阅连不上时

在「设置 → 订阅与来源 → 高级连接」保存设置，再点「检测连接」。使用共享采集服务时请同时升级服务，测试在采集端执行。测试使用公开样例，不改动订阅或最近成功时间。反馈时提供失败的来源类型、检测结果和「查看同步详情」中的错误码，请遮盖私人地址。

- YouTube 网页正常但两个订阅入口都失败时，保留缓存，等待自动重试。频道 RSS 首次返回 502、503、504 且没有指定等待时间时，会再试同一频道的上传列表。它们共用 YouTube 服务，可能同时失败。
- 如果浏览器能打开 YouTube，应用却三项都失败，请核查采集端的网络和代理。若已在该设备使用本地 HTTP 代理，可选择填写它的 HTTP 或混合端口。留空沿用原连接方式。此选项用于 YouTube 订阅、添加频道、内容分类核对和默认 X 订阅（含 Yahoo! 和 FxTwitter），不会更改系统代理、网页播放器或下载工具。
- B 站开播和投稿会先尝试 RSSHub，再尝试 B 站公开接口。备用投稿取自空间近期视频动态，可能缺少部分历史稿件。自建主节点默认不添加公共备用节点。清空备用节点并保存即可关闭第二节点。X 保留原有搜索和补收逻辑。

## 在手机上

- 底栏是总览、直播、视频、我推与更多。日历、游戏、素材待办、设置等入口在「更多」。长筛选列表在底部面板里打开。
- 从左缘向右滑返回，向下拖动面板顶部收起。Android 也支持系统返回。画册支持捏合放大、拖动、双击复位以及换图。Shorts 支持上下滑动。
- 横屏时保留播放控制。可选取本机视频来记时间点。使用系统保存界面导出插画、封面或时间点表。完整视频下载、文件夹管理和永久本地文件关联保留在桌面端。
- 省流量模式默认跟随网络计费状态，减少未浏览板块的同步。手机被系统挂起时，已经交给系统的定时提醒仍可触发。新推文、突发开播等消息需要应用联网采集。请先在应用内开启需要的提醒，再允许系统通知。
- 资料默认独立保存，电脑和手机都装上 1.1 后可选择局域网互联。手机应用内的备份在卸载时可能一并删除。

## 电脑与手机互联

1. 电脑打开「设置 → 设备互联」，选择当前网络的地址，点「开启主机 → 生成配对码」。Mac 和 Windows 均可。只在你信任的家庭网络开启，遇到系统询问时只允许当前所需的局域网连接。
2. 手机连入同一网络，在「更多 → 设置 → 设备互联」粘贴完整配对码。开头的 `HB1` 和 `hb1` 都可以，其余字符请保持原样。iPhone 也可点 Holo Box 里的「扫码配对」，再扫电脑端「显示二维码」中的图案。请核对电脑地址再点「配对并同步」。每个码限用一次，五分钟过期。每台手机单独生成，请勿截图或分享。
3. 第一次连接会先在各端建立个人资料备份。两边的我推与收藏取并集。若双方为同一设置选了不同值，默认保留主机值，也能改选本机。后续同步时，仅一端改动的项目会传到另一端，同时修改同一设置则以主机为准。取消收藏和取消我推也会同步。
4. 主机保持开启，手机回到前台或点「立即同步」就会交换变更，前台约每分钟一次。断网可继续使用本机资料。网络地址变化后，在电脑和已配对设备上更新地址。手机换机时可在主机移除旧设备，解除配对会保留两端现有内容。恢复旧备份后需重新配对。

同一个字幕组账号在不同设备上关联了不同成员时，即使两边都开启订阅，也会按设置冲突处理。首次配对按你选择的优先端决定，之后单端改动会同步，双方同时修改时以电脑为准。请两端都更新后再同步。旧版仅同步已有账号的开关。各设备保留自己的采集进度和失败重试记录。

同步范围包括我推、订阅开关、关联成员、账号角色、自订主播、筛选预设、活动与画册及二创收藏、语言和主要外观选项。下载、文件路径、素材、历史、日历、通知和私有订阅服务配置由各设备分别管理。手机间直连和公网同步尚未提供。

## 版本更新

在「设置 → 帮助与关于 → 软件更新」手动检查或关闭自动检查。默认每天检查 GitHub 正式版一次，可以下载、稍后提醒或跳过。不会静默安装。Mac 和 Windows 在取得 GitHub 的 SHA-256 校验值时由应用校验并定位安装包。缺少安装包资料时请到发布页查看。Android 通过系统安装同一签名的新版 APK。侧载 iPhone 需保留应用，用同一 Apple 账户重新签装新版 IPA。

## 关于发布

Holo Box 是独立的非官方粉丝项目，与 COVER 株式会社没有隶属或合作关系。建议从上方 GitHub Releases 下载，在 Assets 中按设备选择文件。

- **Android** 选已签名的 APK。**iPhone** 的设备包尚需 Apple 签名，不能直接安装。
- **Mac** 选 Apple 芯片版 ZIP。当前使用本地签名，尚未公证。**Windows** 选 x64 安装程序，当前没有发布者签名。系统可能提示或拦截。请保留系统安全设置。

仓库公开供查阅，项目自有代码暂未指定开源许可证。第三方组件按各自许可证使用，见[声明与源码](src-tauri/resources/notices/Third-Party-Notices.txt)。反馈问题时请先遮盖私人信息。请勿上传个人数据库、订阅配置、下载、个人签名或设备上的缓存。第三方角色、名称、图像和内容归原权利人所有。使用前请遵守原站条款与创作者的授权范围。

This is an unofficial fan project. It is not affiliated with, endorsed by, or operated by COVER Corporation.

## 繁體中文

在歡迎頁選擇語言，或到「設定 → 通用 → 語言」。手機上先點「更多」。進入「成員」點愛心加入我推，書籤會收藏單篇內容，星號會追蹤企劃或場次。「二創 → 本週小報」會回顧最近 7 天已收錄且仍符合條件的作品。

預設各裝置分別儲存資料。1.1 預覽版可從「設定 → 裝置互聯」讓 Mac 或 Windows 在同一區域網路下與手機配對，同步我推、收藏及部分偏好。可在「說明與關於」管理版本更新。手機版備份位於 App 內，移除 App 時可能一併刪除。更新前在「設定 → 資料與隱私」備份，影片原檔請分開保存。首次開啟需連線，系統通知需取得授權。手機在背景暫停時，只有已交由系統排程的提醒能繼續運作。

Windows 安裝程式尚未簽署，Mac 版僅限本機簽署，未經公證。Android 請使用已簽署的 APK。iPhone 真機版仍需 Apple 簽署及佈建描述檔。詳見[安裝檔與限制](RELEASE.md) · [隱私說明](PRIVACY.md)

## English

Choose a language on the welcome screen or in **Settings → General → Language**. On a phone, tap **More** first. In **Members**, tap a heart to follow an oshi. A bookmark saves an item. A star follows an event or a single session. **Fan works → Weekly digest** looks back at eligible works published in the last seven days.

Your library stays on each device by default. In the 1.1 preview, use **Settings → Device linking** to pair a phone with a Mac or Windows PC on the same network and sync favorites, bookmarks and selected preferences. Manage release checks in **Help & about**. Uninstalling the phone app may also delete its local backups. Make a backup under **Settings → Data & privacy** before upgrading. Keep the original media separately. Connect to the internet on first launch. Allow notifications for system alerts. While your phone suspends the app, only reminders already scheduled with the system can fire.

The Windows installer is unsigned. The Mac app uses a local signature and has not been notarized. Install the signed APK on Android. The device ZIP for iOS still needs Apple signing and a provisioning profile. Check the [release notes](RELEASE.md) and the [privacy notice](PRIVACY.md) before installing.

## 日本語

初回の画面か「設定 → 一般 → 言語」で表示言語を選べます。スマートフォンでは先に「その他」をタップしてください。「メンバー」のハートで推しを登録し、ブックマークで個別の投稿を保存できます。星は企画や公演ごとのフォローに使います。「二次創作 → 今週の新聞」には、過去 7 日間に公開され、現在も条件を満たす収録済みの作品が掲載されます。

初期設定では端末ごとに保存します。1.1 プレビュー版では「設定 → デバイス連携」で同じ LAN 内の Mac または Windows PC とスマートフォンを連携し、推し、保存項目、一部の設定を同期できます。更新確認は設定のヘルプで管理できます。スマートフォンではアプリを削除すると、アプリ内のバックアップも消える場合があります。更新前に「設定 → データとプライバシー」でバックアップを作成し、元の動画は別に保管してください。初回はネット接続が必要です。システム通知を使うには端末の許可が必要です。アプリの休止中は端末に登録済みのリマインダーのみが通知対象です。省電力設定などで遅れる場合があります。

Windows 版のインストーラーは未署名です。Mac 版はローカル署名のみで、公証は受けていません。Android では署名済みの APK を使用してください。iPhone の実機用 ZIP には Apple の署名とプロビジョニングプロファイルが必要です。[リリースノート](RELEASE.md)と[プライバシーについて](PRIVACY.md)もご確認ください。
