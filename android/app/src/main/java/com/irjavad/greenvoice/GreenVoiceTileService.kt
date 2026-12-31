package com.irjavad.greenvoice

import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import androidx.core.content.ContextCompat

class GreenVoiceTileService : TileService() {
    override fun onStartListening() {
        super.onStartListening()
        syncTile()
    }

    override fun onClick() {
        super.onClick()
        val intent = Intent(this, FloatingBubbleService::class.java).apply {
            action = if (FloatingBubbleService.isRunning) {
                FloatingBubbleService.ACTION_STOP
            } else {
                FloatingBubbleService.ACTION_START
            }
        }
        if (FloatingBubbleService.isRunning) {
            startService(intent)
        } else {
            ContextCompat.startForegroundService(this, intent)
        }
        syncTile(!FloatingBubbleService.isRunning)
    }

    private fun syncTile(forceActive: Boolean? = null) {
        val active = forceActive ?: FloatingBubbleService.isRunning
        qsTile?.apply {
            state = if (active) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                subtitle = if (active) "شناور فعال" else "خاموش"
            }
            updateTile()
        }
    }
}