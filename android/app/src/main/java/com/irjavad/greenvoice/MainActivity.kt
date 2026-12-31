package com.irjavad.greenvoice

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.CheckBox
import android.widget.EditText
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.OutputStreamWriter
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs

class MainActivity : AppCompatActivity() {

    private val handler = Handler(Looper.getMainLooper())
    private var darkMode = false
    private var activeTab = 0

    // Live Studio state
    private var liveLang = "fa"
    private val liveStopFlag = AtomicBoolean(false)
    private var liveRunning = false
    private var livePartialTv: TextView? = null
    private var liveOutEt: EditText? = null
    private var liveStatusTv: TextView? = null
    private var liveVuBar: ProgressBar? = null
    private var liveStartBtn: Button? = null
    private var liveStopBtn: Button? = null
    private var liveDiarizeCb: CheckBox? = null
    private var liveParaCb: CheckBox? = null
    private var liveFastCb: CheckBox? = null

    // File / Video state
    private var fileLang = "fa"
    private var pickedUri: Uri? = null
    private var pickedName: String = ""
    private var lastFileSrt: String = ""
    private var fileNameTv: TextView? = null
    private var fileStatusTv: TextView? = null
    private var fileProgressBar: ProgressBar? = null
    private var fileOutEt: EditText? = null
    private var fileStartBtn: Button? = null
    private var fileCancelBtn: Button? = null
    private var fileDiarizeCb: CheckBox? = null
    private var fileParaCb: CheckBox? = null
    private var fileFastCb: CheckBox? = null
    private var filePolling = false

    // Bubble & Settings views
    private var bubbleHistoryTv: TextView? = null
    private var modelsStatusTv: TextView? = null
    private var hotwordsEt: EditText? = null
    private var pendingExportContent: String = ""

    private lateinit var rootContainer: LinearLayout
    private lateinit var tabContentHolder: LinearLayout
    private val tabButtons = mutableListOf<Button>()

    private val pickFileLauncher = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            setPickedFile(uri)
        }
    }

    private val saveDocLauncher = registerForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        if (uri != null && pendingExportContent.isNotEmpty()) {
            try {
                contentResolver.openOutputStream(uri)?.use { os ->
                    OutputStreamWriter(os, Charsets.UTF_8).use { w -> w.write(pendingExportContent) }
                }
                toast("فایل با موفقیت ذخیره شد")
            } catch (e: Throwable) {
                toast("خطا در ذخیره فایل: ${e.message}")
            }
        }
    }

    private val permLauncher = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        toast("دسترسی‌ها به‌روزرسانی شد")
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        darkMode = prefs.getBoolean("dark_mode", false)

        buildRootUi()
        requestBasicPermissions()
        unpackModelsAsync()
        handleIncomingIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIncomingIntent(intent)
    }

    private fun handleIncomingIntent(intent: Intent?) {
        if (intent?.action == Intent.ACTION_SEND) {
            val uri = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
            } else {
                @Suppress("DEPRECATION")
                intent.getParcelableExtra(Intent.EXTRA_STREAM)
            }
            if (uri != null) {
                setPickedFile(uri)
                switchTab(1)
                toast("فایل از برنامه دیگر دریافت شد؛ روی «شروع تبدیل» بزنید")
            }
        }
    }

    private fun setPickedFile(uri: Uri) {
        pickedUri = uri
        pickedName = AudioFileDecoder.getDisplayName(this, uri)
        fileNameTv?.text = "فایل انتخاب‌شده: $pickedName"
    }

    private fun requestBasicPermissions() {
        val perms = mutableListOf(Manifest.permission.RECORD_AUDIO)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            perms.add(Manifest.permission.POST_NOTIFICATIONS)
        }
        val missing = perms.filter {
            ContextCompat.checkSelfPermission(this, it) != PackageManager.PERMISSION_GRANTED
        }
        if (missing.isNotEmpty()) {
            permLauncher.launch(missing.toTypedArray())
        }
    }

    private fun unpackModelsAsync() {
        Thread {
            try {
                val dir = ModelManager.ensureUnpacked(this) { idx, total, name ->
                    handler.post {
                        modelsStatusTv?.text = "در حال آماده‌سازی مدل‌های آفلاین ($idx/$total): $name..."
                    }
                }
                val json = NativeEngine.nativeInit(dir.absolutePath)
                handler.post { renderModelsSummary(json) }
            } catch (e: Throwable) {
                handler.post {
                    modelsStatusTv?.text = "خطا در آماده‌سازی مدل‌ها: ${e.message}"
                }
            }
        }.start()
    }

    private fun renderModelsSummary(json: String) {
        try {
            val arr = JSONArray(json)
            val sb = StringBuilder()
            var ok = 0
            for (i in 0 until arr.length()) {
                val item = arr.getJSONObject(i)
                val spec = item.getJSONObject("spec")
                val inst = item.getBoolean("installed")
                val mb = item.optDouble("size_mb", 0.0)
                if (inst) ok++
                sb.append(if (inst) "✅ " else "⬜ ")
                    .append(spec.getString("title"))
                    .append(if (inst) " ($mb MB)" else " (نصب نشده)")
                    .append('\n')
            }
            modelsStatusTv?.text = "مدل‌های آفلاین آماده ($ok از ${arr.length()}):\n\n$sb"
        } catch (_: Throwable) {
            modelsStatusTv?.text = "همه مدل‌های آفلاین آماده اجرا هستند."
        }
    }

    // ================= Theme & Neobrutalism Helpers =================
    private fun cBg() = Color.parseColor(if (darkMode) "#0E1210" else "#F4F1EA")
    private fun cCard() = Color.parseColor(if (darkMode) "#171E1A" else "#FFFFFF")
    private fun cCardAlt() = Color.parseColor(if (darkMode) "#12291D" else "#ECFDF5")
    private fun cText() = Color.parseColor(if (darkMode) "#F3F4F6" else "#111827")
    private fun cMuted() = Color.parseColor(if (darkMode) "#9CA3AF" else "#4B5563")
    private fun cBorder() = Color.parseColor(if (darkMode) "#4ADE80" else "#111827")
    private fun cGreen() = Color.parseColor("#22C55E")
    private fun cGreenInk() = Color.parseColor("#052E16")
    private fun cYellow() = Color.parseColor("#FACC15")
    private fun cRed() = Color.parseColor("#F87171")
    private fun cTgBlue() = Color.parseColor("#229ED9")

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()

    private fun neoBox(bg: Int, radiusDp: Int = 10, borderDp: Int = 3): GradientDrawable {
        return GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(radiusDp).toFloat()
            setColor(bg)
            setStroke(dp(borderDp), cBorder())
        }
    }

    private fun makeBtn(label: String, bg: Int, fg: Int, onClick: () -> Unit): Button {
        return Button(this).apply {
            text = label
            isAllCaps = false
            setTextColor(fg)
            textSize = 13f
            setTypeface(null, Typeface.BOLD)
            background = neoBox(bg, 8, 2)
            setPadding(dp(12), dp(8), dp(12), dp(8))
            setOnClickListener { onClick() }
        }
    }

    private fun makeCard(alt: Boolean = false): LinearLayout {
        return LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = neoBox(if (alt) cCardAlt() else cCard(), 12, 3)
            setPadding(dp(14), dp(14), dp(14), dp(14))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = dp(12) }
        }
    }

    private fun makeTitle(text: String): TextView {
        return TextView(this).apply {
            this.text = text
            setTextColor(cText())
            textSize = 15f
            setTypeface(null, Typeface.BOLD)
            setPadding(0, 0, 0, dp(6))
        }
    }

    private fun makeSubtitle(text: String): TextView {
        return TextView(this).apply {
            this.text = text
            setTextColor(cMuted())
            textSize = 12f
            setPadding(0, 0, 0, dp(8))
        }
    }

    private fun makeLangSelector(
        options: List<Pair<String, String>>,
        initial: String,
        onSelect: (String) -> Unit
    ): LinearLayout {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = dp(10) }
        }
        val btns = mutableListOf<Pair<String, Button>>()
        options.forEach { (code, title) ->
            val b = Button(this).apply {
                text = title
                isAllCaps = false
                textSize = 12f
                setTypeface(null, Typeface.BOLD)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginEnd = dp(6)
                }
            }
            btns.add(Pair(code, b))
            row.addView(b)
        }
        fun refresh(sel: String) {
            btns.forEach { (c, b) ->
                val act = c == sel
                b.background = neoBox(if (act) cGreen() else cCard(), 8, 2)
                b.setTextColor(if (act) cGreenInk() else cText())
            }
        }
        btns.forEach { (c, b) ->
            b.setOnClickListener {
                refresh(c)
                onSelect(c)
            }
        }
        refresh(initial)
        return row
    }

    private fun buildRootUi() {
        rootContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
            setBackgroundColor(cBg())
            setPadding(dp(12), dp(12), dp(12), dp(12))
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        }

        // Header bar
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = neoBox(cCard(), 12, 3)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = dp(10) }
        }
        val logo = ImageView(this).apply {
            setImageResource(R.drawable.ic_logo)
            layoutParams = LinearLayout.LayoutParams(dp(42), dp(42)).apply { marginEnd = dp(10) }
        }
        val titleCol = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        titleCol.addView(TextView(this).apply {
            text = "Green Voice"
            setTextColor(cText())
            textSize = 18f
            setTypeface(null, Typeface.BOLD)
        })
        titleCol.addView(TextView(this).apply {
            text = "v4.2 · آفلاین صدا به متن (Android)"
            setTextColor(cMuted())
            textSize = 11f
            setTypeface(null, Typeface.BOLD)
        })
        val themeBtn = makeBtn(if (darkMode) "روشن" else "تاریک", cYellow(), Color.parseColor("#111827")) {
            darkMode = !darkMode
            getSharedPreferences("gv_prefs", MODE_PRIVATE).edit().putBoolean("dark_mode", darkMode).apply()
            buildRootUi()
            switchTab(activeTab)
            if (ModelManager.isReady(this)) renderModelsSummary(NativeEngine.nativeListModels())
        }
        header.addView(logo)
        header.addView(titleCol)
        header.addView(themeBtn)
        rootContainer.addView(header)

        // Navigation Tabs
        val navRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = dp(10) }
        }
        tabButtons.clear()
        listOf("استودیو زنده", "فایل و ویدیو", "دکمه شناور", "تنظیمات").forEachIndexed { idx, lbl ->
            val b = Button(this).apply {
                text = lbl
                isAllCaps = false
                textSize = 12f
                setTypeface(null, Typeface.BOLD)
                setPadding(dp(4), dp(8), dp(4), dp(8))
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginEnd = if (idx < 3) dp(5) else 0
                }
                setOnClickListener { switchTab(idx) }
            }
            tabButtons.add(b)
            navRow.addView(b)
        }
        rootContainer.addView(navRow)

        val scroll = ScrollView(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }
        tabContentHolder = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            )
        }
        scroll.addView(tabContentHolder)
        rootContainer.addView(scroll)

        setContentView(rootContainer)
        switchTab(activeTab)
    }

    private fun switchTab(idx: Int) {
        activeTab = idx
        tabButtons.forEachIndexed { i, b ->
            val act = i == idx
            b.background = neoBox(if (act) cGreen() else cCard(), 8, 2)
            b.setTextColor(if (act) cGreenInk() else cText())
        }
        tabContentHolder.removeAllViews()
        when (idx) {
            0 -> buildLiveTab()
            1 -> buildFileTab()
            2 -> buildBubbleTab()
            3 -> buildSettingsTab()
        }
    }

    // ================= TAB 1: Live Studio =================
    private fun buildLiveTab() {
        val card = makeCard()
        card.addView(makeTitle("استودیو زنده میکروفون (۱۰۰٪ آفلاین)"))
        card.addView(makeSubtitle("صحبت کنید تا متن لحظه‌ای با نقطه‌گذاری و تفکیک گوینده داخل اپ نوشته شود."))

        card.addView(makeLangSelector(
            listOf("fa" to "فارسی", "en-fa" to "دوزبانه", "en" to "انگلیسی"),
            liveLang
        ) { liveLang = it })

        liveDiarizeCb = CheckBox(this).apply {
            text = "تشخیص گوینده (گوینده ۱ / گوینده ۲ با CAM++)"
            setTextColor(cText())
            textSize = 13f
        }
        liveParaCb = CheckBox(this).apply {
            text = "پاراگراف‌بندی خودکار"
            isChecked = true
            setTextColor(cText())
            textSize = 13f
        }
        liveFastCb = CheckBox(this).apply {
            text = "حالت سریع (Beam 1)"
            setTextColor(cText())
            textSize = 13f
        }
        card.addView(liveDiarizeCb)
        card.addView(liveParaCb)
        card.addView(liveFastCb)

        val btnRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(8), 0, dp(8))
        }
        liveStartBtn = makeBtn("شروع شنود زنده", cGreen(), cGreenInk()) { startLiveStudio() }.apply {
            isEnabled = !liveRunning
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) }
        }
        liveStopBtn = makeBtn("توقف", cRed(), Color.parseColor("#111827")) { stopLiveStudio() }.apply {
            isEnabled = liveRunning
        }
        btnRow.addView(liveStartBtn)
        btnRow.addView(liveStopBtn)
        card.addView(btnRow)

        liveStatusTv = TextView(this).apply {
            text = if (liveRunning) "در حال شنود..." else "آماده"
            setTextColor(cText())
            textSize = 12f
            setTypeface(null, Typeface.BOLD)
        }
        liveVuBar = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(12)).apply {
                topMargin = dp(6); bottomMargin = dp(8)
            }
        }
        card.addView(liveStatusTv)
        card.addView(liveVuBar)

        livePartialTv = TextView(this).apply {
            text = "پیش‌نویس لحظه‌ای اینجا نمایش داده می‌شود..."
            setTextColor(cMuted())
            textSize = 13f
            background = neoBox(cCardAlt(), 8, 2)
            setPadding(dp(10), dp(8), dp(10), dp(8))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(10)
            }
        }
        card.addView(livePartialTv)

        liveOutEt = EditText(this).apply {
            hint = "متن نهایی اینجا نوشته می‌شود..."
            setTextColor(cText())
            setHintTextColor(cMuted())
            textSize = 15f
            gravity = Gravity.TOP or Gravity.START
            minLines = 7
            background = neoBox(cCard(), 8, 2)
            setPadding(dp(10), dp(10), dp(10), dp(10))
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
        }
        card.addView(liveOutEt)

        val actRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(10), 0, 0)
        }
        actRow.addView(makeBtn("کپی", cYellow(), Color.parseColor("#111827")) {
            copyToClipboard(liveOutEt?.text?.toString().orEmpty())
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) } })
        actRow.addView(makeBtn("ذخیره TXT", cCardAlt(), cText()) {
            val txt = liveOutEt?.text?.toString().orEmpty()
            if (txt.isBlank()) { toast("متنی وجود ندارد"); return@makeBtn }
            pendingExportContent = txt
            saveDocLauncher.launch("green-voice-live.txt")
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) } })
        actRow.addView(makeBtn("پاک کردن", cRed(), Color.parseColor("#111827")) {
            liveOutEt?.setText("")
            livePartialTv?.text = "پاک شد."
        })
        card.addView(actRow)
        tabContentHolder.addView(card)
    }

    private fun startLiveStudio() {
        if (liveRunning) return
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            requestBasicPermissions()
            return
        }
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val beam = if (liveFastCb?.isChecked == true) 1 else 4
        val para = liveParaCb?.isChecked == true
        val diarize = liveDiarizeCb?.isChecked == true
        val thresh = prefs.getFloat("diarize_threshold", 0.50f)
        val hotwords = prefs.getString("hotwords", "") ?: ""

        liveRunning = true
        liveStopFlag.set(false)
        liveStartBtn?.isEnabled = false
        liveStopBtn?.isEnabled = true
        liveStatusTv?.text = "در حال بارگذاری مدل..."

        Thread {
            try {
                val dir = ModelManager.ensureUnpacked(this)
                NativeEngine.nativeInit(dir.absolutePath)
                val err = NativeEngine.nativeLiveStart(liveLang, beam, para, diarize, thresh, hotwords)
                if (err.isNotEmpty()) {
                    handler.post {
                        liveStatusTv?.text = "خطا: $err"
                        liveRunning = false
                        liveStartBtn?.isEnabled = true
                        liveStopBtn?.isEnabled = false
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
                val shortBuf = ShortArray(2048)
                rec.startRecording()
                handler.post { liveStatusTv?.text = "در حال شنود (${liveLang.uppercase()})..." }

                while (!liveStopFlag.get()) {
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
                        val commit = res.optString("commit", "")
                        val partial = res.optString("partial", "")
                        val replace = res.optString("replace", "")
                        handler.post {
                            liveVuBar?.progress = lvl
                            if (partial.isNotEmpty()) livePartialTv?.text = partial
                            if (replace.isNotEmpty()) {
                                liveOutEt?.setText(replace)
                                liveOutEt?.setSelection(replace.length)
                            } else if (commit.isNotEmpty()) {
                                val cur = liveOutEt?.text?.toString().orEmpty()
                                val sep = if (cur.isEmpty() || commit.startsWith("\n") || cur.endsWith("\n")) "" else " "
                                val next = cur + sep + commit
                                liveOutEt?.setText(next)
                                liveOutEt?.setSelection(next.length)
                                livePartialTv?.text = "در حال گوش دادن..."
                            }
                        }
                    }
                }

                rec.stop()
                rec.release()
                val fin = JSONObject(NativeEngine.nativeLiveFinish())
                val fc = fin.optString("commit", "")
                handler.post {
                    if (fc.isNotEmpty()) {
                        val cur = liveOutEt?.text?.toString().orEmpty()
                        val sep = if (cur.isEmpty() || fc.startsWith("\n") || cur.endsWith("\n")) "" else " "
                        liveOutEt?.setText(cur + sep + fc)
                    }
                    liveVuBar?.progress = 0
                    liveStatusTv?.text = "آماده"
                    liveRunning = false
                    liveStartBtn?.isEnabled = true
                    liveStopBtn?.isEnabled = false
                }
            } catch (t: Throwable) {
                handler.post {
                    liveStatusTv?.text = "خطا: ${t.message}"
                    liveRunning = false
                    liveStartBtn?.isEnabled = true
                    liveStopBtn?.isEnabled = false
                }
            }
        }.start()
    }

    private fun stopLiveStudio() {
        liveStopFlag.set(true)
    }

    // ================= TAB 2: File, Video & Telegram Share =================
    private fun buildFileTab() {
        val card = makeCard()
        card.addView(makeTitle("تبدیل فایل صوتی و ویدیویی (و ویس تلگرام)"))
        card.addView(makeSubtitle("فایل انتخاب کنید یا مستقیم ویس تلگرام/واتساپ را به Green Voice به اشتراک (Share) بگذارید."))

        card.addView(makeBtn("انتخاب فایل صوتی یا ویدیویی", cYellow(), Color.parseColor("#111827")) {
            pickFileLauncher.launch(arrayOf("audio/*", "video/*", "application/ogg"))
        }.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(8)
            }
        })

        fileNameTv = TextView(this).apply {
            text = if (pickedName.isNotEmpty()) "فایل انتخاب‌شده: $pickedName" else "هنوز فایلی انتخاب نشده است"
            setTextColor(cText())
            textSize = 12.5f
            setTypeface(null, Typeface.BOLD)
            setPadding(0, 0, 0, dp(8))
        }
        card.addView(fileNameTv)

        card.addView(makeLangSelector(
            listOf("fa" to "فارسی", "en-fa" to "دوزبانه", "en" to "انگلیسی", "auto" to "خودکار"),
            fileLang
        ) { fileLang = it })

        fileDiarizeCb = CheckBox(this).apply {
            text = "تشخیص گوینده (CAM++)"
            setTextColor(cText())
            textSize = 13f
        }
        fileParaCb = CheckBox(this).apply {
            text = "پاراگراف‌بندی خودکار"
            isChecked = true
            setTextColor(cText())
            textSize = 13f
        }
        fileFastCb = CheckBox(this).apply {
            text = "حالت توربو (Beam 1)"
            setTextColor(cText())
            textSize = 13f
        }
        card.addView(fileDiarizeCb)
        card.addView(fileParaCb)
        card.addView(fileFastCb)

        val btnRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(8), 0, dp(8))
        }
        fileStartBtn = makeBtn("شروع تبدیل فایل", cGreen(), cGreenInk()) { startFileTranscribe() }.apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) }
        }
        fileCancelBtn = makeBtn("توقف", cRed(), Color.parseColor("#111827")) {
            NativeEngine.nativeCancelFileJob()
        }.apply { isEnabled = false }
        btnRow.addView(fileStartBtn)
        btnRow.addView(fileCancelBtn)
        card.addView(btnRow)

        fileStatusTv = TextView(this).apply {
            text = "آماده"
            setTextColor(cText())
            textSize = 12f
            setTypeface(null, Typeface.BOLD)
        }
        fileProgressBar = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(14)).apply {
                topMargin = dp(6); bottomMargin = dp(10)
            }
        }
        card.addView(fileStatusTv)
        card.addView(fileProgressBar)

        fileOutEt = EditText(this).apply {
            hint = "متن فایل به‌صورت زنده اینجا ظاهر می‌شود..."
            setTextColor(cText())
            setHintTextColor(cMuted())
            textSize = 15f
            gravity = Gravity.TOP or Gravity.START
            minLines = 7
            background = neoBox(cCard(), 8, 2)
            setPadding(dp(10), dp(10), dp(10), dp(10))
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
        }
        card.addView(fileOutEt)

        val expRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(10), 0, 0)
        }
        expRow.addView(makeBtn("کپی", cYellow(), Color.parseColor("#111827")) {
            copyToClipboard(fileOutEt?.text?.toString().orEmpty())
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) } })
        expRow.addView(makeBtn("ذخیره TXT", cCardAlt(), cText()) {
            val t = fileOutEt?.text?.toString().orEmpty()
            if (t.isBlank()) { toast("متنی وجود ندارد"); return@makeBtn }
            pendingExportContent = t
            saveDocLauncher.launch("${pickedName.substringBeforeLast('.')}.txt")
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) } })
        expRow.addView(makeBtn("زیرنویس SRT", cCardAlt(), cText()) {
            if (lastFileSrt.isBlank()) { toast("زیرنویسی آماده نیست"); return@makeBtn }
            pendingExportContent = lastFileSrt
            saveDocLauncher.launch("${pickedName.substringBeforeLast('.')}.srt")
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f) })
        card.addView(expRow)

        tabContentHolder.addView(card)
    }

    private fun startFileTranscribe() {
        val uri = pickedUri ?: run { toast("ابتدا یک فایل انتخاب کنید"); return }
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val beam = if (fileFastCb?.isChecked == true) 1 else 4
        val para = fileParaCb?.isChecked == true
        val diarize = fileDiarizeCb?.isChecked == true
        val thresh = prefs.getFloat("diarize_threshold", 0.50f)
        val hotwords = prefs.getString("hotwords", "") ?: ""

        fileStartBtn?.isEnabled = false
        fileCancelBtn?.isEnabled = true
        fileOutEt?.setText("")
        fileProgressBar?.progress = 0
        fileStatusTv?.text = "در حال رمزگشایی صدا/ویدیو با MediaCodec..."

        Thread {
            try {
                val dir = ModelManager.ensureUnpacked(this)
                NativeEngine.nativeInit(dir.absolutePath)
                val (file, isRaw) = AudioFileDecoder.prepareForEngine(this, uri)
                val err = NativeEngine.nativeStartFileJob(
                    file.absolutePath, isRaw, fileLang, beam, para, diarize, thresh, hotwords
                )
                if (err.isNotEmpty()) {
                    handler.post {
                        fileStatusTv?.text = "خطا: $err"
                        fileStartBtn?.isEnabled = true
                        fileCancelBtn?.isEnabled = false
                    }
                    return@Thread
                }
                filePolling = true
                handler.post { pollFileState() }
            } catch (t: Throwable) {
                handler.post {
                    fileStatusTv?.text = "خطا در خواندن فایل: ${t.message}"
                    fileStartBtn?.isEnabled = true
                    fileCancelBtn?.isEnabled = false
                }
            }
        }.start()
    }

    private fun pollFileState() {
        if (!filePolling) return
        try {
            val st = JSONObject(NativeEngine.nativeGetFileState())
            val running = st.optBoolean("running", false)
            val pct = st.optDouble("progress", 0.0).toInt().coerceIn(0, 100)
            val phase = st.optString("phase", "")
            val rtf = st.optDouble("rtf", 0.0)
            val lang = st.optString("active_lang", "")
            val err = st.optString("error", "")
            val txt = st.optString("transcript", "")
            lastFileSrt = st.optString("srt", "")

            fileProgressBar?.progress = pct
            if (txt.isNotEmpty()) fileOutEt?.setText(txt)
            fileStatusTv?.text = if (err.isNotEmpty()) {
                "خطا: $err"
            } else {
                val sp = if (rtf > 0.1) " · سرعت ${String.format("%.1f", rtf)}×" else ""
                "$phase ($pct%) · $lang$sp"
            }

            if (running) {
                handler.postDelayed({ pollFileState() }, 350)
            } else {
                filePolling = false
                fileStartBtn?.isEnabled = true
                fileCancelBtn?.isEnabled = false
                if (err.isEmpty() && st.optBoolean("done", false)) {
                    toast("تبدیل فایل کامل شد")
                }
            }
        } catch (_: Throwable) {
            filePolling = false
            fileStartBtn?.isEnabled = true
            fileCancelBtn?.isEnabled = false
        }
    }

    // ================= TAB 3: Floating Bubble & Notification =================
    private fun buildBubbleTab() {
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val curLang = prefs.getString("bubble_lang", "fa") ?: "fa"

        val card = makeCard()
        card.addView(makeTitle("دکمه شناور و نوتیفیکیشن (بدون تغییر کیبورد گوشی)"))
        card.addView(makeSubtitle("دکمه سبز شناور روی تلگرام، واتساپ و هر برنامه دیگری می‌ماند. با یک لمس ضبط می‌شود، با لمس دوم متن کاملاً آفلاین آماده و خودکار کپی می‌شود (فقط Paste بزنید)."))

        card.addView(makeLangSelector(
            listOf("fa" to "فارسی", "en-fa" to "دوزبانه", "en" to "انگلیسی"),
            curLang
        ) { prefs.edit().putString("bubble_lang", it).apply() })

        val fastCb = CheckBox(this).apply {
            text = "حالت فوق‌سریع برای دکمه شناور (Beam 1)"
            isChecked = prefs.getBoolean("bubble_fast", false)
            setTextColor(cText())
            textSize = 13f
            setOnCheckedChangeListener { _, checked ->
                prefs.edit().putBoolean("bubble_fast", checked).apply()
            }
        }
        card.addView(fastCb)

        val btnRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(10), 0, dp(8))
        }
        btnRow.addView(makeBtn("فعال‌سازی دکمه شناور", cGreen(), cGreenInk()) {
            if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                requestBasicPermissions()
                return@makeBtn
            }
            if (!Settings.canDrawOverlays(this)) {
                toast("اجازه نمایش روی برنامه‌ها (Display over other apps) را فعال کنید")
                startActivity(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName")))
                return@makeBtn
            }
            val i = Intent(this, FloatingBubbleService::class.java).apply { action = FloatingBubbleService.ACTION_START }
            ContextCompat.startForegroundService(this, i)
            toast("دکمه شناور فعال شد")
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) } })

        btnRow.addView(makeBtn("بستن دکمه", cRed(), Color.parseColor("#111827")) {
            startService(Intent(this, FloatingBubbleService::class.java).apply { action = FloatingBubbleService.ACTION_STOP })
            toast("دکمه شناور بسته شد")
        })
        card.addView(btnRow)

        card.addView(makeSubtitle("نکته: از نوار ابزار بالای گوشی (Quick Settings) هم می‌توانید کاشی «Green Voice» را اضافه کنید."))

        val histTitle = makeTitle("تاریخچه جملات دکمه شناور")
        card.addView(histTitle)
        bubbleHistoryTv = TextView(this).apply {
            text = prefs.getString("bubble_history", "")?.ifBlank { "هنوز متنی با دکمه شناور ضبط نشده است." }
            setTextColor(cText())
            textSize = 13f
            background = neoBox(cCardAlt(), 8, 2)
            setPadding(dp(10), dp(10), dp(10), dp(10))
        }
        card.addView(bubbleHistoryTv)
        tabContentHolder.addView(card)
    }

    // ================= TAB 4: Settings, Offline Models & GreenTunnel =================
    private fun buildSettingsTab() {
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)

        val card = makeCard()
        card.addView(makeTitle("تنظیمات کلیدواژه و تشخیص گوینده"))

        val threshVal = prefs.getFloat("diarize_threshold", 0.50f)
        val thLbl = TextView(this).apply {
            text = "حساسیت تفکیک گوینده (CAM++): ${String.format("%.2f", threshVal)}"
            setTextColor(cText())
            textSize = 13f
            setTypeface(null, Typeface.BOLD)
        }
        val seek = SeekBar(this).apply {
            max = 35
            progress = ((threshVal - 0.35f) * 100f).toInt().coerceIn(0, 35)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(sb: SeekBar?, p: Int, fromUser: Boolean) {
                    val v = 0.35f + p / 100f
                    thLbl.text = "حساسیت تفکیک گوینده (CAM++): ${String.format("%.2f", v)}"
                    prefs.edit().putFloat("diarize_threshold", v).apply()
                }
                override fun onStartTrackingTouch(sb: SeekBar?) {}
                override fun onStopTrackingTouch(sb: SeekBar?) {}
            })
        }
        card.addView(thLbl)
        card.addView(seek)

        card.addView(makeSubtitle("کلیدواژه‌های اختصاصی (Hotwords) — با ویرگول جدا کنید:"))
        hotwordsEt = EditText(this).apply {
            setText(prefs.getString("hotwords", "گرین ویس، تلگرام، Rust"))
            setTextColor(cText())
            textSize = 13f
            background = neoBox(cCard(), 8, 2)
            setPadding(dp(10), dp(8), dp(10), dp(8))
        }
        card.addView(hotwordsEt)
        card.addView(makeBtn("ذخیره کلیدواژه‌ها", cGreen(), cGreenInk()) {
            prefs.edit().putString("hotwords", hotwordsEt?.text?.toString().orEmpty()).apply()
            toast("کلیدواژه‌ها ذخیره شد")
        }.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
            }
        })
        tabContentHolder.addView(card)

        // Models Card
        val mCard = makeCard(alt = true)
        mCard.addView(makeTitle("مدل‌های آفلاین داخلی (All-in-One)"))
        modelsStatusTv = TextView(this).apply {
            text = "در حال بررسی..."
            setTextColor(cText())
            textSize = 12.5f
        }
        mCard.addView(modelsStatusTv)
        tabContentHolder.addView(mCard)
        if (ModelManager.isReady(this)) {
            renderModelsSummary(NativeEngine.nativeListModels())
        }

        // Creator & Telegram GreenTunnel Card
        val cCard = makeCard()
        cCard.addView(makeBtn("کانال تلگرام GreenTunnel", cTgBlue(), Color.WHITE) {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://t.me/GreenTunnel")))
        }.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(8)
            }
        })
        cCard.addView(TextView(this).apply {
            text = "Created by Javad"
            gravity = Gravity.CENTER
            setTextColor(cMuted())
            textSize = 12f
            setTypeface(Typeface.MONOSPACE, Typeface.BOLD)
        })
        tabContentHolder.addView(cCard)
    }

    private fun copyToClipboard(text: String) {
        if (text.isBlank()) {
            toast("متنی برای کپی وجود ندارد")
            return
        }
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("Green Voice", text))
        toast("متن کپی شد")
    }

    private fun toast(msg: String) {
        Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
    }
}