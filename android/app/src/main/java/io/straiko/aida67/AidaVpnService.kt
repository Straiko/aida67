package io.straiko.aida67

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.VpnService
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.core.app.NotificationCompat
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.Executors

/**
 * Foreground Android `VpnService` (Android 8–15 safe) that establishes a TUN interface,
 * excludes AIDA67 itself plus bypassed Russian/user apps, and launches `sing-box` + `hev-socks5-tunnel`
 * on a dedicated worker thread so the UI never freezes.
 */
class AidaVpnService : VpnService() {

    private var vpnInterface: ParcelFileDescriptor? = null
    private val worker = Executors.newSingleThreadExecutor()

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                isConnecting = false
                worker.execute { stopTunnel() }
                return START_NOT_STICKY
            }
            ACTION_START, null -> {
                val profileId = intent?.getStringExtra(EXTRA_PROFILE_ID).orEmpty()
                isConnecting = true
                lastError = null
                createNotificationChannel()
                promoteToForeground(buildNotification("Подключение…"))
                worker.execute { startTunnel(profileId) }
                return START_STICKY
            }
            else -> return START_NOT_STICKY
        }
    }

    private fun promoteToForeground(notification: Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
    }

    private fun startTunnel(profileId: String) {
        try {
            NativeBridge.nativeInit(filesDir.absolutePath, applicationInfo.nativeLibraryDir)

            val stateJson = JSONObject(NativeBridge.nativeGetState())
            val data = stateJson.optJSONObject("data")
            val bypass = data?.optJSONObject("bypass_config")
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

            // Exclude AIDA67 (and its child libsingbox.so sockets) so outbound traffic exits directly.
            runCatching { builder.addDisallowedApplication(packageName) }

            // Exclude Gosuslugi, Russian banks, and user-toggled apps at the Android OS kernel level.
            for (pkg in excludedSet) {
                if (isInstalled(pkg)) {
                    runCatching { builder.addDisallowedApplication(pkg) }
                }
            }

            val pfd = builder.establish()
            if (pfd == null) {
                lastError = "Android не выдал TUN-интерфейс (проверьте разрешение VPN)"
                isConnecting = false
                isRunning = false
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
                return
            }

            val oldPfd = vpnInterface
            vpnInterface = pfd

            val resJson = JSONObject(NativeBridge.nativeStartVpn(pfd.fd, profileId))
            runCatching { oldPfd?.close() }

            if (resJson.optBoolean("ok", false)) {
                val info = resJson.optJSONObject("data")
                val backend = info?.optString("backend", "sing-box") ?: "sing-box"
                isRunning = true
                isConnecting = false
                updateNotification("Подключено ($backend) · Обход РФ активен")
            } else {
                val err = resJson.optString("error", "Не удалось запустить движок VPN")
                lastError = err
                isConnecting = false
                stopTunnel()
            }
        } catch (t: Throwable) {
            lastError = t.message ?: "Ошибка запуска VPN"
            isConnecting = false
            stopTunnel()
        }
    }

    private fun stopTunnel() {
        isConnecting = false
        isRunning = false
        runCatching { NativeBridge.nativeStopVpn() }
        runCatching { vpnInterface?.close() }
        vpnInterface = null
        runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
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
        isConnecting = false
        isRunning = false
        worker.execute {
            runCatching { NativeBridge.nativeStopVpn() }
            runCatching { vpnInterface?.close() }
            vpnInterface = null
        }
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

        @Volatile
        var isConnecting: Boolean = false

        @Volatile
        private var lastError: String? = null

        fun consumeLastError(): String? {
            val e = lastError
            lastError = null
            return e
        }
    }
}
