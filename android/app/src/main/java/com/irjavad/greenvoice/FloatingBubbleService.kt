package com.irjavad.greenvoice

import android.Manifest
import android.animation.ValueAnimator
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.provider.Settings
import android.service.quicksettings.TileService
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.animation.DecelerateInterpolator
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs

class FloatingBubbleService : Service() {

    companion object {
        const val CHANNEL_ID = "green_voice_bubble_channel"
        const val NOTIF_ID = 4201
        const val ACTION_START = "com.irjavad.greenvoice.BUBBLE_START"
        const val ACTION_TOGGLE_REC = "com.irjavad.greenvoice.BUBBLE_TOGGLE"
        const val ACTION_CANCEL_REC = "com.irjavad.greenvoice.BUBBLE_CANCEL"
        const val ACTION_CYCLE_LANG = "com.irjavad.greenvoice.BUBBLE_CYCLE_LANG"
        const val ACTION_REFRESH_STYLE = "com.irjavad.greenvoice.BUBBLE_REFRESH_STYLE"
        const val ACTION_RESET_POS = "com.irjavad.greenvoice.BUBBLE_RESET_POS"
        const val ACTION_STOP = "com.irjavad.greenvoice.BUBBLE_STOP"

        @Volatile var isRunning: Boolean = false
        @Volatile var isRecording: Boolean = false
    }

    private enum class BubbleMode { IDLE, RECORDING, RESULT }

    private lateinit var wm: WindowManager
    private lateinit var tokens: GvTokens
    private val mainHandler = Handler(Looper.getMainLooper())

    private var rootOverlay: LinearLayout? = null
    private var layoutParams: WindowManager.LayoutParams? = null
    private var snapAnimator: ValueAnimator? = null

    // Mode sub-containers
    private var idlePill: LinearLayout? = null
    private var idleDot: View? = null
    private var idleLangBadge: TextView? = null
    private var idleMainTv: TextView? = null

    private var recCard: LinearLayout? = null
    private var recTimerTv: TextView? = null
    private var recLangTv: TextView? = null
    private var recVuMeter: NeoVuMeter? = null
    private var recPreviewTv: TextView? = null

    private var resCard: LinearLayout? = null
    private var resTextTv: TextView? = null

    private var mode: BubbleMode = BubbleMode.IDLE
    private var lastResultText: String = ""
    private var recStartMs: Long = 0L

    private val stopRecFlag = AtomicBoolean(false)
    private val cancelRecFlag = AtomicBoolean(false)
    private var recThread: Thread? = null

    private val autoDismissResult = Runnable {
        if (mode == BubbleMode.RESULT) {
            switchMode(BubbleMode.IDLE)
        }
    }

    private val timerTick = object : Runnable {
        override fun run() {
            if (isRecording && mode == BubbleMode.RECORDING) {
                val secs = ((System.currentTimeMillis() - recStartMs) / 1000L).coerceAtLeast(0L)
                val mm = secs / 60
                val ss = secs % 60
                recTimerTv?.text = String.format(Locale.US, "%02d:%02d", mm, ss)
                mainHandler.postDelayed(this, 450L)
            }
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        wm = getSystemService(WINDOW_SERVICE) as WindowManager
        tokens = ThemeSystem.current(this)
        createChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                cancelRecFlag.set(true)
                stopRecFlag.set(true)
                stopSelf()
                return START_NOT_STICKY
            }
            ACTION_TOGGLE_REC -> {
                if (isRecording) stopRecordingInternal(cancelled = false) else startRecordingInternal()
                return START_STICKY
            }
            ACTION_CANCEL_REC -> {
                if (isRecording) stopRecordingInternal(cancelled = true)
                return START_STICKY
            }
            ACTION_CYCLE_LANG -> {
                cycleLanguage()
                return START_STICKY
            }
            ACTION_REFRESH_STYLE -> {
                tokens = ThemeSystem.current(this)
                if (rootOverlay != null) {
                    rebuildOverlayPreservingState()
                }
                updateNotif()
                return START_STICKY
            }
            ACTION_RESET_POS -> {
                getSharedPreferences("gv_prefs", MODE_PRIVATE)
                    .edit()
                    .remove("bubble_x")
                    .remove("bubble_y")
                    .apply()
                layoutParams?.let { p ->
                    p.x = dp(12)
                    p.y = dp(180)
                    rootOverlay?.let { v ->
                        try { wm.updateViewLayout(v, p) } catch (_: Throwable) {}
                    }
                }
                return START_STICKY
            }
        }

        if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            Toast.makeText(this, "ابتدا دسترسی میکروفون را به Green Voice بدهید", Toast.LENGTH_SHORT).show()
            stopSelf()
            return START_NOT_STICKY
        }

        tokens = ThemeSystem.current(this)
        val notif = buildNotification()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
        } else {
            startForeground(NOTIF_ID, notif)
        }
        isRunning = true
        notifyTileChanged()

        if (Settings.canDrawOverlays(this) && rootOverlay == null) {
            createOverlayWindow()
        }
        return START_STICKY
    }

    override fun onDestroy() {
        mainHandler.removeCallbacksAndMessages(null)
        snapAnimator?.cancel()
        cancelRecFlag.set(true)
        stopRecFlag.set(true)
        removeOverlayWindow()
        isRunning = false
        isRecording = false
        notifyTileChanged()
        super.onDestroy()
    }

    private fun notifyTileChanged() {
        try {
            TileService.requestListeningState(this, ComponentName(this, GreenVoiceTileService::class.java))
        } catch (_: Throwable) {}
    }

    private fun dp(v: Int): Int = ThemeSystem.dp(this, v)

    private fun currentLang(): String =
        getSharedPreferences("gv_prefs", MODE_PRIVATE).getString("bubble_lang", "fa") ?: "fa"

    private fun langShortLabel(lang: String): String = when (lang) {
        "en-fa" -> "دوزبانه"
        "en" -> "EN"
        else -> "فارسی"
    }

    private fun cycleLanguage() {
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val next = when (currentLang()) {
            "fa" -> "en-fa"
            "en-fa" -> "en"
            else -> "fa"
        }
        prefs.edit().putString("bubble_lang", next).apply()
        idleLangBadge?.text = langShortLabel(next)
        recLangTv?.text = langShortLabel(next)
        updateNotif()
        buzz(20)
        Toast.makeText(this, "زبان دکمه شناور: ${langShortLabel(next)}", Toast.LENGTH_SHORT).show()
    }

    // =========================================================================
    // Notification (Toggle Record + Cycle Lang + Close)
    // =========================================================================
    private fun createChannel() {
        val nm = getSystemService(NotificationManager::class.java)
        val ch = NotificationChannel(
            CHANNEL_ID,
            "Green Voice Floating Dictation",
            NotificationManager.IMPORTANCE_LOW
        )
        nm.createNotificationChannel(ch)
    }

    private fun buildNotification(): Notification {
        val openPi = PendingIntent.getActivity(
            this, 0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val togglePi = PendingIntent.getService(
            this, 1,
            Intent(this, FloatingBubbleService::class.java).apply { action = ACTION_TOGGLE_REC },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val langPi = PendingIntent.getService(
            this, 2,
            Intent(this, FloatingBubbleService::class.java).apply { action = ACTION_CYCLE_LANG },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val stopPi = PendingIntent.getService(
            this, 3,
            Intent(this, FloatingBubbleService::class.java).apply { action = ACTION_STOP },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        val langName = langShortLabel(currentLang())
        val title = if (isRecording) "● در حال ضبط ($langName)..." else "Green Voice آماده ($langName)"
        val body = if (isRecording) {
            "برای اتمام و کپی خودکار متن ضربه بزنید"
        } else {
            "دکمه شناور ۱۰۰٪ آفلاین فعال است"
        }
        val toggleLbl = if (isRecording) "اتمام و کپی" else "شروع ضبط"

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_logo)
            .setContentTitle(title)
            .setContentText(body)
            .setOngoing(true)
            .setContentIntent(openPi)
            .addAction(0, toggleLbl, togglePi)
            .addAction(0, "زبان: $langName", langPi)
            .addAction(0, "بستن", stopPi)
            .build()
    }

    private fun updateNotif() {
        val nm = getSystemService(NotificationManager::class.java)
        nm.notify(NOTIF_ID, buildNotification())
    }

    // =========================================================================
    // Overlay Construction & Drag / Smooth Edge Snap
    // =========================================================================
    private fun removeOverlayWindow() {
        rootOverlay?.let {
            try { wm.removeView(it) } catch (_: Throwable) {}
        }
        rootOverlay = null
    }

    private fun rebuildOverlayPreservingState() {
        val prevMode = mode
        val prevPreview = recPreviewTv?.text?.toString().orEmpty()
        val prevResult = lastResultText
        removeOverlayWindow()
        if (Settings.canDrawOverlays(this)) {
            createOverlayWindow()
            switchMode(prevMode)
            if (prevPreview.isNotEmpty()) recPreviewTv?.text = prevPreview
            if (prevResult.isNotEmpty()) resTextTv?.text = prevResult
        }
    }

    private fun createOverlayWindow() {
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val dm = resources.displayMetrics
        val savedX = prefs.getInt("bubble_x", dp(12)).coerceIn(dp(6), (dm.widthPixels - dp(120)).coerceAtLeast(dp(6)))
        val savedY = prefs.getInt("bubble_y", dp(180)).coerceIn(dp(40), (dm.heightPixels - dp(140)).coerceAtLeast(dp(40)))

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
        }

        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = savedX
            y = savedY
        }
        layoutParams = params

        idlePill = buildIdlePill(params, root)
        recCard = buildRecordingCard(params, root)
        resCard = buildResultCard(params, root)

        root.addView(idlePill)
        root.addView(recCard)
        root.addView(resCard)

        rootOverlay = root
        wm.addView(root, params)
        switchMode(if (isRecording) BubbleMode.RECORDING else BubbleMode.IDLE)
    }

    private fun attachDragBehavior(
        handle: View,
        params: WindowManager.LayoutParams,
        root: View,
        snapToEdge: Boolean,
        onTap: (() -> Unit)? = null
    ) {
        var startX = 0
        var startY = 0
        var touchX = 0f
        var touchY = 0f
        var moved = false

        handle.setOnTouchListener { _, ev ->
            when (ev.action) {
                MotionEvent.ACTION_DOWN -> {
                    snapAnimator?.cancel()
                    startX = params.x
                    startY = params.y
                    touchX = ev.rawX
                    touchY = ev.rawY
                    moved = false
                    true
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = (ev.rawX - touchX).toInt()
                    val dy = (ev.rawY - touchY).toInt()
                    if (abs(dx) > dp(6) || abs(dy) > dp(6)) moved = true
                    if (moved) {
                        val dm = resources.displayMetrics
                        val maxX = (dm.widthPixels - root.width - dp(6)).coerceAtLeast(dp(6))
                        val maxY = (dm.heightPixels - root.height - dp(24)).coerceAtLeast(dp(24))
                        params.x = (startX + dx).coerceIn(dp(6), maxX)
                        params.y = (startY + dy).coerceIn(dp(24), maxY)
                        try { wm.updateViewLayout(root, params) } catch (_: Throwable) {}
                    }
                    true
                }
                MotionEvent.ACTION_UP -> {
                    if (!moved) {
                        onTap?.invoke()
                    } else if (snapToEdge) {
                        snapOverlayToNearestEdge(params, root)
                    } else {
                        saveBubblePosition(params.x, params.y)
                    }
                    true
                }
                else -> false
            }
        }
    }

    private fun snapOverlayToNearestEdge(params: WindowManager.LayoutParams, root: View) {
        val dm = resources.displayMetrics
        val w = root.width.coerceAtLeast(dp(110))
        val margin = dp(10)
        val center = params.x + w / 2
        val targetX = if (center < dm.widthPixels / 2) margin else (dm.widthPixels - w - margin).coerceAtLeast(margin)

        snapAnimator?.cancel()
        snapAnimator = ValueAnimator.ofInt(params.x, targetX).apply {
            duration = 210L
            interpolator = DecelerateInterpolator()
            addUpdateListener { anim ->
                params.x = anim.animatedValue as Int
                try { wm.updateViewLayout(root, params) } catch (_: Throwable) {}
            }
            start()
        }
        saveBubblePosition(targetX, params.y)
    }

    private fun saveBubblePosition(x: Int, y: Int) {
        getSharedPreferences("gv_prefs", MODE_PRIVATE)
            .edit()
            .putInt("bubble_x", x)
            .putInt("bubble_y", y)
            .apply()
    }

    private fun makeSmallNeoBtn(label: String, bg: Int, fg: Int, onClick: () -> Unit): Button {
        return Button(this).apply {
            text = label
            isAllCaps = false
            setTextColor(fg)
            textSize = 11.5f
            typeface = ThemeSystem.fontBold(this@FloatingBubbleService)
            background = ThemeSystem.hardShadowBox(this@FloatingBubbleService, bg, tokens.border, tokens.shadow, 8, 2, 2)
            minHeight = 0
            minimumHeight = 0
            minWidth = 0
            minimumWidth = 0
            setPadding(dp(10), dp(6), dp(10), dp(6))
            setOnClickListener { onClick() }
        }
    }

    // -------------------------------------------------------------------------
    // MODE 1: Compact Draggable Idle Pill (Tap to record, tap lang chip to switch)
    // -------------------------------------------------------------------------
    private fun buildIdlePill(params: WindowManager.LayoutParams, root: View): LinearLayout {
        val pill = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = ThemeSystem.hardShadowBox(
                this@FloatingBubbleService, tokens.primary, tokens.border, tokens.shadow,
                radiusDp = 24, borderDp = 3, shadowDp = 3
            )
            setPadding(dp(10), dp(7), dp(10), dp(10))
        }

        val dot = View(this).apply {
            layoutParams = LinearLayout.LayoutParams(dp(11), dp(11)).apply { marginEnd = dp(7) }
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(tokens.accent)
                setStroke(dp(2), tokens.border)
            }
        }
        idleDot = dot

        val mainTv = TextView(this).apply {
            text = "🎙 ضبط"
            setTextColor(tokens.primaryInk)
            textSize = 12.5f
            typeface = ThemeSystem.fontExtraBold(this@FloatingBubbleService)
            setPadding(0, 0, dp(7), 0)
        }
        idleMainTv = mainTv

        val langChip = TextView(this).apply {
            text = langShortLabel(currentLang())
            setTextColor(tokens.accentInk)
            textSize = 10.5f
            typeface = ThemeSystem.fontBold(this@FloatingBubbleService)
            background = ThemeSystem.flatBox(this@FloatingBubbleService, tokens.accent, tokens.border, 10, 2)
            setPadding(dp(7), dp(2), dp(7), dp(2))
            setOnClickListener { cycleLanguage() }
        }
        idleLangBadge = langChip

        pill.addView(dot)
        pill.addView(mainTv)
        pill.addView(langChip)

        attachDragBehavior(pill, params, root, snapToEdge = true) {
            startRecordingInternal()
        }
        return pill
    }

    // -------------------------------------------------------------------------
    // MODE 2: Expanded Live Recording Card (Timer + NeoVuMeter + Live Preview + Done/Cancel)
    // -------------------------------------------------------------------------
    private fun buildRecordingCard(params: WindowManager.LayoutParams, root: View): LinearLayout {
        val cardW = (resources.displayMetrics.widthPixels - dp(32)).coerceIn(dp(250), dp(310))
        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = ThemeSystem.hardShadowBox(
                this@FloatingBubbleService, tokens.card, tokens.border, tokens.shadow,
                radiusDp = 14, borderDp = 3, shadowDp = 4
            )
            setPadding(dp(12), dp(10), dp(12), dp(14))
            layoutParams = LinearLayout.LayoutParams(cardW, ViewGroup.LayoutParams.WRAP_CONTENT)
            visibility = View.GONE
        }

        // Top drag handle bar: Red dot + Timer + Lang badge
        val topRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(6))
        }
        val recDot = View(this).apply {
            layoutParams = LinearLayout.LayoutParams(dp(11), dp(11)).apply { marginEnd = dp(7) }
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(Color.parseColor("#EF4444"))
                setStroke(dp(2), tokens.border)
            }
        }
        val titleTv = TextView(this).apply {
            text = "در حال شنود آفلاین..."
            setTextColor(tokens.text)
            textSize = 12.5f
            typeface = ThemeSystem.fontExtraBold(this@FloatingBubbleService)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val timerTv = TextView(this).apply {
            text = "00:00"
            setTextColor(tokens.text)
            textSize = 12f
            typeface = ThemeSystem.fontBold(this@FloatingBubbleService)
            setPadding(dp(6), 0, dp(6), 0)
        }
        recTimerTv = timerTv

        val langTv = TextView(this).apply {
            text = langShortLabel(currentLang())
            setTextColor(tokens.accentInk)
            textSize = 10.5f
            typeface = ThemeSystem.fontBold(this@FloatingBubbleService)
            background = ThemeSystem.flatBox(this@FloatingBubbleService, tokens.accent, tokens.border, 7, 2)
            setPadding(dp(7), dp(2), dp(7), dp(2))
        }
        recLangTv = langTv

        topRow.addView(recDot)
        topRow.addView(titleTv)
        topRow.addView(timerTv)
        topRow.addView(langTv)
        attachDragBehavior(topRow, params, root, snapToEdge = false)
        card.addView(topRow)

        // Live 12-bar VU equalizer
        val vu = NeoVuMeter(this, tokens).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(26)).apply {
                bottomMargin = dp(7)
            }
        }
        recVuMeter = vu
        card.addView(vu)

        // Live speech preview box
        val preview = TextView(this).apply {
            text = "صحبت کنید تا متن لحظه‌ای اینجا نمایش داده شود..."
            setTextColor(tokens.text)
            textSize = 12.5f
            typeface = ThemeSystem.fontRegular(this@FloatingBubbleService)
            maxLines = 3
            ellipsize = TextUtils.TruncateAt.START
            background = ThemeSystem.flatBox(this@FloatingBubbleService, tokens.cardAlt, tokens.border, 9, 2)
            setPadding(dp(9), dp(7), dp(9), dp(7))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(9)
            }
        }
        recPreviewTv = preview
        card.addView(preview)

        // Bottom actions: Done & Copy + Cancel
        val actRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        actRow.addView(makeSmallNeoBtn("✓ اتمام و کپی", tokens.primary, tokens.primaryInk) {
            stopRecordingInternal(cancelled = false)
        }.apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1.3f).apply { marginEnd = dp(6) }
        })
        actRow.addView(makeSmallNeoBtn("✕ لغو", tokens.danger, Color.parseColor("#111827")) {
            stopRecordingInternal(cancelled = true)
        }.apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.8f)
        })
        card.addView(actRow)

        return card
    }

    // -------------------------------------------------------------------------
    // MODE 3: Result Preview Card (Auto-copied + Copy Again + Share + New + Close)
    // -------------------------------------------------------------------------
    private fun buildResultCard(params: WindowManager.LayoutParams, root: View): LinearLayout {
        val cardW = (resources.displayMetrics.widthPixels - dp(32)).coerceIn(dp(260), dp(320))
        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = ThemeSystem.hardShadowBox(
                this@FloatingBubbleService, tokens.card, tokens.border, tokens.shadow,
                radiusDp = 14, borderDp = 3, shadowDp = 4
            )
            setPadding(dp(12), dp(10), dp(12), dp(14))
            layoutParams = LinearLayout.LayoutParams(cardW, ViewGroup.LayoutParams.WRAP_CONTENT)
            visibility = View.GONE
        }

        val topRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(6))
        }
        val badge = TextView(this).apply {
            text = "✓ کپی شد — در چت Paste کنید"
            setTextColor(tokens.primaryInk)
            textSize = 11.5f
            typeface = ThemeSystem.fontBold(this@FloatingBubbleService)
            background = ThemeSystem.flatBox(this@FloatingBubbleService, tokens.primary, tokens.border, 7, 2)
            setPadding(dp(8), dp(3), dp(8), dp(3))
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) }
        }
        val closeBtn = makeSmallNeoBtn("✕", tokens.inputBg, tokens.text) {
            switchMode(BubbleMode.IDLE)
        }
        topRow.addView(badge)
        topRow.addView(closeBtn)
        attachDragBehavior(topRow, params, root, snapToEdge = false)
        card.addView(topRow)

        val txtTv = TextView(this).apply {
            setTextColor(tokens.text)
            textSize = 13f
            typeface = ThemeSystem.fontRegular(this@FloatingBubbleService)
            maxLines = 4
            ellipsize = TextUtils.TruncateAt.END
            background = ThemeSystem.flatBox(this@FloatingBubbleService, tokens.cardAlt, tokens.border, 9, 2)
            setPadding(dp(9), dp(8), dp(9), dp(8))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(9)
            }
            setOnClickListener { resetResultAutoDismiss() }
        }
        resTextTv = txtTv
        card.addView(txtTv)

        val btnRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        btnRow.addView(makeSmallNeoBtn("کپی مجدد", tokens.accent, tokens.accentInk) {
            copyToClipboard(lastResultText)
            resetResultAutoDismiss()
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(5) } })

        btnRow.addView(makeSmallNeoBtn("اشتراک", tokens.info, Color.parseColor("#0F172A")) {
            shareResult(lastResultText)
            switchMode(BubbleMode.IDLE)
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.9f).apply { marginEnd = dp(5) } })

        btnRow.addView(makeSmallNeoBtn("🎙 جدید", tokens.primary, tokens.primaryInk) {
            startRecordingInternal()
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.9f) })

        card.addView(btnRow)
        return card
    }

    private fun switchMode(newMode: BubbleMode) {
        mainHandler.removeCallbacks(autoDismissResult)
        mode = newMode
        idlePill?.visibility = if (newMode == BubbleMode.IDLE) View.VISIBLE else View.GONE
        recCard?.visibility = if (newMode == BubbleMode.RECORDING) View.VISIBLE else View.GONE
        resCard?.visibility = if (newMode == BubbleMode.RESULT) View.VISIBLE else View.GONE

        if (newMode == BubbleMode.IDLE) {
            idleLangBadge?.text = langShortLabel(currentLang())
        } else if (newMode == BubbleMode.RECORDING) {
            recLangTv?.text = langShortLabel(currentLang())
        } else if (newMode == BubbleMode.RESULT) {
            resTextTv?.text = lastResultText
            resetResultAutoDismiss()
        }

        // Clamp card within screen width when expanding so it never clips off the right edge
        val p = layoutParams
        val r = rootOverlay
        if (p != null && r != null) {
            r.post {
                val dm = resources.displayMetrics
                val maxX = (dm.widthPixels - r.width - dp(8)).coerceAtLeast(dp(8))
                val maxY = (dm.heightPixels - r.height - dp(24)).coerceAtLeast(dp(24))
                val clampedX = p.x.coerceIn(dp(8), maxX)
                val clampedY = p.y.coerceIn(dp(24), maxY)
                if (clampedX != p.x || clampedY != p.y) {
                    p.x = clampedX
                    p.y = clampedY
                    try { wm.updateViewLayout(r, p) } catch (_: Throwable) {}
                }
            }
        }
        updateNotif()
    }

    private fun resetResultAutoDismiss() {
        mainHandler.removeCallbacks(autoDismissResult)
        mainHandler.postDelayed(autoDismissResult, 10_000L)
    }

    // =========================================================================
    // Offline Recording Engine for Floating Bubble
    // =========================================================================
    private fun buzz(ms: Long) {
        try {
            val vib = getSystemService(Context.VIBRATOR_SERVICE) as Vibrator
            vib.vibrate(VibrationEffect.createOneShot(ms, VibrationEffect.DEFAULT_AMPLITUDE))
        } catch (_: Throwable) {}
    }

    private fun startRecordingInternal() {
        if (isRecording) return
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            mainHandler.post { Toast.makeText(this, "دسترسی میکروفون داده نشده", Toast.LENGTH_SHORT).show() }
            return
        }

        isRecording = true
        stopRecFlag.set(false)
        cancelRecFlag.set(false)
        recStartMs = System.currentTimeMillis()
        buzz(35)

        mainHandler.post {
            recTimerTv?.text = "00:00"
            recPreviewTv?.text = "در حال آماده‌سازی مدل آفلاین..."
            switchMode(BubbleMode.RECORDING)
            mainHandler.removeCallbacks(timerTick)
            mainHandler.post(timerTick)
        }

        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val lang = currentLang()
        val beam = if (prefs.getBoolean("bubble_fast", false)) 1 else 4
        val hotwords = prefs.getString("hotwords", "") ?: ""

        recThread = Thread {
            try {
                val dir = ModelManager.ensureUnpacked(this)
                NativeEngine.nativeInit(dir.absolutePath)
                VoiceprintStore.ensureInit(this)
                val bubbleVp = prefs.getString("bubble_vp_id", "") ?: ""
                val vpTh = prefs.getFloat("vp_threshold", 0.48f)
                NativeEngine.nativeSetSpeakerOptions(10, bubbleVp, vpTh)
                val err = NativeEngine.nativeLiveStart(lang, beam, false, false, 0.50f, hotwords)
                if (err.isNotEmpty()) {
                    mainHandler.post {
                        Toast.makeText(this, err, Toast.LENGTH_LONG).show()
                        isRecording = false
                        switchMode(BubbleMode.IDLE)
                    }
                    return@Thread
                }

                val minBuf = AudioRecord.getMinBufferSize(
                    16000, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT
                ).coerceAtLeast(3200)

                val rec = AudioRecord(
                    MediaRecorder.AudioSource.MIC, 16000,
                    AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, minBuf * 2
                )

                val full = StringBuilder()
                val shortBuf = ShortArray(2048)
                rec.startRecording()
                mainHandler.post { recPreviewTv?.text = "صحبت کنید..." }

                while (!stopRecFlag.get()) {
                    val n = rec.read(shortBuf, 0, shortBuf.size)
                    if (n > 0) {
                        var peak = 0f
                        val floats = FloatArray(n) { i ->
                            val v = shortBuf[i] / 32768f
                            val a = abs(v)
                            if (a > peak) peak = a
                            v
                        }
                        val lvl = (peak * 220f).toInt().coerceIn(0, 100)
                        val res = JSONObject(NativeEngine.nativeLivePush(floats))
                        val c = res.optString("commit", "").trim()
                        val p = res.optString("partial", "").trim()
                        if (c.isNotEmpty()) {
                            if (full.isNotEmpty()) full.append(' ')
                            full.append(c)
                        }
                        val displayPreview = buildString {
                            if (full.isNotEmpty()) append(full)
                            if (p.isNotEmpty()) {
                                if (isNotEmpty()) append(' ')
                                append(p)
                            }
                        }
                        mainHandler.post {
                            recVuMeter?.updateLevel(lvl, true)
                            if (displayPreview.isNotEmpty()) {
                                recPreviewTv?.text = displayPreview
                            }
                        }
                    }
                }

                rec.stop()
                rec.release()
                val fin = JSONObject(NativeEngine.nativeLiveFinish())

                if (cancelRecFlag.get()) {
                    mainHandler.post {
                        recVuMeter?.updateLevel(0, false)
                        isRecording = false
                        switchMode(BubbleMode.IDLE)
                        Toast.makeText(this, "ضبط لغو شد", Toast.LENGTH_SHORT).show()
                    }
                    return@Thread
                }

                val fc = fin.optString("commit", "").trim()
                if (fc.isNotEmpty()) {
                    if (full.isNotEmpty()) full.append(' ')
                    full.append(fc)
                }

                val finalText = full.toString().trim()
                mainHandler.post {
                    recVuMeter?.updateLevel(0, false)
                    isRecording = false
                    if (finalText.isNotEmpty()) {
                        lastResultText = finalText
                        copyToClipboard(finalText, silent = true)
                        appendToHistory(finalText, lang)
                        if (rootOverlay != null) {
                            switchMode(BubbleMode.RESULT)
                        } else {
                            val prev = if (finalText.length > 60) finalText.take(60) + "..." else finalText
                            Toast.makeText(this, "کپی شد (Paste کنید): $prev", Toast.LENGTH_LONG).show()
                            updateNotif()
                        }
                    } else {
                        switchMode(BubbleMode.IDLE)
                        Toast.makeText(this, "گفتاری تشخیص داده نشد", Toast.LENGTH_SHORT).show()
                    }
                }
            } catch (t: Throwable) {
                mainHandler.post {
                    recVuMeter?.updateLevel(0, false)
                    isRecording = false
                    switchMode(BubbleMode.IDLE)
                    Toast.makeText(this, "خطا: ${t.message}", Toast.LENGTH_LONG).show()
                }
            } finally {
                mainHandler.removeCallbacks(timerTick)
                buzz(25)
            }
        }
        recThread?.start()
    }

    private fun stopRecordingInternal(cancelled: Boolean) {
        if (cancelled) cancelRecFlag.set(true)
        stopRecFlag.set(true)
        mainHandler.post {
            recPreviewTv?.text = if (cancelled) "در حال لغو..." else "در حال نهایی‌سازی و کپی..."
        }
    }

    private fun appendToHistory(text: String, lang: String) {
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val clock = SimpleDateFormat("HH:mm", Locale.US).format(Date())
        val entry = "[$clock · ${langShortLabel(lang)}] $text"
        val prev = prefs.getString("bubble_history", "").orEmpty()
        val combined = if (prev.isBlank()) entry else "$entry\n---\n$prev"
        prefs.edit()
            .putString("bubble_history", combined.take(6000))
            .putString("bubble_last_text", text)
            .apply()
    }

    private fun copyToClipboard(text: String, silent: Boolean = false) {
        if (text.isBlank()) return
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("Green Voice", text))
        if (!silent) {
            Toast.makeText(this, "دوباره در کلیپ‌بورد کپی شد", Toast.LENGTH_SHORT).show()
        }
    }

    private fun shareResult(text: String) {
        if (text.isBlank()) return
        val send = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_TEXT, text)
        }
        val chooser = Intent.createChooser(send, "اشتراک‌گذاری متن Green Voice").apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        startActivity(chooser)
    }
}