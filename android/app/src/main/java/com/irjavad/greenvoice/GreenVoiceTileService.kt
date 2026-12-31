package com.irjavad.greenvoice

import android.content.Intent
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import androidx.core.content.ContextCompat

class GreenVoiceTileService : TileService() {
    override fun onStartListening() {
        super.onStartListening()
        qsTile?.apply {
            state = if (FloatingBubbleService.isRunning) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
            updateTile()
        }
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
        qsTile?.apply {
            state = if (FloatingBubbleService.isRunning) Tile.STATE_INACTIVE else Tile.STATE_ACTIVE
            updateTile()
        }
    }
}