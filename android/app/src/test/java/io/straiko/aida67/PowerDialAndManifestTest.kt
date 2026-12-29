package io.straiko.aida67

import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.Canvas
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import android.widget.ScrollView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/**
 * Local Robolectric tests verifying Android touch handling (Connect button regression),
 * Canvas rendering, accessibility labels, and Android 14/15 manifest invariants without a phone.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PowerDialAndManifestTest {

    private fun createMeasuredDial(widthPx: Int = 930, heightPx: Int = 612): PowerDialView {
        val ctx = RuntimeEnvironment.getApplication()
        val dial = PowerDialView(ctx)
        val scroll = ScrollView(ctx)
        scroll.addView(dial)
        dial.measure(
            View.MeasureSpec.makeMeasureSpec(widthPx, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(heightPx, View.MeasureSpec.EXACTLY)
        )
        dial.layout(0, 0, widthPx, heightPx)
        return dial
    }

    private fun motion(action: Int, x: Float, y: Float, downTime: Long): MotionEvent =
        MotionEvent.obtain(downTime, SystemClock.uptimeMillis(), action, x, y, 0)

    @Test
    fun tapInsideDialFiresClickExactlyOnce() {
        val dial = createMeasuredDial()
        var clicks = 0
        dial.setOnClickListener { clicks += 1 }

        val t0 = SystemClock.uptimeMillis()
        val cx = dial.width / 2f
        val cy = dial.height / 2f
        val down = motion(MotionEvent.ACTION_DOWN, cx, cy, t0)
        val up = motion(MotionEvent.ACTION_UP, cx, cy, t0)

        assertTrue("ACTION_DOWN inside dial must be consumed", dial.onTouchEvent(down))
        assertTrue("dial should show pressed state during touch", dial.isPressed)
        assertTrue("ACTION_UP inside dial must be consumed", dial.onTouchEvent(up))
        assertFalse("pressed state must clear after UP", dial.isPressed)
        assertEquals("tap must invoke OnClickListener once", 1, clicks)

        down.recycle()
        up.recycle()
    }

    @Test
    fun tapFarOutsideDialDoesNotTriggerConnectAndLetsScrollViewScroll() {
        val dial = createMeasuredDial()
        var clicks = 0
        dial.setOnClickListener { clicks += 1 }

        val t0 = SystemClock.uptimeMillis()
        val down = motion(MotionEvent.ACTION_DOWN, 2f, 2f, t0)
        assertFalse("ACTION_DOWN far outside dial must pass through to ScrollView", dial.onTouchEvent(down))
        assertEquals(0, clicks)
        down.recycle()
    }

    @Test
    fun cancelledTouchResetsPressedStateWithoutFiringClick() {
        val dial = createMeasuredDial()
        var clicks = 0
        dial.setOnClickListener { clicks += 1 }

        val t0 = SystemClock.uptimeMillis()
        val cx = dial.width / 2f
        val cy = dial.height / 2f
        val down = motion(MotionEvent.ACTION_DOWN, cx, cy, t0)
        val cancel = motion(MotionEvent.ACTION_CANCEL, cx, cy, t0)

        assertTrue(dial.onTouchEvent(down))
        assertTrue(dial.isPressed)
        dial.onTouchEvent(cancel)
        assertFalse(dial.isPressed)
        assertEquals(0, clicks)

        down.recycle()
        cancel.recycle()
    }

    @Test
    fun dialDrawsAllStatesAndUpdatesAccessibilityLabel() {
        val dial = createMeasuredDial()
        val bmp = Bitmap.createBitmap(dial.width, dial.height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bmp)

        assertEquals("Подключить VPN", dial.contentDescription)
        dial.draw(canvas)

        dial.busy = true
        dial.draw(canvas)

        dial.busy = false
        dial.connected = true
        assertEquals("Отключить VPN", dial.contentDescription)
        dial.draw(canvas)
        bmp.recycle()
    }

    @Test
    fun countryFlagViewRendersCommonCodesWithoutCrash() {
        val ctx = RuntimeEnvironment.getApplication()
        val flag = CountryFlagView(ctx)
        flag.measure(
            View.MeasureSpec.makeMeasureSpec(90, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(90, View.MeasureSpec.EXACTLY)
        )
        flag.layout(0, 0, 90, 90)
        val bmp = Bitmap.createBitmap(90, 90, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bmp)
        for (code in listOf("DE", "NL", "PL", "FI", "JP", "RO", "MD", "RU", "AUTO", "")) {
            flag.countryCode = code
            flag.draw(canvas)
        }
        bmp.recycle()
    }

    @Test
    fun manifestDeclaresVpnSpecialUseServiceAndDeepLink() {
        val ctx = RuntimeEnvironment.getApplication()
        val pm = ctx.packageManager
        val pkgInfo = pm.getPackageInfo(ctx.packageName, PackageManager.GET_SERVICES)
        val vpnService = pkgInfo.services?.firstOrNull { it.name == AidaVpnService::class.java.name }
        assertNotNull("AidaVpnService must be registered in AndroidManifest.xml", vpnService)
        assertEquals("android.permission.BIND_VPN_SERVICE", vpnService?.permission)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            assertEquals(
                ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE,
                vpnService?.foregroundServiceType
            )
        }

        val deepLink = Intent(Intent.ACTION_VIEW, Uri.parse("aida67://share/test"))
        val resolved = pm.queryIntentActivities(deepLink, PackageManager.MATCH_DEFAULT_ONLY)
        assertTrue(
            "MainActivity must handle aida67:// deep links",
            resolved.any { it.activityInfo.name == MainActivity::class.java.name }
        )
    }
}
