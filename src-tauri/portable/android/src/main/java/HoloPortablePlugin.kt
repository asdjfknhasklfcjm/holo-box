package com.holobox.portable

import android.Manifest
import android.app.Activity
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.provider.Settings
import android.view.View
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.appcompat.app.AppCompatActivity
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.ActivityResult
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import kotlin.concurrent.thread

@TauriPlugin(permissions = [
    Permission(strings = [Manifest.permission.POST_NOTIFICATIONS], alias = "banners"),
    Permission(strings = ["android.permission.ACCESS_LOCAL_NETWORK"], alias = "lan")
])
class HoloPortablePlugin(initial: Activity) : Plugin(initial) {
    @Volatile private var host: Activity = initial
    private var bound: java.lang.ref.WeakReference<WebView>? = null

    @Command
    fun windowLanguage(invoke: Invoke) {
        RenderRecovery.language(invoke.getArgs().getString("language"))
        invoke.resolve(JSObject())
    }

    private val service get() = host.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
    private val prefs get() = host.getSharedPreferences("holo_notifications", Context.MODE_PRIVATE)
    private val taps = ArrayDeque<String>()
    private var target: Invoke? = null
    private var exporting = false
    private val channelId = "activity"

    private fun value(name: String, data: Any): JSObject = JSObject().apply { put(name, data) }

    private var inlinePlayer: InlinePlayer? = null

    @Command
    fun inlineVideo(invoke: Invoke) {
        host.runOnUiThread {
            try {
                val child = inlinePlayer ?: return@runOnUiThread invoke.reject("No view")
                child.dispatch(invoke)
            } catch (_: Exception) { inlinePlayer?.release(); invoke.reject("Player unavailable") }
        }
    }

    // Only report whether the OS treats the network as costly. The monitor
    // never reads identifiers, Wi-Fi names, addresses or the connection type.
    private var active = true
    private var awaitingBudget: Invoke? = null
    private var lastSent: Pair<Boolean,Boolean>? = null
    private var monitoring = false
    private val connectivity get() = host.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
    private val monitor = object : ConnectivityManager.NetworkCallback() {
        override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) = reportCost()
        override fun onLost(network: Network) = reportCost()
        override fun onAvailable(network: Network) = reportCost()
    }
    private fun reportCost() {
        host.runOnUiThread {
            val call = awaitingBudget ?: return@runOnUiThread
            val metered = runCatching { connectivity.isActiveNetworkMetered }.getOrDefault(true)
            val state = Pair(active, metered)
            if (lastSent == state) return@runOnUiThread
            awaitingBudget = null
            lastSent = state
            call.resolve(JSObject().apply { put("active", active); put("metered", metered) })
        }
    }
    @Command
    fun takeBudget(invoke: Invoke) {
        host.runOnUiThread {
            if (!monitoring) {
                monitoring = runCatching { connectivity.registerDefaultNetworkCallback(monitor) }.isSuccess
            }
            awaitingBudget?.resolve(JSObject())
            awaitingBudget = invoke
            reportCost()
        }
    }
    override fun onPause(activity: AppCompatActivity) {
        active = false
        reportCost()
        inlinePlayer?.pause()
    }
    override fun onResume(activity: AppCompatActivity) {
        host = activity
        active = true
        reportCost()
        inlinePlayer?.resume()
    }
    override fun onDestroy(activity: AppCompatActivity) {
        if (activity !== host) return
        inlinePlayer?.release()
        inlinePlayer = null
        bound = null
        if (activity.isChangingConfigurations) return
        if (monitoring) runCatching { connectivity.unregisterNetworkCallback(monitor) }
        monitoring = false
        awaitingBudget?.resolve(JSObject())
        awaitingBudget = null
    }

    override fun load(webView: WebView) {
        super.load(webView)
        host.runOnUiThread {
            RenderRecovery.remember(this)
            attachWindow(webView)
        }
    }

    internal fun attachWindow(webView: WebView) {
        if (bound?.get() === webView) return
        val current = webView.context as? Activity ?: return
        if (current.isFinishing || current.isDestroyed) return
        host = current
        bound = java.lang.ref.WeakReference(webView)
        with(current) {
            inlinePlayer?.release()
            inlinePlayer=InlinePlayer(host, webView)
            // Report a stalled startup once. Only fixed counters are returned.
            // No title, error message, body text, storage value or URL is logged.
            webView.postDelayed({
                if (webView.isAttachedToWindow && !host.isFinishing && !host.isDestroyed) {
                    webView.evaluateJavascript("""
                        (function(){
                            if (document.querySelector("main,.launch-help,.startup:not(.boot-card)")) return 0;
                            var progress=document.getElementById("boot-stage");
                            return (progress?progress.value:0)
                                + 10*Number(!!window.__TAURI_INTERNALS__)
                                + 100*Number(!!window.ipc)
                                + 1000*Number(!!window.isSecureContext)
                                + 10000*Number(document.readyState==="complete")
                                + 100000*Number(!!window.__hbEntry)
                                + 1000000*Number(!!window.__hbEntryError);
                        })()
                    """.trimIndent()) { code ->
                        val state=code?.toIntOrNull()
                        if (state != 0) android.util.Log.w("HoloBoxLaunch","Startup stage " + (state ?: -1))
                    }
                }
            }, 16000)
            receive(host.intent)
            val content = host.findViewById<View>(android.R.id.content)
            ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
                val safe = insets.getInsets(WindowInsetsCompat.Type.systemBars() or
                    WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
                v.setPadding(safe.left, safe.top, safe.right, safe.bottom)
                WindowInsetsCompat.CONSUMED
            }
            ViewCompat.requestApplyInsets(content)
            val activity = host as? ComponentActivity ?: return
            activity.onBackPressedDispatcher.addCallback(activity, object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
                    if (!webView.isAttachedToWindow || activity.isFinishing) return
                    webView.evaluateJavascript("typeof window.__hbBack==='function' && window.__hbBack()===true") { handled ->
                        if (handled != "true" && !activity.isFinishing) {
                            isEnabled = false
                            try { activity.onBackPressedDispatcher.onBackPressed() }
                            finally { isEnabled = true }
                        }
                    }
                }
            })
        }
    }

    override fun onNewIntent(intent: Intent) { host.runOnUiThread { receive(intent) } }

    private fun receive(intent: Intent?) {
        val secret = intent?.getStringExtra("holoTap")?.takeIf { it.length == 36 } ?: return
        // Never accept a deep-link destination supplied by another application.
        val stored = prefs.getString("tap-$secret", null) ?: return
        prefs.edit().remove("tap-$secret").apply()
        intent.removeExtra("holoTap")
        taps.addLast(stored.substringAfter('|'))
        flush()
    }

    private fun flush() {
        val pending = target ?: return
        if (taps.isEmpty()) return
        target = null
        pending.resolve(value("key", taps.removeFirst()))
    }

    @Command
    fun takeAction(invoke: Invoke) {
        host.runOnUiThread {
            target?.resolve(value("key", ""))
            target = invoke
            flush()
        }
    }

    private fun localNetworkAllowed(): Boolean =
        Build.VERSION.SDK_INT < 37 || host.applicationInfo.targetSdkVersion < 37 ||
            host.checkSelfPermission("android.permission.ACCESS_LOCAL_NETWORK") == PackageManager.PERMISSION_GRANTED

    @Command
    fun localNetwork(invoke: Invoke) {
        if (!localNetworkAllowed() && invoke.getArgs().optBoolean("request")) {
            requestPermissionForAlias("lan", invoke, "localNetworkResult")
        } else localNetworkResult(invoke)
    }

    @PermissionCallback
    fun localNetworkResult(invoke: Invoke) { invoke.resolve(value("ok", localNetworkAllowed())) }

    private fun permissionState(): Int {
        if (Build.VERSION.SDK_INT >= 33 &&
            host.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            return if (prefs.getBoolean("requested", false)) 1 else 0
        }
        val channel = service.getNotificationChannel(channelId)
        return if (service.areNotificationsEnabled() && channel?.importance != NotificationManager.IMPORTANCE_NONE) 2 else 1
    }

    @Command
    fun permission(invoke: Invoke) {
        if (Build.VERSION.SDK_INT >= 33 && invoke.getArgs().optBoolean("request") &&
            host.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            prefs.edit().putBoolean("requested", true).apply()
            requestPermissionForAlias("banners", invoke, "permissionResult")
        } else permissionResult(invoke)
    }

    @PermissionCallback
    fun permissionResult(invoke: Invoke) { invoke.resolve(value("state", permissionState())) }

    @Command
    fun notificationSettings(invoke: Invoke) {
        try {
            host.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, host.packageName))
            invoke.resolve(value("ok", true))
        } catch (_: Exception) { invoke.resolve(value("ok", false)) }
    }

    @Command
    fun deliver(invoke: Invoke) {
        host.runOnUiThread {
            val ok = permissionState() == 2 && PhoneReminders.deliver(host, invoke.getArgs())
            invoke.resolve(value("ok", ok))
        }
    }

    @Command
    fun planReminders(invoke: Invoke) {
        host.runOnUiThread {
            try { invoke.resolve(value("ok", PhoneReminders.reconcile(host, invoke.getArgs()))) }
            catch (_: Exception) { invoke.resolve(value("ok", false)) }
        }
    }

    // The system document picker grants access to one destination only.
    @Command
    fun exportFile(invoke: Invoke) {
        val src = File(invoke.getArgs().getString("path"))
        if (!src.isFile || exporting) { invoke.reject("File unavailable"); return }
        val dest = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = when (src.extension.lowercase()) {
                "csv" -> "text/csv"
                "png" -> "image/png"
                "jpg", "jpeg" -> "image/jpeg"
                "webp" -> "image/webp"
                "avif" -> "image/avif"
                "gif" -> "image/gif"
                else -> "application/octet-stream"
            }
            putExtra(Intent.EXTRA_TITLE, src.name)
        }
        exporting = true
        try { startActivityForResult(invoke, dest, "fileResult") }
        catch (_: Exception) { exporting = false; invoke.reject("File unavailable") }
    }

    @ActivityCallback
    fun fileResult(invoke: Invoke, result: ActivityResult) {
        exporting = false
        val uri = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || uri == null) {
            invoke.resolve(value("ok", false))
            return
        }
        val src = File(invoke.getArgs().getString("path"))
        thread(name = "holo-file-export") {
            try {
                host.contentResolver.openOutputStream(uri, "wt")?.use { out ->
                    src.inputStream().use { input -> input.copyTo(out) }
                } ?: throw java.io.IOException()
                invoke.resolve(value("ok", true))
            } catch (_: Exception) {
                invoke.reject("File export failed")
            }
        }
    }
}
