package com.holobox.portable

import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.view.MotionEvent
import android.view.ViewGroup
import org.json.JSONObject
import kotlin.math.abs
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.webkit.RenderProcessGoneDetail
import android.widget.Button
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import kotlin.math.max
import kotlin.math.roundToInt

/** No Tauri bridge or JavaScript interface is installed in this view. */
internal class InlinePlayer(private val host: Activity, private val root: WebView) {
    private var token: String? = null
    private var surface: WebView? = null
    private var retry: Button? = null

    fun release() {
        retry?.let { (it.parent as? ViewGroup)?.removeView(it) }
        retry = null
        surface?.let { child ->
            (child.parent as? ViewGroup)?.removeView(child)
            child.stopLoading()
            child.destroy()
        }
        token = null
        surface = null
    }

    fun pause() {
        surface?.evaluateJavascript("if(window.hbPause)window.hbPause()", null)
        surface?.onPause()
    }

    fun resume() { surface?.onResume() }

    private fun reply(invoke: Invoke, ms: Long = -1L) {
        invoke.resolve(JSObject().apply { put("ms", ms) })
    }

    // A sibling WebView receives the touches, so the React parent cannot
    // observe the swipe. This passive listener always returns false to leave
    // native controls and horizontal seeking completely untouched.
    private fun enableSwipes(child: WebView, session: String) {
        val density = child.resources.displayMetrics.density
        var x0 = 0f
        var y0 = 0f
        var down: Long? = null
        child.setOnTouchListener { _, e ->
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    x0 = e.x
                    y0 = e.y
                    down = e.eventTime
                }
                MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_POINTER_DOWN -> down = null
                MotionEvent.ACTION_UP -> {
                    val t = down
                    down = null
                    val dy = e.y - y0
                    if (t != null && e.eventTime - t < 900 && token == session &&
                        surface === child && abs(dy) > 62 * density && abs(dy) > 2 * abs(e.x - x0)) {
                        val step = if (dy < 0) 1 else -1
                        val detail = JSONObject().put("token",session).put("step",step)
                        root.evaluateJavascript("window.dispatchEvent(new CustomEvent('hb-inline-swipe',{detail:$detail}));",null)
                    }
                }
            }
            false
        }
    }

    private fun open(data: JSONObject, session: String): WebView {
        val html = data.getString("html")
        val parent = root.parent as? ViewGroup ?: error("Player host is unavailable")
        val child = WebView(host)
        child.setBackgroundColor(Color.BLACK)
        child.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            mediaPlaybackRequiresUserGesture = false
            allowFileAccess = false
            allowContentAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            javaScriptCanOpenWindowsAutomatically = false
        }
        if (data.optBoolean("shorts")) enableSwipes(child, session)
        child.webChromeClient = WebChromeClient()
        child.webViewClient = object: WebViewClient() {
            override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                val params = view.layoutParams
                val left = view.x
                val top = view.y
                (view.parent as? ViewGroup)?.removeView(view)
                view.destroy()
                if (surface !== view || session != token) return true
                surface = null
                // Keep the surrounding stream controls usable. In particular,
                // a delayed callback must not reload a different Short.
                parent.post {
                    if (!root.isAttachedToWindow || token != session || surface != null ||
                        host.isDestroyed || host.isFinishing) return@post
                    val button = Button(host)
                    button.text = RenderRecovery.retry()
                    retry = button
                    parent.addView(button, params)
                    button.x = left
                    button.y = top
                    button.setOnClickListener {
                        if (token == session && retry === button && root.isAttachedToWindow) {
                            runCatching { open(data, session) }.onSuccess { fresh ->
                                fresh.layoutParams = button.layoutParams
                                fresh.x = button.x
                                fresh.y = button.y
                                parent.removeView(button)
                                retry = null
                            }.onFailure {
                                surface?.let { orphan -> parent.removeView(orphan); orphan.destroy() }
                                surface = null
                            }
                        }
                    }
                }
                return true
            }
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                if (!request.isForMainFrame) return request.url.scheme !in listOf("https", "about")
                if (request.hasGesture() && request.url.scheme == "https" &&
                    request.url.host in listOf("youtube.com","www.youtube.com","m.youtube.com","youtu.be")) {
                    runCatching { host.startActivity(Intent(Intent.ACTION_VIEW, request.url)) }
                }
                return true
            }
        }
        parent.addView(child, 1, 1)
        surface = child
        token = session
        // App identity for the official embed, with no remote HTML wrapper.
        child.loadDataWithBaseURL("https://" + host.packageName + "/", html, "text/html", "UTF-8", null)
        return child
    }

    fun dispatch(invoke: Invoke) {
        val data = invoke.getArgs()
        val action = data.getString("op")
        val session = data.getString("token")
        if (action == "open") {
            release()
            open(data, session)
        }
        if (token != session) return reply(invoke)
        when (action) {
            "close" -> release()
            "position" -> {
                val player = surface ?: return reply(invoke)
                player.evaluateJavascript("window.hbPosition ? window.hbPosition() : -1") { raw ->
                    reply(invoke, raw?.toLongOrNull() ?: -1L)
                }
                return
            }
            else -> {
                val player = surface ?: retry ?: return reply(invoke)
                val rect = data.getJSONArray("rect")
                val parent = root.parent as? ViewGroup ?: return invoke.reject("No view")
                val positions = IntArray(2)
                val outer = IntArray(2)
                root.getLocationInWindow(positions)
                parent.getLocationInWindow(outer)
                val x = positions[0] - outer[0] + (rect.getDouble(0) * root.width).roundToInt()
                val y = positions[1] - outer[1] + (rect.getDouble(1) * root.height).roundToInt()
                val width = max(1, (rect.getDouble(2) * root.width).roundToInt())
                val height = max(1, (rect.getDouble(3) * root.height).roundToInt())
                val params = player.layoutParams
                params.width = width
                params.height = height
                player.layoutParams = params
                player.addOnLayoutChangeListener(object : android.view.View.OnLayoutChangeListener {
                    override fun onLayoutChange(v: android.view.View, l: Int, t: Int, r: Int, b: Int,
                        oldL: Int, oldT: Int, oldR: Int, oldB: Int) {
                        v.removeOnLayoutChangeListener(this)
                        v.x = x.toFloat()
                        v.y = y.toFloat()
                    }
                })
                player.x = x.toFloat()
                player.y = y.toFloat()
                player.bringToFront()
            }
        }
        reply(invoke)
    }
}
