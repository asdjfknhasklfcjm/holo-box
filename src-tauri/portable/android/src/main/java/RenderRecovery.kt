package com.holobox.portable

import android.app.Activity
import android.app.AlertDialog
import android.os.SystemClock
import android.view.ViewGroup
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebView
import java.lang.ref.WeakReference
import java.util.Locale

/**
 * Called by wry's client on the main thread. A lost renderer invalidates that
 * WebView permanently. Recreate the activity so wry builds a fresh bridge with
 * its original protocol restrictions. Never navigate to an external recovery URL.
 */
object RenderRecovery {
    private var plugin: WeakReference<HoloPortablePlugin>? = null
    private var lastRecovery: Long? = null
    @Volatile private var preferred: String? = null

    internal fun remember(value: HoloPortablePlugin) {
        plugin = WeakReference(value)
    }

    internal fun language(code: String) {
        if (code in listOf("zh-CN", "zh-TW", "en", "ja")) preferred = code
    }

    private fun choose(cn: String, tw: String, en: String, ja: String): String {
        val lang = preferred ?: Locale.getDefault().toLanguageTag()
        return when {
            lang.startsWith("ja") -> ja
            lang.startsWith("zh") && listOf("TW", "HK", "MO", "Hant").any { lang.contains(it) } -> tw
            lang.startsWith("zh") -> cn
            else -> en
        }
    }
    internal fun retry() = choose("重新加载", "重新載入", "Reload", "再読み込み")

    fun created(view: WebView) {
        // Tauri keeps the plugin handle on configuration changes. Reconnect its
        // insets, media overlay and Back handler to this specific new window.
        view.post {
            if (view.isAttachedToWindow) plugin?.get()?.attachWindow(view)
        }
    }

    fun gone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
        val activity = view.context as? Activity ?: return false
        val parent = view.parent as? ViewGroup
        val current = parent != null && !activity.isFinishing && !activity.isDestroyed
        parent?.removeView(view)
        view.destroy()
        if (!current) return true
        val now = SystemClock.elapsedRealtime()
        val recent = lastRecovery?.let { now - it in 0L..120_000L } == true
        lastRecovery = now
        android.util.Log.w("HoloBoxWindow", "Renderer lost. Crashed=" + detail.didCrash() + " repeated=" + recent)
        // Do not recreate while the system is still notifying other affected
        // views. Never retry in a loop on an incompatible system WebView.
        activity.window.decorView.post {
            if (activity.isDestroyed || activity.isFinishing) return@post
            if (!recent) {
                activity.recreate()
                return@post
            }
            AlertDialog.Builder(activity)
                .setTitle("Holo Box")
                .setMessage(choose(
                    "界面多次停止运行。请关闭暂时不用的应用，并检查 Android System WebView 更新。重新加载会保留已保存的资料。",
                    "介面多次停止運作。請關閉暫時不用的應用程式，並檢查 Android System WebView 更新。重新載入會保留已儲存的資料。",
                    "The screen stopped working again. Close unused apps and check for Android System WebView updates. Reloading keeps your saved data.",
                    "画面が繰り返し停止しました。使っていないアプリを閉じ、Android System WebView の更新を確認してください。再読み込みしても保存済みのデータは残ります。"
                ))
                .setCancelable(false)
                .setPositiveButton(retry()) { _, _ -> activity.recreate() }
                .setNegativeButton(choose("关闭", "關閉", "Close", "閉じる")) { _, _ -> activity.finish() }
                .show()
        }
        return true
    }
}
