package com.holobox.windowtest;

import android.accessibilityservice.AccessibilityServiceInfo;
import android.app.Activity;
import android.app.Application;
import android.app.Instrumentation;
import android.app.UiAutomation;
import android.content.Intent;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityNodeInfo;
import android.webkit.WebView;
import android.webkit.WebViewRenderProcess;

import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;

// A separate instrumentation APK for a disposable emulator. The release app
// has no renderer termination command, test intent, URL or debugging bridge.
public final class WindowTest extends Instrumentation implements Application.ActivityLifecycleCallbacks {
    private volatile Activity active;

    @Override public void onCreate(Bundle args) {
        super.onCreate(args);
        start();
    }

    @Override public void onActivityResumed(Activity a) { active = a; }
    @Override public void onActivityPaused(Activity a) { if (active == a) active = null; }
    @Override public void onActivityCreated(Activity a, Bundle b) {}
    @Override public void onActivityStarted(Activity a) {}
    @Override public void onActivityStopped(Activity a) {}
    @Override public void onActivityDestroyed(Activity a) {}
    @Override public void onActivitySaveInstanceState(Activity a, Bundle b) {}

    private WebView find(View v) {
        if (v instanceof WebView) return (WebView)v;
        if (v instanceof ViewGroup) {
            ViewGroup g = (ViewGroup)v;
            for (int i=0; i<g.getChildCount(); ++i) {
                WebView w = find(g.getChildAt(i));
                if (w != null) return w;
            }
        }
        return null;
    }

    private boolean javascript(Activity a, String expr) throws InterruptedException {
        CountDownLatch done = new CountDownLatch(1);
        AtomicReference<Boolean> result = new AtomicReference<>(false);
        runOnMainSync(() -> {
            WebView w = find(a.getWindow().getDecorView());
            if (w == null || !w.isAttachedToWindow()) {
                done.countDown();
                return;
            }
            w.evaluateJavascript(expr, value -> {
                result.set("true".equals(value));
                done.countDown();
            });
        });
        return done.await(4, TimeUnit.SECONDS) && result.get();
    }

    private Activity ready(Activity prior) throws InterruptedException {
        long until = SystemClock.uptimeMillis()+50_000;
        while (SystemClock.uptimeMillis() < until) {
            Activity current = active;
            if (current != null && current != prior &&
                    javascript(current, "!!document.querySelector('main') && " +
                            "!!document.querySelector('.hand-dock button[data-page=more]') && " +
                            "typeof window.__hbBack==='function'")) {
                SystemClock.sleep(1600);
                if (active == current) return current;
            }
            SystemClock.sleep(500);
        }
        throw new AssertionError("Restored screen not available");
    }

    private void endRenderer(Activity a) {
        AtomicReference<Boolean> ended = new AtomicReference<>(false);
        runOnMainSync(() -> {
            WebView w = find(a.getWindow().getDecorView());
            WebViewRenderProcess renderer = w == null ? null : w.getWebViewRenderProcess();
            ended.set(renderer != null && renderer.terminate());
        });
        if (!ended.get()) throw new AssertionError("No separate page process");
    }

    private void confirmReload() {
        UiAutomation automation = getUiAutomation();
        AccessibilityServiceInfo info = automation.getServiceInfo();
        info.flags |= AccessibilityServiceInfo.FLAG_REPORT_VIEW_IDS;
        automation.setServiceInfo(info);
        long until = SystemClock.uptimeMillis()+22_000;
        while (SystemClock.uptimeMillis() < until) {
            AccessibilityNodeInfo root = automation.getRootInActiveWindow();
            if (root != null && "com.holobox.mobile".equals(String.valueOf(root.getPackageName()))) {
                for (AccessibilityNodeInfo node : root.findAccessibilityNodeInfosByViewId("android:id/button1")) {
                    String label = String.valueOf(node.getText());
                    if (label.matches("(?i)Reload|重新加载|重新載入|再読み込み")
                            && node.performAction(AccessibilityNodeInfo.ACTION_CLICK)) return;
                }
            }
            SystemClock.sleep(500);
        }
        throw new AssertionError("Second failure did not offer Reload");
    }

    @Override public void onStart() {
        String step = "start";
        Bundle result = new Bundle();
        try {
            Intent intent = new Intent().setClassName("com.holobox.mobile", "com.holobox.mobile.MainActivity")
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
            Activity initial = startActivitySync(intent);
            initial.getApplication().registerActivityLifecycleCallbacks(this);
            active = initial;
            step = "initial screen";
            Activity first = ready(null);
            step = "first renderer loss";
            endRenderer(first);
            Activity second = ready(first);
            step = "newly attached menu";
            if (!javascript(second, "document.querySelector('.hand-dock button[data-page=more]').click();true"))
                throw new AssertionError("menu");
            SystemClock.sleep(1600);
            if (!javascript(second, "!!document.querySelector('.hand-menu')")) throw new AssertionError("open");
            step = "restored back handler";
            sendKeyDownUpSync(KeyEvent.KEYCODE_BACK);
            SystemClock.sleep(1800);
            if (active != second || !javascript(second, "!document.querySelector('.hand-menu')"))
                throw new AssertionError("back");
            step = "second renderer loss";
            endRenderer(second);
            confirmReload();
            step = "reload after repeated loss";
            ready(second);
            result.putString("windowTest","passed");
            finish(Activity.RESULT_OK, result);
        } catch (Throwable problem) {
            result.putString("windowTest",step+" "+problem.getClass().getSimpleName());
            finish(Activity.RESULT_CANCELED, result);
        }
    }
}
