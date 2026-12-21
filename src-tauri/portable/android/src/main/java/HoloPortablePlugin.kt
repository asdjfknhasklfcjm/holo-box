package com.holobox.portable

import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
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
import java.util.UUID
import kotlin.concurrent.thread

@TauriPlugin(permissions = [
    Permission(strings = [Manifest.permission.POST_NOTIFICATIONS], alias = "banners")
])
class HoloPortablePlugin(private val host: Activity) : Plugin(host) {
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

    override fun onPause(activity: AppCompatActivity) { inlinePlayer?.pause() }
    override fun onResume(activity: AppCompatActivity) { inlinePlayer?.resume() }
    override fun onDestroy(activity: AppCompatActivity) {
        inlinePlayer?.release()
        inlinePlayer = null
    }

    override fun load(webView: WebView) {
        super.load(webView)
        host.runOnUiThread {
            inlinePlayer?.release()
            inlinePlayer=InlinePlayer(host, webView)
            receive(host.intent)
            val content = host.findViewById<View>(android.R.id.content)
            ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
                val safe = insets.getInsets(WindowInsetsCompat.Type.systemBars() or
                    WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
                v.setPadding(safe.left, safe.top, safe.right, safe.bottom)
                WindowInsetsCompat.CONSUMED
            }
            ViewCompat.requestApplyInsets(content)
            val activity = host as? ComponentActivity ?: return@runOnUiThread
            activity.onBackPressedDispatcher.addCallback(activity, object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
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
        if (permissionState() != 2) { invoke.resolve(value("ok", false)); return }
        val payload = invoke.getArgs()
        val key = payload.getString("key")
        val token = UUID.randomUUID().toString()
        try {
            service.createNotificationChannel(NotificationChannel(channelId, "Holo Box", NotificationManager.IMPORTANCE_DEFAULT))
            val now = System.currentTimeMillis()
            val edits = prefs.edit()
            for ((id, stored) in prefs.all) {
                if (id.startsWith("tap-") && stored is String &&
                    ((stored.substringBefore('|').toLongOrNull() ?: 0L) < now - 30L * 86400000L || stored.substringAfter('|') == key)) {
                    edits.remove(id)
                }
            }
            edits.putString("tap-$token", "$now|$key").apply()
            val intent = Intent(host, host.javaClass).apply {
                flags = Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
                putExtra("holoTap", token)
            }
            val click = PendingIntent.getActivity(host, token.hashCode(), intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
            val message = Notification.Builder(host, channelId)
                .setSmallIcon(R.drawable.ic_holo_note)
                .setContentTitle(payload.getString("title")).setContentText(payload.getString("body"))
                .setContentIntent(click).setAutoCancel(true).build()
            service.notify(key, 1, message)
            invoke.resolve(value("ok", true))
        } catch (_: Exception) {
            prefs.edit().remove("tap-$token").apply()
            invoke.resolve(value("ok", false))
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
