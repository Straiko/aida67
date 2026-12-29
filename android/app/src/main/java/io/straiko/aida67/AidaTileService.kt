package io.straiko.aida67

import android.content.Intent
import android.net.VpnService
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

/**
 * Quick Settings tile allowing one-tap toggle of AIDA67 from the Android shade.
 */
class AidaTileService : TileService() {

    override fun onStartListening() {
        super.onStartListening()
        refreshTile()
    }

    override fun onClick() {
        super.onClick()
        if (AidaVpnService.isRunning) {
            val stop = Intent(this, AidaVpnService::class.java).apply {
                action = AidaVpnService.ACTION_STOP
            }
            startService(stop)
        } else {
            val prepared = VpnService.prepare(this)
            if (prepared != null) {
                val open = Intent(this, MainActivity::class.java).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
                startActivityAndCollapse(open)
            } else {
                val start = Intent(this, AidaVpnService::class.java).apply {
                    action = AidaVpnService.ACTION_START
                }
                startForegroundService(start)
            }
        }
        refreshTile()
    }

    private fun refreshTile() {
        val tile = qsTile ?: return
        tile.state = if (AidaVpnService.isRunning) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        tile.label = if (AidaVpnService.isRunning) "AIDA67 ON" else "AIDA67"
        tile.updateTile()
    }
}
