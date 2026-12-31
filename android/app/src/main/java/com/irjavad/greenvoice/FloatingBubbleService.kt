package com.irjavad.greenvoice

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.Typeface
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
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import org.json.JSONObject
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs

class FloatingBubbleService : Service() {

    companion object {
        const val CHANNEL_ID = "green_voice_bubble_channel"
        const val NOTIF_ID = 4201
        const val ACTION_START = "com.irjavad.greenvoice.BUBBLE_START"
        const val ACTION_TOGGLE_REC = "com.irjavad.greenvoice.BUBBLE_TOGGLE"
        const val ACTION_STOP = "com.irjavad.greenvoice.BUBBLE_STOP"
        @Volatile var isRunning: Boolean = false
        @Volatile var isRecording: Boolean = false
    }

    private lateinit var wm: WindowManager
    private var bubbleView: LinearLayout? = null
    private var statusText: TextView? = null
    private var dotView: View? = null
    private var layoutParams: WindowManager.LayoutParams? = null
    private val mainHandler = Handler(Looper.getMainLooper())

    private val stopRecFlag = AtomicBoolean(false)
    private var recThread: Thread? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        wm = getSystemService(WINDOW_SERVICE) as WindowManager
        createChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                stopRecordingInternal()
                stopSelf()
                return START_NOT_STICKY
            }
            ACTION_TOGGLE_REC -> {
                if (isRecording) stopRecordingInternal() else startRecordingInternal()
                return START_STICKY
            }
        }

        if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            Toast.makeText(this, "ابتدا دسترسی میکروفون را بدهید", Toast.LENGTH_SHORT).show()
            stopSelf()
            return START_NOT_STICKY
        }

        val notif = buildNotification(false)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
        } else {
            startForeground(NOTIF_ID, notif)
        }
        isRunning = true

        if (Settings.canDrawOverlays(this) && bubbleView == null) {
            createBubbleOverlay()
        }
        return START_STICKY
    }

    override fun onDestroy() {
        stopRecordingInternal()
        bubbleView?.let {
            try { wm.removeView(it) } catch (_: Throwable) {}
        }
        bubbleView = null
        isRunning = false
        super.onDestroy()
    }

    private fun createChannel() {
        val nm = getSystemService(NotificationManager::class.java)
        val ch = NotificationChannel(
            CHANNEL_ID,
            "Green Voice Floating Dictation",
            NotificationManager.IMPORTANCE_LOW
        )
        nm.createNotificationChannel(ch)
    }

    private fun buildNotification(recording: Boolean): Notification {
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
        val stopPi = PendingIntent.getService(
            this, 2,
            Intent(this, FloatingBubbleService::class.java).apply { action = ACTION_STOP },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        val title = if (recording) "در حال ضبط و تبدیل صدا..." else "Green Voice آماده است"
        val body = if (recording) "برای توقف و کپی خودکار متن ضربه بزنید" else "دکمه شناور فعال است (۱۰۰٪ آفلاین)"
        val toggleLbl = if (recording) "توقف و کپی" else "شروع ضبط"

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_logo)
            .setContentTitle(title)
            .setContentText(body)
            .setOngoing(true)
            .setContentIntent(openPi)
            .addAction(0, toggleLbl, togglePi)
            .addAction(0, "بستن", stopPi)
            .build()
    }

    private fun updateNotif(recording: Boolean) {
        val nm = getSystemService(NotificationManager::class.java)
        nm.notify(NOTIF_ID, buildNotification(recording))
    }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()

    private fun pillDrawable(recording: Boolean): GradientDrawable {
        return GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(26).toFloat()
            setColor(if (recording) Color.parseColor("#EF4444") else Color.parseColor("#22C55E"))
            setStroke(dp(3), Color.parseColor("#111827"))
        }
    }

    private fun createBubbleOverlay() {
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val lang = prefs.getString("bubble_lang", "fa") ?: "fa"

        val container = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), dp(8), dp(12), dp(8))
            background = pillDrawable(false)
            elevation = dp(6).toFloat()
        }

        val dot = View(this).apply {
            layoutParams = LinearLayout.LayoutParams(dp(12), dp(12)).apply {
                marginEnd = dp(8)
            }
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(Color.parseColor("#FACC15"))
                setStroke(dp(2), Color.parseColor("#111827"))
            }
        }
        dotView = dot

        val lbl = TextView(this).apply {
            text = "GV · ${lang.uppercase()}"
            setTextColor(Color.parseColor("#052E16"))
            textSize = 13f
            setTypeface(null, Typeface.BOLD)
        }
        statusText = lbl

        container.addView(dot)
        container.addView(lbl)

        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = dp(24)
            y = dp(180)
        }
        layoutParams = params

        var startX = 0
        var startY = 0
        var touchX = 0f
        var touchY = 0f
        var moved = false

        container.setOnTouchListener { _, ev ->
            when (ev.action) {
                MotionEvent.ACTION_DOWN -> {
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
                        params.x = startX + dx
                        params.y = startY + dy
                        wm.updateViewLayout(container, params)
                    }
                    true
                }
                MotionEvent.ACTION_UP -> {
                    if (!moved) {
                        if (isRecording) stopRecordingInternal() else startRecordingInternal()
                    }
                    true
                }
                else -> false
            }
        }

        bubbleView = container
        wm.addView(container, params)
    }

    private fun refreshBubbleUi(recording: Boolean, hint: String? = null) {
        mainHandler.post {
            val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
            val lang = prefs.getString("bubble_lang", "fa") ?: "fa"
            bubbleView?.background = pillDrawable(recording)
            statusText?.apply {
                text = hint ?: if (recording) "● در حال ضبط..." else "GV · ${lang.uppercase()}"
                setTextColor(if (recording) Color.WHITE else Color.parseColor("#052E16"))
            }
            updateNotif(recording)
        }
    }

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
        buzz(35)
        refreshBubbleUi(true, "آماده‌سازی...")

        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val lang = prefs.getString("bubble_lang", "fa") ?: "fa"
        val beam = if (prefs.getBoolean("bubble_fast", false)) 1 else 4
        val hotwords = prefs.getString("hotwords", "") ?: ""

        recThread = Thread {
            try {
                val dir = ModelManager.ensureUnpacked(this)
                NativeEngine.nativeInit(dir.absolutePath)
                val err = NativeEngine.nativeLiveStart(lang, beam, false, false, 0.50f, hotwords)
                if (err.isNotEmpty()) {
                    mainHandler.post { Toast.makeText(this, err, Toast.LENGTH_LONG).show() }
                    isRecording = false
                    refreshBubbleUi(false)
                    return@Thread
                }

                val minBuf = AudioRecord.getMinBufferSize(
                    16000,
                    AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT
                ).coerceAtLeast(3200)

                val rec = AudioRecord(
                    MediaRecorder.AudioSource.MIC,
                    16000,
                    AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT,
                    minBuf * 2
                )

                val full = StringBuilder()
                val shortBuf = ShortArray(2048)
                rec.startRecording()
                refreshBubbleUi(true, "● صحبت کنید...")

                while (!stopRecFlag.get()) {
                    val n = rec.read(shortBuf, 0, shortBuf.size)
                    if (n > 0) {
                        val floats = FloatArray(n) { shortBuf[it] / 32768f }
                        val res = NativeEngine.nativeLivePush(floats)
                        val obj = JSONObject(res)
                        val c = obj.optString("commit", "").trim()
                        if (c.isNotEmpty()) {
                            if (full.isNotEmpty()) full.append(' ')
                            full.append(c)
                        }
                    }
                }

                rec.stop()
                rec.release()

                val fin = JSONObject(NativeEngine.nativeLiveFinish())
                val fc = fin.optString("commit", "").trim()
                if (fc.isNotEmpty()) {
                    if (full.isNotEmpty()) full.append(' ')
                    full.append(fc)
                }

                val finalText = full.toString().trim()
                if (finalText.isNotEmpty()) {
                    mainHandler.post {
                        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                        cm.setPrimaryClip(ClipData.newPlainText("Green Voice", finalText))
                        val prevLog = prefs.getString("bubble_history", "") ?: ""
                        val updated = ("$finalText\n---\n$prevLog").take(4000)
                        prefs.edit().putString("bubble_history", updated).apply()
                        val preview = if (finalText.length > 60) finalText.take(60) + "..." else finalText
                        Toast.makeText(this, "کپی شد (Paste کنید): $preview", Toast.LENGTH_LONG).show()
                    }
                } else {
                    mainHandler.post {
                        Toast.makeText(this, "گفتاری تشخیص داده نشد", Toast.LENGTH_SHORT).show()
                    }
                }
            } catch (t: Throwable) {
                mainHandler.post { Toast.makeText(this, "خطا: ${t.message}", Toast.LENGTH_LONG).show() }
            } finally {
                isRecording = false
                buzz(25)
                refreshBubbleUi(false)
            }
        }
        recThread?.start()
    }

    private fun stopRecordingInternal() {
        stopRecFlag.set(true)
    }
}