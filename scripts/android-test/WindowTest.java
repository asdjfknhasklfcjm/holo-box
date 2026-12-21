package com.holobox.windowtest;

import android.accessibilityservice.AccessibilityServiceInfo;
import android.app.Activity;
import android.app.Application;
import android.app.Instrumentation;
import android.app.UiAutomation;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityNodeInfo;
import android.webkit.WebView;
import android.webkit.WebViewRenderProcess;

import org.json.JSONArray;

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

    private String evaluate(Activity a, String expr) throws InterruptedException {
        CountDownLatch done = new CountDownLatch(1);
        AtomicReference<String> result = new AtomicReference<>();
        runOnMainSync(() -> {
            WebView w = find(a.getWindow().getDecorView());
            if (w == null || !w.isAttachedToWindow()) {
                done.countDown();
                return;
            }
            w.evaluateJavascript(expr, value -> {
                result.set(value);
                done.countDown();
            });
        });
        return done.await(4, TimeUnit.SECONDS) ? result.get() : null;
    }

    private boolean javascript(Activity a, String expr) throws InterruptedException {
        return "true".equals(evaluate(a, expr));
    }

    // Check a real screen bitmap. An accessibility node and a decoded <img>
    // can both exist when a WebView tile to the right of the menu is blank.
    private void checkPaint(Activity a, int target) throws Exception {
        int[] location = new int[3];
        for (int attempt=0;attempt<9;attempt++) {
            SystemClock.sleep(450);
            String box = evaluate(a, "(()=>{const i=document.querySelector('#test-live img');" +
                    "if(!i?.naturalWidth)return null;const b=i.getBoundingClientRect();" +
                    "return [b.left,b.top,b.width,b.height,innerWidth]})()");
            if (box==null || "null".equals(box)) continue;
            JSONArray rect = new JSONArray(box);
            runOnMainSync(() -> {
                WebView view = find(a.getWindow().getDecorView());
                if (view != null) {
                    int[] offset = new int[2];
                    view.getLocationOnScreen(offset);
                    location[0]=offset[0]; location[1]=offset[1]; location[2]=view.getWidth();
                }
            });
            double scale = location[2]/rect.getDouble(4);
            Bitmap screen = getUiAutomation().takeScreenshot();
            if (screen == null) continue;
            if (screen.getConfig()==Bitmap.Config.HARDWARE) {
                Bitmap sw=screen.copy(Bitmap.Config.ARGB_8888,false);
                screen.recycle();
                screen=sw;
            }
            boolean ok = rect.getDouble(2)>160 && rect.getDouble(3)>80;
            try {
                for (double dx : new double[]{.30,.53,.80}) {
                    for (double dy : new double[]{.11,.23,.47}) {
                        int x=location[0]+(int)Math.round((rect.getDouble(0)+rect.getDouble(2)*dx)*scale);
                        int y=location[1]+(int)Math.round((rect.getDouble(1)+rect.getDouble(3)*dy)*scale);
                        if (x<0 || y<0 || x>=screen.getWidth() || y>=screen.getHeight()) {
                            ok=false;
                            continue;
                        }
                        int pixel=screen.getPixel(x,y);
                        if (Math.abs(Color.red(pixel)-Color.red(target))>30 ||
                                Math.abs(Color.green(pixel)-Color.green(target))>30 ||
                                Math.abs(Color.blue(pixel)-Color.blue(target))>30) ok=false;
                    }
                }
            } finally {
                screen.recycle();
            }
            if (ok) return;
        }
        throw new AssertionError("Live thumbnail was not painted");
    }

    // Use a locally generated thumbnail inside the same layout, even when
    // upstream has no active streams. This test runs only on the temporary
    // signed emulator APK and never writes a feed entry or a user setting.
    private void checkLiveRail(Activity a) throws Exception {
        if (!javascript(a, "document.querySelector('.hand-dock button[data-page=all]').click();true"))
            throw new AssertionError("Home");
        SystemClock.sleep(1100);
        String insert="(()=>{const s=document.querySelector('main .live-section');if(!s)return false;" +
                "const g=document.createElement('div');g.id='test-live';g.className='live-grid';" +
                "g.innerHTML='<article class=video-tile><button class=live-card>" +
                "<div class=live-image><span class=cover><img alt=\"\" loading=lazy></span>" +
                "<span class=\"live-label live\">LIVE</span></div>" +
                "<div class=live-details><div class=live-title>Test</div></div></button>" +
                "<button class=\"material-menu touch-icon\">⌄</button></article>';" +
                "s.querySelector('.section-heading').after(g);" +
                "g.scrollIntoView({block:'center',behavior:'instant'});return true})()";
        if (!javascript(a, insert)) throw new AssertionError("Missing live rail");
        String draw="((n,color)=>{const g=document.querySelector('#test-live'),a=g.firstElementChild;" +
                "if(n===2)g.append(a.cloneNode(true));else if(g.childElementCount>1)g.lastElementChild.remove();" +
                "const c=document.createElement('canvas');c.width=320;c.height=180;const p=c.getContext('2d');" +
                "p.fillStyle=color;p.fillRect(0,0,320,180);g.querySelector('img').src=c.toDataURL();" +
                "g.scrollIntoView({block:'center',behavior:'instant'});return true})";
        if (!javascript(a,draw+"(1,'#1ea0d7')")) throw new AssertionError("Single");
        checkPaint(a,0xff1ea0d7);
        if (!javascript(a,draw+"(2,'#ec7045')")) throw new AssertionError("Multiple");
        checkPaint(a,0xffec7045);
        if (!javascript(a,draw+"(1,'#30bb77')")) throw new AssertionError("Restored");
        checkPaint(a,0xff30bb77);
        javascript(a,"document.querySelector('#test-live').remove();true");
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
            step = "live cover in single, multiple and single again";
            checkLiveRail(first);
            result.putString("livePaint","passed");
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
