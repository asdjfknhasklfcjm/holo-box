package com.holobox.portable

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import org.json.JSONArray
import org.json.JSONObject
import java.util.Calendar
import java.util.UUID

// No exported endpoint or exact alarm permission. Timers only carry opaque
// tokens. Updated/removed plans invalidate old alarms, even if already queued.
class PlannedReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val token = intent.data?.lastPathSegment?.takeIf { it.length == 36 } ?: return
        PhoneReminders.due(context, token)
    }
}

internal object PhoneReminders {
    private const val PREFIX = "schedule-"
    private const val CHANNEL = "activity"
    private fun store(context: Context) =
        context.getSharedPreferences("holo_notifications", Context.MODE_PRIVATE)

    private fun timer(context: Context, token: String, create: Boolean): PendingIntent? {
        val intent = Intent(context, PlannedReminderReceiver::class.java)
            .setData(Uri.Builder().scheme("hb-alarm").authority("local").appendPath(token).build())
        val which = if (create) PendingIntent.FLAG_UPDATE_CURRENT else PendingIntent.FLAG_NO_CREATE
        return PendingIntent.getBroadcast(context, 0, intent, which or PendingIntent.FLAG_IMMUTABLE)
    }

    // Main-thread calls only. Do not wake an application on a fixed interval.
    fun reconcile(ctx: Context, args: JSONObject): Boolean {
        val prefs = store(ctx)
        val alarms = ctx.getSystemService(Context.ALARM_SERVICE) as AlarmManager
        val wanted = mutableMapOf<String, JSONObject>()
        val list = args.getJSONArray("rows")
        val now = System.currentTimeMillis() / 1000
        for (i in 0 until minOf(48, list.length())) {
            val row = list.getJSONObject(i)
            val key = row.getString("key")
            val at = row.getLong("at")
            if (key.startsWith("project:") && at > now && at < row.getLong("expires")) {
                args.optJSONArray("quiet")?.let { row.put("quiet", it) }
                wanted[key] = row
            }
        }
        val edits = prefs.edit()
        for ((id, stored) in prefs.all) {
            if (id.startsWith("posted-") && stored is Long && stored <= now) edits.remove(id)
            if (!id.startsWith(PREFIX)) continue
            val token = id.removePrefix(PREFIX)
            val pi = timer(ctx, token, false)
            val key = runCatching { JSONObject(stored as String).getString("key") }.getOrNull()
            if (pi != null && key != null && wanted[key]?.toString() == stored) {
                wanted.remove(key)
            } else {
                if (pi != null) {
                    runCatching { alarms.cancel(pi) }
                    pi.cancel()
                }
                edits.remove(id)
            }
        }
        edits.apply()
        var ok = true
        for (row in wanted.values) {
            val token = UUID.randomUUID().toString()
            val id = PREFIX + token
            try {
                val alarm = requireNotNull(timer(ctx, token, true))
                prefs.edit().putString(id, row.toString()).apply()
                alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, row.getLong("at") * 1000L, alarm)
            } catch (_: Exception) {
                prefs.edit().remove(id).apply()
                ok = false
            }
        }
        return ok
    }

    fun due(ctx: Context, token: String) {
        val prefs = store(ctx)
        val id = PREFIX + token
        val source = prefs.getString(id, null) ?: return
        prefs.edit().remove(id).apply()
        val row = runCatching { JSONObject(source) }.getOrNull() ?: return
        val now = System.currentTimeMillis() / 1000
        if (now < row.optLong("at") || now >= row.optLong("expires")) return
        // A dozing phone may deliver an inexact alarm after quiet hours begin.
        if (isQuiet(row.optJSONArray("quiet"))) return
        deliver(ctx, row)
    }

    private fun isQuiet(range: JSONArray?): Boolean {
        if (range == null || range.length() != 2) return false
        val now = Calendar.getInstance().get(Calendar.HOUR_OF_DAY)
        val a = range.optInt(0)
        val b = range.optInt(1)
        return if (a < b) now in a until b else a != b && (now >= a || now < b)
    }

    fun deliver(ctx: Context, message: JSONObject): Boolean {
        val key = message.optString("key")
        if (key.isEmpty()) return false
        val prefs = store(ctx)
        val service = ctx.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val token = UUID.randomUUID().toString()
        val now = System.currentTimeMillis()
        if (prefs.getLong("posted-$key", 0) > now / 1000) return true
        return try {
            if (!service.areNotificationsEnabled()) return false
            service.createNotificationChannel(NotificationChannel(CHANNEL, "Holo Box", NotificationManager.IMPORTANCE_DEFAULT))
            if (service.getNotificationChannel(CHANNEL)?.importance == NotificationManager.IMPORTANCE_NONE) return false
            val launch = ctx.packageManager.getLaunchIntentForPackage(ctx.packageName) ?: return false
            launch.flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
            launch.putExtra("holoTap", token)
            val click = PendingIntent.getActivity(ctx, token.hashCode(), launch, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
            val notification = Notification.Builder(ctx, CHANNEL)
                .setSmallIcon(R.drawable.ic_holo_note)
                .setContentTitle(message.getString("title")).setContentText(message.getString("body"))
                .setContentIntent(click).setAutoCancel(true)
                .setOnlyAlertOnce(key.startsWith("project:")).build()
            val edits = prefs.edit()
            for ((id, stored) in prefs.all) {
                if (id.startsWith("tap-") && stored is String &&
                    ((stored.substringBefore('|').toLongOrNull() ?: 0L) < now - 30L * 86400000L || stored.substringAfter('|') == key)) {
                    edits.remove(id)
                }
            }
            edits.putString("tap-$token", "$now|$key").apply()
            service.notify(key, 1, notification)
            if (key.startsWith("project:")) {
                prefs.edit().putLong("posted-$key", message.optLong("expires", now/1000 + 172800)).apply()
            }
            true
        } catch (_: Exception) {
            prefs.edit().remove("tap-$token").apply()
            false
        }
    }
}
