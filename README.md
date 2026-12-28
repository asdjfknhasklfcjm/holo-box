# Holo Box 1.0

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
- 资料按设备独立保存。此版本没有跨设备账户登录或自动同步。请保留旧设备上的原始资料。手机应用内的备份在卸载时可能一并删除。

## 关于发布

Holo Box 是独立的非官方粉丝项目，与 COVER 株式会社没有隶属或合作关系。建议从上方 GitHub Releases 下载，在 Assets 中按设备选择文件。

- **Android** 选已签名的 APK。**iPhone** 的设备包尚需 Apple 签名，不能直接安装。
- **Mac** 选 Apple 芯片版 ZIP。当前使用本地签名，尚未公证。**Windows** 选 x64 安装程序，当前没有发布者签名。系统可能提示或拦截。请保留系统安全设置。

仓库公开供查阅，项目自有代码暂未指定开源许可证。第三方组件按各自许可证使用，见[声明与源码](src-tauri/resources/notices/Third-Party-Notices.txt)。反馈问题时请先遮盖私人信息。请勿上传个人数据库、订阅配置、下载、个人签名或设备上的缓存。第三方角色、名称、图像和内容归原权利人所有。使用前请遵守原站条款与创作者的授权范围。

This is an unofficial fan project. It is not affiliated with, endorsed by, or operated by COVER Corporation.

## 繁體中文

在歡迎頁選擇語言，或到「設定 → 通用 → 語言」。手機上先點「更多」。進入「成員」點愛心加入我推，書籤會收藏單篇內容，星號會追蹤企劃或場次。「二創 → 本週小報」會回顧最近 7 天已收錄且仍符合條件的作品。

每部裝置各自保存資料。手機版備份位於 App 內，移除 App 時可能一併刪除。更新前在「設定 → 資料與隱私」備份，影片原檔請分開保存。首次開啟需連線，系統通知需取得授權。手機在背景暫停時，只有已交由系統排程的提醒能繼續運作。

Windows 安裝程式尚未簽署，Mac 版僅限本機簽署，未經公證。Android 請使用已簽署的 APK。iPhone 真機版仍需 Apple 簽署及佈建描述檔。詳見[安裝檔與限制](RELEASE.md) · [隱私說明](PRIVACY.md)

## English

Choose a language on the welcome screen or in **Settings → General → Language**. On a phone, tap **More** first. In **Members**, tap a heart to follow an oshi. A bookmark saves an item. A star follows an event or a single session. **Fan works → Weekly digest** looks back at eligible works published in the last seven days.

Your library stays on each device. Uninstalling the phone app may also delete its local backups. Make a backup under **Settings → Data & privacy** before upgrading. Keep the original media separately. Connect to the internet on first launch. Allow notifications for system alerts. While your phone suspends the app, only reminders already scheduled with the system can fire.

The Windows installer is unsigned. The Mac app uses a local signature and has not been notarized. Install the signed APK on Android. The device ZIP for iOS still needs Apple signing and a provisioning profile. Check the [release notes](RELEASE.md) and the [privacy notice](PRIVACY.md) before installing.

## 日本語

初回の画面か「設定 → 一般 → 言語」で表示言語を選べます。スマートフォンでは先に「その他」をタップしてください。「メンバー」のハートで推しを登録し、ブックマークで個別の投稿を保存できます。星は企画や公演ごとのフォローに使います。「二次創作 → 今週の新聞」には、過去 7 日間に公開され、現在も条件を満たす収録済みの作品が掲載されます。

データは端末ごとに保存されます。スマートフォンではアプリを削除すると、アプリ内のバックアップも消える場合があります。更新前に「設定 → データとプライバシー」でバックアップを作成し、元の動画は別に保管してください。初回はネット接続が必要です。システム通知を使うには端末の許可が必要です。アプリの休止中は端末に登録済みのリマインダーのみが通知対象です。省電力設定などで遅れる場合があります。

Windows 版のインストーラーは未署名です。Mac 版はローカル署名のみで、公証は受けていません。Android では署名済みの APK を使用してください。iPhone の実機用 ZIP には Apple の署名とプロビジョニングプロファイルが必要です。[リリースノート](RELEASE.md)と[プライバシーについて](PRIVACY.md)もご確認ください。
