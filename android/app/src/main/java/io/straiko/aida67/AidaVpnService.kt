package io.straiko.aida67

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.content.pm.PackageManager
import android.net.ProxyInfo
import android.net.VpnService
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.core.app.NotificationCompat
import org.json.JSONArray
import org.json.JSONObject

/**
 * Foreground Android `VpnService` that creates a TUN interface, excludes AIDA67 itself plus
 * all bypassed Russian/user apps (Gosuslugi, banks, etc.), and passes the TUN fd into Rust.
 */
class AidaVpnService : VpnService() {

    private var vpnInterface: ParcelFileDescriptor? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                stopTunnel()
                return START_NOT_STICKY
            }
            ACTION_START, null -> {
                val profileId = intent?.getStringExtra(EXTRA_PROFILE_ID).orEmpty()
                startTunnel(profileId)
                return START_STICKY
            }
            else -> return START_NOT_STICKY
        }
    }

    private fun startTunnel(profileId: String) {
        NativeBridge.nativeInit(filesDir.absolutePath)
        createNotificationChannel()
        startForeground(NOTIFICATION_ID, buildNotification("Подключение…"))

        val stateJson = JSONObject(NativeBridge.nativeGetState())
        val data = stateJson.optJSONObject("data")
        val bypass = data?.optJSONObject("bypass_config")
        val httpPort = data?.optInt("local_http_port", 10809) ?: 10809
        val excludedSet = mutableSetOf<String>()
        val excludedArr: JSONArray? = bypass?.optJSONArray("excluded_apps")
        if (excludedArr != null) {
            for (i in 0 until excludedArr.length()) {
                val pkg = excludedArr.optString(i)
                if (pkg.isNotBlank()) excludedSet.add(pkg)
            }
        }

        val builder = Builder()
            .setSession("AIDA67 VPN")
            .setMtu(1400)
            .addAddress("10.67.0.2", 30)
            .addRoute("0.0.0.0", 0)
            .addDnsServer("1.1.1.1")

        // Always exclude AIDA67 itself so outbound proxy sockets never loop back into the tunnel.
        runCatching { builder.addDisallowedApplication(packageName) }

        // Exclude Gosuslugi, Russian banks, and every app the user toggled "Без VPN".
        for (pkg in excludedSet) {
            if (isInstalled(pkg)) {
                runCatching { builder.addDisallowedApplication(pkg) }
            }
        }

        // Route app HTTP/HTTPS traffic through our local pure-Rust proxy on Android 10+.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            builder.setHttpProxy(ProxyInfo.buildDirectProxy("127.0.0.1", httpPort))
        }

        val pfd = builder.establish()
        if (pfd == null) {
            updateNotification("Ошибка создания TUN-интерфейса")
            stopSelf()
            return
        }

        vpnInterface?.close()
        vpnInterface = pfd
        isRunning = true

        val resJson = JSONObject(NativeBridge.nativeStartVpn(pfd.fd, profileId))
        if (resJson.optBoolean("ok", false)) {
            val info = resJson.optJSONObject("data")
            val backend = info?.optString("backend", "pure-rust") ?: "pure-rust"
            updateNotification("Подключено ($backend) • Обход РФ: ${excludedSet.size}")
        } else {
            val err = resJson.optString("error", "Не удалось запустить движок")
            updateNotification(err)
            stopTunnel()
        }
    }

    private fun stopTunnel() {
        isRunning = false
        runCatching { NativeBridge.nativeStopVpn() }
        runCatching { vpnInterface?.close() }
        vpnInterface = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun isInstalled(pkg: String): Boolean = try {
        packageManager.getApplicationInfo(pkg, 0)
        true
    } catch (_: PackageManager.NameNotFoundException) {
        false
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val manager = getSystemService(NotificationManager::class.java)
            val channel = NotificationChannel(
                CHANNEL_ID,
                getString(R.string.vpn_channel_name),
                NotificationManager.IMPORTANCE_LOW
            )
            manager.createNotificationChannel(channel)
        }
    }

    private fun buildNotification(text: String): Notification {
        val openIntent = Intent(this, MainActivity::class.java)
        val openPending = PendingIntent.getActivity(
            this,
            0,
            openIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val stopIntent = Intent(this, AidaVpnService::class.java).apply { action = ACTION_STOP }
        val stopPending = PendingIntent.getService(
            this,
            1,
            stopIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentTitle("AIDA67 VPN")
            .setContentText(text)
            .setContentIntent(openPending)
            .setOngoing(true)
            .addAction(0, "Отключить", stopPending)
            .build()
    }

    private fun updateNotification(text: String) {
        val manager = getSystemService(NotificationManager::class.java)
        manager.notify(NOTIFICATION_ID, buildNotification(text))
    }

    override fun onDestroy() {
        isRunning = false
        runCatching { NativeBridge.nativeStopVpn() }
        runCatching { vpnInterface?.close() }
        vpnInterface = null
        super.onDestroy()
    }

    companion object {
        const val ACTION_START = "io.straiko.aida67.START"
        const val ACTION_STOP = "io.straiko.aida67.STOP"
        const val EXTRA_PROFILE_ID = "profile_id"
        private const val CHANNEL_ID = "aida67_vpn_channel"
        private const val NOTIFICATION_ID = 67

        @Volatile
        var isRunning: Boolean = false
    }
}
