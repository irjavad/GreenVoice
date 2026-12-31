package com.irjavad.greenvoice

import android.Manifest
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.provider.Settings
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.OutputStreamWriter
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.CancellationException
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs

class MainActivity : AppCompatActivity() {

    private val handler = Handler(Looper.getMainLooper())
    private lateinit var tokens: GvTokens

    // Navigation state (Settings is a clean overlay opened from the top-bar Gear icon)
    private var activeTab = 0
    private var settingsOpen = false

    // Persistent data state (never wiped on tab switch OR theme change!)
    private var liveLang = "fa"
    private var liveDiarize = false
    private var livePara = true
    private var liveFast = false
    private var liveTranscriptText = ""
    private var livePartialText = "پیش‌نویس لحظه‌ای هنگام صحبت اینجا ظاهر می‌شود..."
    private val liveStopFlag = AtomicBoolean(false)
    private var liveRunning = false

    private var fileLang = "fa"
    private var fileDiarize = false
    private var filePara = true
    private var fileFast = false
    private var pickedUri: Uri? = null
    private var pickedName: String = ""
    private var fileTranscriptText = ""
    private var fileByteOffset = 0
    private var fileHasSrt = false
    private var fileStageRunning = false
    private val fileDecodeCancel = AtomicBoolean(false)
    private var filePolling = false
    private var fileStageLabel = "آماده — یک فایل صوتی یا ویدیویی انتخاب کنید"
    private var fileProgressPct = 0f
    private var fileMetaStats = "00:00:00 / 00:00:00"

    private var modelsReady = false
    private var modelsBannerText = ""
    private var cachedModelsJson = ""

    private var pendingExportContent = ""
    private var pendingExportMime = "text/plain"

    // Persistent Tab Views
    private var tabViews = arrayOfNulls<View>(3)
    private var settingsView: View? = null
    private val navBtns = mutableListOf<Button>()
    private var bottomNavBar: LinearLayout? = null
    private var headerTitleTv: TextView? = null
    private var headerGearBtn: Button? = null
    private var unpackBanner: LinearLayout? = null
    private var unpackBannerTv: TextView? = null

    // Live tab widgets
    private var liveStatusTv: TextView? = null
    private var liveVuMeter: NeoVuMeter? = null
    private var livePartialTv: TextView? = null
    private var liveOutEt: EditText? = null
    private var liveCountTv: TextView? = null
    private var liveStartBtn: Button? = null
    private var liveStopBtn: Button? = null

    // File tab widgets
    private var fileNameTv: TextView? = null
    private var fileStageBadgeTv: TextView? = null
    private var fileStatusTv: TextView? = null
    private var fileMetaTv: TextView? = null
    private var fileNeoBar: NeoProgressBar? = null
    private var fileOutEt: EditText? = null
    private var fileCountTv: TextView? = null
    private var fileStartBtn: Button? = null
    private var fileCancelBtn: Button? = null
    private var fileSrtBtn: Button? = null

    // Bubble & Settings widgets
    private var bubbleHistoryTv: TextView? = null
    private var modelsStatusTv: TextView? = null

    private val pickFileLauncher = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            try {
                contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            } catch (_: Throwable) {}
            setPickedFile(uri)
        }
    }

    private val saveDocLauncher = registerForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { uri ->
        if (uri != null && pendingExportContent.isNotEmpty()) {
            try {
                contentResolver.openOutputStream(uri)?.use { os ->
                    OutputStreamWriter(os, Charsets.UTF_8).use { w -> w.write(pendingExportContent) }
                }
                toast("فایل با موفقیت در مسیر انتخابی ذخیره شد")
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
        tokens = ThemeSystem.current(this)
        modelsReady = ModelManager.isReady(this)

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (settingsOpen) {
                    closeSettings()
                } else {
                    isEnabled = false
                    onBackPressedDispatcher.onBackPressed()
                }
            }
        })

        buildEntireScreen()
        requestBasicPermissions()
        unpackModelsAsync()
        handleIncomingIntent(intent)
    }

    override fun onResume() {
        super.onResume()
        refreshBubbleHistoryUi()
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
                if (settingsOpen) closeSettings()
                showTab(1)
                toast("فایل دریافت شد؛ روی «شروع تبدیل فایل» بزنید")
            }
        }
    }

    private fun setPickedFile(uri: Uri) {
        pickedUri = uri
        pickedName = AudioFileDecoder.getDisplayName(this, uri)
        val sizeMb = AudioFileDecoder.getFileSizeBytes(this, uri) / (1024.0 * 1024.0)
        val sizeStr = if (sizeMb > 0.01) " (${String.format(Locale.US, "%.1f", sizeMb)} MB)" else ""
        fileNameTv?.text = "فایل انتخاب‌شده: $pickedName$sizeStr"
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
        if (!modelsReady) {
            modelsBannerText = "در حال آماده‌سازی اولیه مدل‌های آفلاین..."
            updateUnpackBanner()
        }
        Thread {
            try {
                val dir = ModelManager.ensureUnpacked(this) { idx, total, name ->
                    if (!modelsReady) {
                        handler.post {
                            modelsBannerText = "آماده‌سازی مدل‌های آفلاین ($idx از $total): $name"
                            updateUnpackBanner()
                        }
                    }
                }
                val json = NativeEngine.nativeInit(dir.absolutePath)
                modelsReady = true
                cachedModelsJson = json
                handler.post {
                    modelsBannerText = ""
                    updateUnpackBanner()
                    renderModelsSummary(json)
                }
            } catch (e: Throwable) {
                handler.post {
                    modelsBannerText = "خطا در آماده‌سازی مدل‌ها: ${e.message}"
                    updateUnpackBanner()
                }
            }
        }.start()
    }

    private fun updateUnpackBanner() {
        val show = modelsBannerText.isNotEmpty()
        unpackBanner?.visibility = if (show) View.VISIBLE else View.GONE
        unpackBannerTv?.text = modelsBannerText
    }

    private fun renderModelsSummary(json: String) {
        val tv = modelsStatusTv ?: return
        if (json.isBlank()) {
            tv.text = "همه مدل‌های آفلاین آماده اجرا هستند."
            return
        }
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
                sb.append(if (inst) "● " else "○ ")
                    .append(spec.getString("title"))
                    .append(if (inst) " (${String.format(Locale.US, "%.1f", mb)} MB)" else " (نصب نشده)")
                    .append('\n')
            }
            tv.text = "مدل‌های داخلی آماده ($ok از ${arr.length()}):\n\n${sb.toString().trimEnd()}"
        } catch (_: Throwable) {
            tv.text = "همه مدل‌های آفلاین آماده اجرا هستند."
        }
    }

    // =========================================================================
    // UI Builder Helpers (Vazirmatn + Hard-Shadow Neobrutalism)
    // =========================================================================
    private fun dp(v: Int): Int = ThemeSystem.dp(this, v)

    private fun getOutFontSize(): Float =
        getSharedPreferences("gv_prefs", MODE_PRIVATE).getInt("font_size", 15).toFloat()

    private fun makeNeoButton(
        label: String,
        bg: Int,
        fg: Int,
        compact: Boolean = false,
        onClick: () -> Unit
    ): Button {
        return Button(this).apply {
            text = label
            isAllCaps = false
            setTextColor(fg)
            textSize = if (compact) 11.5f else 13f
            typeface = ThemeSystem.fontBold(this@MainActivity)
            background = ThemeSystem.hardShadowBox(
                this@MainActivity, bg, tokens.border, tokens.shadow,
                radiusDp = if (compact) 8 else 10,
                borderDp = 2,
                shadowDp = if (compact) 2 else 3
            )
            minHeight = 0
            minimumHeight = 0
            minWidth = 0
            minimumWidth = 0
            setPadding(
                dp(if (compact) 10 else 14),
                dp(if (compact) 7 else 10),
                dp(if (compact) 10 else 14),
                dp(if (compact) 7 else 10)
            )
            setOnClickListener { onClick() }
        }
    }

    private fun setButtonActiveStyle(btn: Button?, enabled: Boolean, activeBg: Int, activeFg: Int, textWhenDisabled: String? = null, textWhenEnabled: String? = null) {
        val b = btn ?: return
        b.isEnabled = enabled
        b.alpha = if (enabled) 1f else 0.78f
        if (enabled && textWhenEnabled != null) b.text = textWhenEnabled
        if (!enabled && textWhenDisabled != null) b.text = textWhenDisabled
        val bg = if (enabled) activeBg else tokens.disabledBg
        val fg = if (enabled) activeFg else tokens.disabledText
        b.setTextColor(fg)
        b.background = if (enabled) {
            ThemeSystem.hardShadowBox(this, bg, tokens.border, tokens.shadow, 10, 2, 3)
        } else {
            ThemeSystem.flatBox(this, bg, tokens.muted, 10, 2)
        }
    }

    private fun makeCard(alt: Boolean = false): LinearLayout {
        return LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = ThemeSystem.hardShadowBox(
                this@MainActivity,
                if (alt) tokens.cardAlt else tokens.card,
                tokens.border,
                tokens.shadow,
                radiusDp = 13,
                borderDp = 3,
                shadowDp = 4
            )
            setPadding(dp(14), dp(14), dp(14), dp(18))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = dp(12) }
        }
    }

    private fun makeTitle(text: String): TextView {
        return TextView(this).apply {
            this.text = text
            setTextColor(tokens.text)
            textSize = 15f
            typeface = ThemeSystem.fontExtraBold(this@MainActivity)
            setPadding(0, 0, 0, dp(4))
        }
    }

    private fun makeSubtitle(text: String): TextView {
        return TextView(this).apply {
            this.text = text
            setTextColor(tokens.muted)
            textSize = 11.5f
            typeface = ThemeSystem.fontRegular(this@MainActivity)
            setLineSpacing(dp(2).toFloat(), 1f)
            setPadding(0, 0, 0, dp(10))
        }
    }

    private fun makeBadge(text: String, bg: Int, fg: Int): TextView {
        return TextView(this).apply {
            this.text = text
            setTextColor(fg)
            textSize = 11f
            typeface = ThemeSystem.fontBold(this@MainActivity)
            background = ThemeSystem.flatBox(this@MainActivity, bg, tokens.border, 7, 2)
            setPadding(dp(9), dp(3), dp(9), dp(3))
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
        options.forEachIndexed { idx, (code, title) ->
            val b = Button(this).apply {
                text = title
                isAllCaps = false
                textSize = 12f
                typeface = ThemeSystem.fontBold(this@MainActivity)
                minHeight = 0
                minimumHeight = 0
                setPadding(dp(4), dp(8), dp(4), dp(8))
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginEnd = if (idx < options.lastIndex) dp(6) else 0
                }
            }
            btns.add(Pair(code, b))
            row.addView(b)
        }
        fun refresh(sel: String) {
            btns.forEach { (c, b) ->
                val act = c == sel
                b.background = if (act) {
                    ThemeSystem.hardShadowBox(this, tokens.primary, tokens.border, tokens.shadow, 9, 2, 2)
                } else {
                    ThemeSystem.flatBox(this, tokens.inputBg, tokens.border, 9, 2)
                }
                b.setTextColor(if (act) tokens.primaryInk else tokens.text)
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

    /** Scroll-friendly Neobrutalism multiline transcript box (doesn't fight outer ScrollView) */
    private fun makeTranscriptBox(
        initialText: String,
        hintText: String,
        onChanged: (String) -> Unit
    ): EditText {
        return EditText(this).apply {
            setText(initialText)
            hint = hintText
            setTextColor(tokens.text)
            setHintTextColor(tokens.muted)
            textSize = getOutFontSize()
            typeface = ThemeSystem.fontRegular(this@MainActivity)
            setLineSpacing(dp(4).toFloat(), 1.15f)
            gravity = Gravity.TOP or Gravity.START
            minLines = 8
            maxLines = 13
            isVerticalScrollBarEnabled = true
            background = ThemeSystem.flatBox(this@MainActivity, tokens.inputBg, tokens.border, 10, 2)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE

            setOnTouchListener { v, event ->
                v.parent?.requestDisallowInterceptTouchEvent(true)
                if ((event.action and MotionEvent.ACTION_MASK) == MotionEvent.ACTION_UP) {
                    v.parent?.requestDisallowInterceptTouchEvent(false)
                }
                false
            }
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                override fun afterTextChanged(s: Editable?) {
                    onChanged(s?.toString().orEmpty())
                }
            })
        }
    }

    private fun formatWordStats(text: String): String {
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return "۰ کلمه"
        val words = trimmed.split(Regex("\\s+")).size
        return "$words کلمه · ${trimmed.length} حرف"
    }

    private fun fmtClock(sec: Double): String {
        val sTotal = sec.toLong().coerceAtLeast(0L)
        val h = sTotal / 3600
        val m = (sTotal % 3600) / 60
        val s = sTotal % 60
        return String.format(Locale.US, "%02d:%02d:%02d", h, m, s)
    }

    // =========================================================================
    // Root Screen Layout (Compact Header w/ Gear + Persistent Frame + Bottom Nav)
    // =========================================================================
    private fun buildEntireScreen() {
        window.statusBarColor = tokens.border
        window.navigationBarColor = tokens.card

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
            setBackgroundColor(tokens.bg)
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        }

        // Top Header Bar
        val headerWrap = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(12), dp(10), dp(12), dp(6))
        }
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = ThemeSystem.hardShadowBox(
                this@MainActivity, tokens.card, tokens.border, tokens.shadow, 13, 3, 4
            )
            setPadding(dp(12), dp(9), dp(12), dp(13))
        }
        val logo = ImageView(this).apply {
            setImageResource(R.drawable.ic_logo)
            layoutParams = LinearLayout.LayoutParams(dp(40), dp(40)).apply { marginEnd = dp(10) }
        }
        val titleCol = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        headerTitleTv = TextView(this).apply {
            text = if (settingsOpen) "تنظیمات و ظاهر" else "Green Voice"
            setTextColor(tokens.text)
            textSize = 17.5f
            typeface = ThemeSystem.fontExtraBold(this@MainActivity)
        }
        val subTitleTv = TextView(this).apply {
            text = "v4.3 · آفلاین صدا به متن"
            setTextColor(tokens.muted)
            textSize = 11f
            typeface = ThemeSystem.fontMedium(this@MainActivity)
        }
        titleCol.addView(headerTitleTv)
        titleCol.addView(subTitleTv)

        headerGearBtn = makeNeoButton(
            if (settingsOpen) "بازگشت ✕" else "⚙ تنظیمات",
            if (settingsOpen) tokens.danger else tokens.accent,
            if (settingsOpen) Color.parseColor("#111827") else tokens.accentInk,
            compact = true
        ) {
            if (settingsOpen) closeSettings() else openSettings()
        }

        header.addView(logo)
        header.addView(titleCol)
        header.addView(headerGearBtn)
        headerWrap.addView(header)

        // First-run Model Unpacking Banner (hidden automatically when ready)
        unpackBanner = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = ThemeSystem.flatBox(this@MainActivity, tokens.accent, tokens.border, 10, 2)
            setPadding(dp(12), dp(8), dp(12), dp(8))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { topMargin = dp(8) }
            visibility = if (modelsBannerText.isNotEmpty()) View.VISIBLE else View.GONE
        }
        unpackBannerTv = TextView(this).apply {
            text = modelsBannerText
            setTextColor(tokens.accentInk)
            textSize = 12f
            typeface = ThemeSystem.fontBold(this@MainActivity)
        }
        unpackBanner?.addView(unpackBannerTv)
        headerWrap.addView(unpackBanner)
        root.addView(headerWrap)

        // Persistent Content Frame (all 3 tabs stay alive — zero data loss on switch!)
        val contentFrame = FrameLayout(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }

        tabViews[0] = wrapScroll(buildLiveTabView())
        tabViews[1] = wrapScroll(buildFileTabView())
        tabViews[2] = wrapScroll(buildBubbleTabView())
        settingsView = wrapScroll(buildSettingsView())

        tabViews.forEach { v -> if (v != null) contentFrame.addView(v) }
        settingsView?.let { contentFrame.addView(it) }
        root.addView(contentFrame)

        // Bottom Navigation Bar (3 main tabs, easy thumb reach)
        bottomNavBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setBackgroundColor(tokens.card)
            setPadding(dp(10), dp(8), dp(10), dp(10))
            background = ThemeSystem.flatBox(this@MainActivity, tokens.card, tokens.border, 0, 2)
        }
        navBtns.clear()
        val tabsMeta = listOf("🎙 استودیو زنده", "📁 فایل و ویدیو", "🟢 دکمه شناور")
        tabsMeta.forEachIndexed { idx, label ->
            val b = Button(this).apply {
                text = label
                isAllCaps = false
                textSize = 12f
                typeface = ThemeSystem.fontBold(this@MainActivity)
                minHeight = 0
                minimumHeight = 0
                setPadding(dp(4), dp(9), dp(4), dp(9))
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginEnd = if (idx < 2) dp(7) else 0
                }
                setOnClickListener { showTab(idx) }
            }
            navBtns.add(b)
            bottomNavBar?.addView(b)
        }
        root.addView(bottomNavBar)

        setContentView(root)
        applyVisibilityState()
    }

    private fun wrapScroll(child: View): ScrollView {
        return ScrollView(this).apply {
            isFillViewport = true
            setPadding(dp(12), dp(6), dp(12), dp(12))
            clipToPadding = false
            layoutParams = FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
            addView(child)
        }
    }

    private fun showTab(idx: Int) {
        activeTab = idx
        settingsOpen = false
        applyVisibilityState()
        if (idx == 2) refreshBubbleHistoryUi()
    }

    private fun openSettings() {
        settingsOpen = true
        applyVisibilityState()
        if (cachedModelsJson.isNotEmpty()) {
            renderModelsSummary(cachedModelsJson)
        } else if (ModelManager.isReady(this)) {
            renderModelsSummary(NativeEngine.nativeListModels())
        }
    }

    private fun closeSettings() {
        settingsOpen = false
        applyVisibilityState()
    }

    private fun applyVisibilityState() {
        tabViews.forEachIndexed { i, v ->
            v?.visibility = if (!settingsOpen && i == activeTab) View.VISIBLE else View.GONE
        }
        settingsView?.visibility = if (settingsOpen) View.VISIBLE else View.GONE
        bottomNavBar?.visibility = if (settingsOpen) View.GONE else View.VISIBLE

        headerTitleTv?.text = if (settingsOpen) "تنظیمات و تم رنگی" else "Green Voice"
        headerGearBtn?.apply {
            text = if (settingsOpen) "بازگشت ✕" else "⚙ تنظیمات"
            val bg = if (settingsOpen) tokens.danger else tokens.accent
            val fg = if (settingsOpen) Color.parseColor("#111827") else tokens.accentInk
            setTextColor(fg)
            background = ThemeSystem.hardShadowBox(this@MainActivity, bg, tokens.border, tokens.shadow, 8, 2, 2)
        }

        navBtns.forEachIndexed { i, b ->
            val act = i == activeTab
            b.background = if (act) {
                ThemeSystem.hardShadowBox(this, tokens.primary, tokens.border, tokens.shadow, 10, 2, 3)
            } else {
                ThemeSystem.flatBox(this, tokens.inputBg, tokens.border, 10, 2)
            }
            b.setTextColor(if (act) tokens.primaryInk else tokens.text)
        }
    }

    private fun reapplyThemePreservingState() {
        tokens = ThemeSystem.current(this)
        buildEntireScreen()
        if (cachedModelsJson.isNotEmpty()) renderModelsSummary(cachedModelsJson)
        if (FloatingBubbleService.isRunning) {
            startService(Intent(this, FloatingBubbleService::class.java).apply {
                action = FloatingBubbleService.ACTION_REFRESH_STYLE
            })
        }
    }

    // =========================================================================
    // TAB 1: Live Studio (Action Bar ABOVE Text + 12-Bar NeoVuMeter + NeoToggleCards)
    // =========================================================================
    private fun buildLiveTabView(): View {
        val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        // Controls Card
        val ctrlCard = makeCard()
        ctrlCard.addView(makeTitle("استودیو زنده میکروفون"))
        ctrlCard.addView(makeSubtitle("ضبط و تبدیل لحظه‌ای ۱۰۰٪ آفلاین؛ مناسب یادداشت صوتی، مصاحبه و جلسه."))

        ctrlCard.addView(makeLangSelector(
            listOf("fa" to "فارسی", "en-fa" to "دوزبانه", "en" to "انگلیسی"),
            liveLang
        ) { liveLang = it })

        ctrlCard.addView(NeoToggleCard(
            this, "تشخیص گوینده (CAM++)", "تفکیک خودکار گوینده ۱ و ۲ در مکالمات",
            liveDiarize, tokens
        ) { liveDiarize = it })

        ctrlCard.addView(NeoToggleCard(
            this, "پاراگراف‌بندی خودکار", "مرتب‌سازی جملات و نقطه‌گذاری هوشمند",
            livePara, tokens
        ) { livePara = it })

        ctrlCard.addView(NeoToggleCard(
            this, "حالت سریع (Beam 1)", "پاسخ‌دهی آنی‌تر با مصرف پردازنده کمتر",
            liveFast, tokens
        ) { liveFast = it })

        val btnRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(4), 0, dp(8))
        }
        liveStartBtn = makeNeoButton("شروع شنود زنده", tokens.primary, tokens.primaryInk) {
            startLiveStudio()
        }.apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) }
        }
        liveStopBtn = makeNeoButton("توقف", tokens.danger, Color.parseColor("#111827")) {
            stopLiveStudio()
        }
        setButtonActiveStyle(liveStartBtn, !liveRunning, tokens.primary, tokens.primaryInk, "در حال شنود...", "شروع شنود زنده")
        setButtonActiveStyle(liveStopBtn, liveRunning, tokens.danger, Color.parseColor("#111827"))
        btnRow.addView(liveStartBtn)
        btnRow.addView(liveStopBtn)
        ctrlCard.addView(btnRow)

        val meterCard = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = ThemeSystem.flatBox(this@MainActivity, tokens.cardAlt, tokens.border, 10, 2)
            setPadding(dp(10), dp(8), dp(10), dp(8))
        }
        liveStatusTv = TextView(this).apply {
            text = if (liveRunning) "در حال شنود (${liveLang.uppercase()})..." else "آماده شروع شنود"
            setTextColor(tokens.text)
            textSize = 12f
            typeface = ThemeSystem.fontBold(this@MainActivity)
        }
        liveVuMeter = NeoVuMeter(this, tokens).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(34)).apply {
                topMargin = dp(4)
            }
        }
        meterCard.addView(liveStatusTv)
        meterCard.addView(liveVuMeter)
        ctrlCard.addView(meterCard)
        col.addView(ctrlCard)

        // Output Card (Sticky Action Toolbar ABOVE Transcript!)
        val outCard = makeCard()
        val headRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(6))
        }
        headRow.addView(makeTitle("خروجی متن زنده").apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            setPadding(0, 0, 0, 0)
        })
        liveCountTv = makeBadge(formatWordStats(liveTranscriptText), tokens.cardAlt, tokens.text)
        headRow.addView(liveCountTv)
        outCard.addView(headRow)

        // Action Bar ABOVE text so buttons never get lost
        val actRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(8)
            }
        }
        actRow.addView(makeNeoButton("کپی", tokens.accent, tokens.accentInk, compact = true) {
            copyToClipboard(liveTranscriptText)
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(5) } })
        actRow.addView(makeNeoButton("اشتراک", tokens.info, Color.parseColor("#0F172A"), compact = true) {
            sharePlainText(liveTranscriptText)
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(5) } })
        actRow.addView(makeNeoButton("ذخیره TXT", tokens.primary, tokens.primaryInk, compact = true) {
            saveTextWithChoice(liveTranscriptText, "green-voice-live.txt", "text/plain")
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1.15f).apply { marginEnd = dp(5) } })
        actRow.addView(makeNeoButton("پاک", tokens.danger, Color.parseColor("#111827"), compact = true) {
            liveTranscriptText = ""
            livePartialText = "پاک شد."
            liveOutEt?.setText("")
            livePartialTv?.text = livePartialText
            liveCountTv?.text = formatWordStats("")
        })
        outCard.addView(actRow)

        livePartialTv = TextView(this).apply {
            text = livePartialText
            setTextColor(tokens.muted)
            textSize = 12.5f
            typeface = ThemeSystem.fontMedium(this@MainActivity)
            background = ThemeSystem.flatBox(this@MainActivity, tokens.cardAlt, tokens.border, 8, 2)
            setPadding(dp(10), dp(7), dp(10), dp(7))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(8)
            }
        }
        outCard.addView(livePartialTv)

        liveOutEt = makeTranscriptBox(liveTranscriptText, "متن نهایی جلسات زنده اینجا نوشته می‌شود...") { updated ->
            liveTranscriptText = updated
            liveCountTv?.text = formatWordStats(updated)
        }
        outCard.addView(liveOutEt)
        col.addView(outCard)

        return col
    }

    private fun startLiveStudio() {
        if (liveRunning) return
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            requestBasicPermissions()
            return
        }
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val beam = if (liveFast) 1 else 4
        val thresh = prefs.getFloat("diarize_threshold", 0.50f)
        val hotwords = prefs.getString("hotwords", "") ?: ""

        liveRunning = true
        liveStopFlag.set(false)
        setButtonActiveStyle(liveStartBtn, false, tokens.primary, tokens.primaryInk, "در حال آماده‌سازی...", "شروع شنود زنده")
        setButtonActiveStyle(liveStopBtn, true, tokens.danger, Color.parseColor("#111827"))
        liveStatusTv?.text = "در حال بارگذاری مدل آفلاین..."

        Thread {
            try {
                val dir = ModelManager.ensureUnpacked(this)
                NativeEngine.nativeInit(dir.absolutePath)
                val err = NativeEngine.nativeLiveStart(liveLang, beam, livePara, liveDiarize, thresh, hotwords)
                if (err.isNotEmpty()) {
                    handler.post {
                        liveStatusTv?.text = "خطا: $err"
                        liveRunning = false
                        setButtonActiveStyle(liveStartBtn, true, tokens.primary, tokens.primaryInk, "در حال شنود...", "شروع شنود زنده")
                        setButtonActiveStyle(liveStopBtn, false, tokens.danger, Color.parseColor("#111827"))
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
                handler.post {
                    setButtonActiveStyle(liveStartBtn, false, tokens.primary, tokens.primaryInk, "در حال شنود...", "شروع شنود زنده")
                    liveStatusTv?.text = "در حال شنود (${liveLang.uppercase()})..."
                }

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
                            liveVuMeter?.updateLevel(lvl, true)
                            if (partial.isNotEmpty()) {
                                livePartialText = partial
                                livePartialTv?.text = partial
                            }
                            if (replace.isNotEmpty()) {
                                liveTranscriptText = replace
                                liveOutEt?.setText(replace)
                                liveOutEt?.setSelection(replace.length)
                                liveCountTv?.text = formatWordStats(replace)
                            } else if (commit.isNotEmpty()) {
                                val sep = if (liveTranscriptText.isEmpty() || commit.startsWith("\n") || liveTranscriptText.endsWith("\n")) "" else " "
                                liveTranscriptText += sep + commit
                                liveOutEt?.append(sep + commit)
                                liveCountTv?.text = formatWordStats(liveTranscriptText)
                                livePartialText = "در حال گوش دادن..."
                                livePartialTv?.text = livePartialText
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
                        val sep = if (liveTranscriptText.isEmpty() || fc.startsWith("\n") || liveTranscriptText.endsWith("\n")) "" else " "
                        liveTranscriptText += sep + fc
                        liveOutEt?.append(sep + fc)
                        liveCountTv?.text = formatWordStats(liveTranscriptText)
                    }
                    liveVuMeter?.updateLevel(0, false)
                    liveStatusTv?.text = "آماده شروع شنود"
                    liveRunning = false
                    setButtonActiveStyle(liveStartBtn, true, tokens.primary, tokens.primaryInk, "در حال شنود...", "شروع شنود زنده")
                    setButtonActiveStyle(liveStopBtn, false, tokens.danger, Color.parseColor("#111827"))
                }
            } catch (t: Throwable) {
                handler.post {
                    liveVuMeter?.updateLevel(0, false)
                    liveStatusTv?.text = "خطا: ${t.message}"
                    liveRunning = false
                    setButtonActiveStyle(liveStartBtn, true, tokens.primary, tokens.primaryInk, "در حال شنود...", "شروع شنود زنده")
                    setButtonActiveStyle(liveStopBtn, false, tokens.danger, Color.parseColor("#111827"))
                }
            }
        }.start()
    }

    private fun stopLiveStudio() {
        liveStopFlag.set(true)
        liveStatusTv?.text = "در حال نهایی‌سازی متن..."
    }

    // =========================================================================
    // TAB 2: File, Video & Telegram Share (2-Stage Striped NeoProgressBar + Instant Cancel + Top Toolbar)
    // =========================================================================
    private fun buildFileTabView(): View {
        val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        // Controls Card
        val ctrlCard = makeCard()
        ctrlCard.addView(makeTitle("تبدیل فایل صوتی، ویدیویی و ویس تلگرام"))
        ctrlCard.addView(makeSubtitle("فایل را انتخاب کنید یا مستقیم از تلگرام و واتساپ روی Green Voice به اشتراک (Share) بگذارید."))

        val pickBtn = makeNeoButton("📂 انتخاب فایل صوتی یا ویدیویی", tokens.accent, tokens.accentInk) {
            pickFileLauncher.launch(arrayOf("audio/*", "video/*", "application/ogg"))
        }.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(8)
            }
        }
        ctrlCard.addView(pickBtn)

        fileNameTv = TextView(this).apply {
            text = if (pickedName.isNotEmpty()) "فایل انتخاب‌شده: $pickedName" else "هنوز فایلی انتخاب نشده است"
            setTextColor(tokens.text)
            textSize = 12.5f
            typeface = ThemeSystem.fontBold(this@MainActivity)
            background = ThemeSystem.flatBox(this@MainActivity, tokens.cardAlt, tokens.border, 8, 2)
            setPadding(dp(10), dp(8), dp(10), dp(8))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(10)
            }
        }
        ctrlCard.addView(fileNameTv)

        ctrlCard.addView(makeLangSelector(
            listOf("fa" to "فارسی", "en-fa" to "دوزبانه", "en" to "انگلیسی", "auto" to "خودکار"),
            fileLang
        ) { fileLang = it })

        ctrlCard.addView(NeoToggleCard(
            this, "تشخیص گوینده (CAM++)", "مناسب مصاحبه، پادکست و جلسات چندنفره",
            fileDiarize, tokens
        ) { fileDiarize = it })

        ctrlCard.addView(NeoToggleCard(
            this, "پاراگراف‌بندی خودکار", "افزودن خودکار پاراگراف و علائم نگارشی",
            filePara, tokens
        ) { filePara = it })

        ctrlCard.addView(NeoToggleCard(
            this, "حالت توربو (Beam 1)", "تبدیل سریع‌تر برای فایل‌های چندساعته",
            fileFast, tokens
        ) { fileFast = it })

        val btnRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(4), 0, dp(10))
        }
        fileStartBtn = makeNeoButton("شروع تبدیل فایل", tokens.primary, tokens.primaryInk) {
            startFileTranscribe()
        }.apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) }
        }
        fileCancelBtn = makeNeoButton("توقف", tokens.danger, Color.parseColor("#111827")) {
            cancelFileTranscribe()
        }
        setButtonActiveStyle(fileStartBtn, !fileStageRunning, tokens.primary, tokens.primaryInk, "در حال پردازش...", "شروع تبدیل فایل")
        setButtonActiveStyle(fileCancelBtn, fileStageRunning, tokens.danger, Color.parseColor("#111827"))
        btnRow.addView(fileStartBtn)
        btnRow.addView(fileCancelBtn)
        ctrlCard.addView(btnRow)

        // Beautiful 2-Stage Neobrutalism Progress Card
        val progCard = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = ThemeSystem.flatBox(this@MainActivity, tokens.cardAlt, tokens.border, 10, 2)
            setPadding(dp(11), dp(10), dp(11), dp(10))
        }
        val progTop = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(8)
            }
        }
        fileStatusTv = TextView(this).apply {
            text = fileStageLabel
            setTextColor(tokens.text)
            textSize = 12f
            typeface = ThemeSystem.fontBold(this@MainActivity)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        fileStageBadgeTv = makeBadge(if (fileStageRunning) "فعال" else "آماده", tokens.accent, tokens.accentInk)
        progTop.addView(fileStatusTv)
        progTop.addView(fileStageBadgeTv)
        progCard.addView(progTop)

        fileNeoBar = NeoProgressBar(this, tokens).apply {
            setProgressState(fileProgressPct)
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(32)).apply {
                bottomMargin = dp(6)
            }
        }
        progCard.addView(fileNeoBar)

        fileMetaTv = TextView(this).apply {
            text = fileMetaStats
            setTextColor(tokens.muted)
            textSize = 11f
            typeface = ThemeSystem.fontMedium(this@MainActivity)
        }
        progCard.addView(fileMetaTv)
        ctrlCard.addView(progCard)
        col.addView(ctrlCard)

        // Output Card (Sticky Action Toolbar ABOVE Transcript!)
        val outCard = makeCard()
        val headRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(6))
        }
        headRow.addView(makeTitle("متن استخراج‌شده").apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            setPadding(0, 0, 0, 0)
        })
        fileCountTv = makeBadge(formatWordStats(fileTranscriptText), tokens.cardAlt, tokens.text)
        headRow.addView(fileCountTv)
        outCard.addView(headRow)

        val expRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(8)
            }
        }
        expRow.addView(makeNeoButton("کپی", tokens.accent, tokens.accentInk, compact = true) {
            copyToClipboard(fileTranscriptText)
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.9f).apply { marginEnd = dp(5) } })

        expRow.addView(makeNeoButton("اشتراک", tokens.info, Color.parseColor("#0F172A"), compact = true) {
            sharePlainText(fileTranscriptText)
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.95f).apply { marginEnd = dp(5) } })

        expRow.addView(makeNeoButton("ذخیره TXT", tokens.primary, tokens.primaryInk, compact = true) {
            val base = pickedName.substringBeforeLast('.').ifBlank { "green-voice" }
            saveTextWithChoice(fileTranscriptText, "$base.txt", "text/plain")
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1.15f).apply { marginEnd = dp(5) } })

        fileSrtBtn = makeNeoButton("زیرنویس SRT", tokens.cardAlt, tokens.text, compact = true) {
            val srt = NativeEngine.nativeGetFileSrt()
            if (srt.isBlank()) {
                toast("ابتدا یک فایل را تبدیل کنید")
                return@makeNeoButton
            }
            val base = pickedName.substringBeforeLast('.').ifBlank { "green-voice" }
            saveTextWithChoice(srt, "$base.srt", "application/x-subrip")
        }.apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1.15f)
        }
        expRow.addView(fileSrtBtn)
        outCard.addView(expRow)

        fileOutEt = makeTranscriptBox(fileTranscriptText, "متن فایل صوتی یا ویدیویی به‌صورت زنده اینجا ظاهر می‌شود...") { updated ->
            fileTranscriptText = updated
            fileCountTv?.text = formatWordStats(updated)
        }
        outCard.addView(fileOutEt)
        col.addView(outCard)

        return col
    }

    private fun startFileTranscribe() {
        if (fileStageRunning) return
        val uri = pickedUri ?: run { toast("ابتدا یک فایل صوتی یا ویدیویی انتخاب کنید"); return }
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val beam = if (fileFast) 1 else 4
        val thresh = prefs.getFloat("diarize_threshold", 0.50f)
        val hotwords = prefs.getString("hotwords", "") ?: ""

        fileStageRunning = true
        fileDecodeCancel.set(false)
        fileTranscriptText = ""
        fileByteOffset = 0
        fileHasSrt = false
        fileProgressPct = 0f
        fileStageLabel = "مرحله ۱ از ۲: استخراج صدای فایل..."
        fileMetaStats = "در حال خواندن جریان صوتی با MediaCodec..."

        setButtonActiveStyle(fileStartBtn, false, tokens.primary, tokens.primaryInk, "در حال استخراج صدا...", "شروع تبدیل فایل")
        setButtonActiveStyle(fileCancelBtn, true, tokens.danger, Color.parseColor("#111827"))
        fileOutEt?.setText("")
        fileCountTv?.text = formatWordStats("")
        fileStageBadgeTv?.text = "مرحله ۱/۲"
        fileStatusTv?.text = fileStageLabel
        fileMetaTv?.text = fileMetaStats
        fileNeoBar?.setProgressState(0f, indeterminate = true, label = "استخراج صدا...")

        Thread {
            try {
                val dir = ModelManager.ensureUnpacked(this)
                NativeEngine.nativeInit(dir.absolutePath)

                // Stage 1: Native Android MediaCodec decoding with live progress + instant cancellation
                val (file, isRaw) = AudioFileDecoder.prepareForEngine(this, uri, fileDecodeCancel) { pct, decSec, totSec ->
                    handler.post {
                        if (!fileStageRunning) return@post
                        fileProgressPct = pct.toFloat()
                        val hasDur = totSec > 0.1
                        fileStageLabel = "مرحله ۱ از ۲: استخراج صدا از فایل..."
                        fileStatusTv?.text = fileStageLabel
                        fileNeoBar?.setProgressState(
                            if (hasDur) pct.toFloat() else 100f,
                            indeterminate = !hasDur,
                            label = if (hasDur) "استخراج $pct%" else "استخراج ${fmtClock(decSec)}"
                        )
                        fileMetaStats = if (hasDur) {
                            "${fmtClock(decSec)} / ${fmtClock(totSec)} · آماده‌سازی برای موتور آفلاین"
                        } else {
                            "استخراج‌شده: ${fmtClock(decSec)}"
                        }
                        fileMetaTv?.text = fileMetaStats
                    }
                }

                if (fileDecodeCancel.get()) {
                    file.delete()
                    throw CancellationException("متوقف شد")
                }

                // Stage 2: Pure-Rust offline ASR + CAM++ diarization with Delta streaming
                handler.post {
                    setButtonActiveStyle(fileStartBtn, false, tokens.primary, tokens.primaryInk, "در حال تبدیل به متن...", "شروع تبدیل فایل")
                    fileStageBadgeTv?.text = "مرحله ۲/۲"
                    fileStageLabel = "مرحله ۲ از ۲: تبدیل گفتار به متن..."
                    fileStatusTv?.text = fileStageLabel
                    fileNeoBar?.setProgressState(0f, indeterminate = false, label = "0%")
                }

                val err = NativeEngine.nativeStartFileJob(
                    file.absolutePath, isRaw, true, fileLang, beam, filePara, fileDiarize, thresh, hotwords
                )
                if (err.isNotEmpty()) {
                    file.delete()
                    handler.post { finishFileUiWithError(err) }
                    return@Thread
                }

                filePolling = true
                handler.post { pollFileStateDelta() }
            } catch (_: CancellationException) {
                handler.post { finishFileUiCancelled() }
            } catch (t: Throwable) {
                handler.post { finishFileUiWithError("خطا در خواندن فایل: ${t.message}") }
            }
        }.start()
    }

    private fun cancelFileTranscribe() {
        fileDecodeCancel.set(true)
        NativeEngine.nativeCancelFileJob()
        fileStatusTv?.text = "در حال توقف عملیات..."
        setButtonActiveStyle(fileCancelBtn, false, tokens.danger, Color.parseColor("#111827"), "در حال توقف...", "توقف")
    }

    private fun finishFileUiCancelled() {
        filePolling = false
        fileStageRunning = false
        fileStageBadgeTv?.text = "متوقف"
        fileStageLabel = "تبدیل فایل متوقف شد"
        fileStatusTv?.text = fileStageLabel
        fileNeoBar?.setProgressState(fileProgressPct, indeterminate = false, label = "متوقف شد")
        setButtonActiveStyle(fileStartBtn, true, tokens.primary, tokens.primaryInk, "در حال پردازش...", "شروع تبدیل فایل")
        setButtonActiveStyle(fileCancelBtn, false, tokens.danger, Color.parseColor("#111827"), "توقف", "توقف")
        toast("عملیات متوقف شد")
    }

    private fun finishFileUiWithError(msg: String) {
        filePolling = false
        fileStageRunning = false
        fileStageBadgeTv?.text = "خطا"
        fileStageLabel = msg
        fileStatusTv?.text = msg
        fileNeoBar?.setProgressState(0f, indeterminate = false, label = "خطا")
        setButtonActiveStyle(fileStartBtn, true, tokens.primary, tokens.primaryInk, "در حال پردازش...", "شروع تبدیل فایل")
        setButtonActiveStyle(fileCancelBtn, false, tokens.danger, Color.parseColor("#111827"), "توقف", "توقف")
    }

    private fun pollFileStateDelta() {
        if (!filePolling) return
        try {
            val st = JSONObject(NativeEngine.nativeGetFileStateDelta(fileByteOffset))
            val running = st.optBoolean("running", false)
            val done = st.optBoolean("done", false)
            val cancelled = st.optBoolean("cancelled", false)
            val pct = st.optDouble("progress", 0.0).toFloat().coerceIn(0f, 100f)
            val phase = st.optString("phase", "")
            val posSec = st.optDouble("pos_sec", 0.0)
            val durSec = st.optDouble("dur_sec", 0.0)
            val rtf = st.optDouble("rtf", 0.0)
            val lang = st.optString("active_lang", "")
            val err = st.optString("error", "")
            val delta = st.optString("delta", "")
            val totalLen = st.optInt("total_len", fileByteOffset)
            fileHasSrt = st.optBoolean("has_srt", false)

            if (delta.isNotEmpty()) {
                fileTranscriptText += delta
                fileByteOffset = totalLen
                fileOutEt?.append(delta)
                fileCountTv?.text = formatWordStats(fileTranscriptText)
            }

            fileProgressPct = pct
            val speedStr = if (rtf > 0.1) " · سرعت ${String.format(Locale.US, "%.1f", rtf)}×" else ""
            val durStr = if (durSec > 0.1) "${fmtClock(posSec)} / ${fmtClock(durSec)}" else fmtClock(posSec)
            fileMetaStats = "$durStr$speedStr${if (lang.isNotEmpty()) " · $lang" else ""}"
            fileMetaTv?.text = fileMetaStats

            if (err.isNotEmpty()) {
                finishFileUiWithError("خطا: $err")
                return
            }

            fileStageLabel = if (running) "مرحله ۲ از ۲: $phase" else phase
            fileStatusTv?.text = fileStageLabel
            fileNeoBar?.setProgressState(pct, indeterminate = false, label = "${pct.toInt()}%")

            if (running) {
                handler.postDelayed({ pollFileStateDelta() }, 280L)
            } else {
                filePolling = false
                fileStageRunning = false
                setButtonActiveStyle(fileStartBtn, true, tokens.primary, tokens.primaryInk, "در حال پردازش...", "شروع تبدیل فایل")
                setButtonActiveStyle(fileCancelBtn, false, tokens.danger, Color.parseColor("#111827"), "توقف", "توقف")
                if (cancelled) {
                    fileStageBadgeTv?.text = "متوقف"
                } else if (done) {
                    fileStageBadgeTv?.text = "تکمیل ✓"
                    fileNeoBar?.setProgressState(100f, indeterminate = false, label = "۱۰۰% کامل شد")
                    toast("تبدیل فایل با موفقیت کامل شد")
                }
            }
        } catch (_: Throwable) {
            filePolling = false
            fileStageRunning = false
            setButtonActiveStyle(fileStartBtn, true, tokens.primary, tokens.primaryInk, "در حال پردازش...", "شروع تبدیل فایل")
            setButtonActiveStyle(fileCancelBtn, false, tokens.danger, Color.parseColor("#111827"), "توقف", "توقف")
        }
    }

    // =========================================================================
    // TAB 3: Floating Bubble & Notification Control
    // =========================================================================
    private fun buildBubbleTabView(): View {
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val curLang = prefs.getString("bubble_lang", "fa") ?: "fa"
        val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        val card = makeCard()
        card.addView(makeTitle("دکمه شناور روی صفحه (بدون تغییر کیبورد)"))
        card.addView(makeSubtitle("دکمه شناور روی تلگرام، واتساپ و هر اپ دیگری می‌ماند. با لمس اول ضبط می‌شود و با لمس دوم متن کاملاً آفلاین آماده و خودکار کپی می‌شود."))

        card.addView(makeLangSelector(
            listOf("fa" to "فارسی", "en-fa" to "دوزبانه", "en" to "انگلیسی"),
            curLang
        ) {
            prefs.edit().putString("bubble_lang", it).apply()
            if (FloatingBubbleService.isRunning) {
                startService(Intent(this, FloatingBubbleService::class.java).apply {
                    action = FloatingBubbleService.ACTION_REFRESH_STYLE
                })
            }
        })

        card.addView(NeoToggleCard(
            this,
            "حالت فوق‌سریع دکمه شناور (Beam 1)",
            "آماده‌سازی سریع‌تر متن بلافاصله پس از پایان صحبت",
            prefs.getBoolean("bubble_fast", false),
            tokens
        ) { checked ->
            prefs.edit().putBoolean("bubble_fast", checked).apply()
        })

        val btnRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(6), 0, dp(10))
        }
        btnRow.addView(makeNeoButton("فعال‌سازی دکمه شناور", tokens.primary, tokens.primaryInk) {
            if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                requestBasicPermissions()
                return@makeNeoButton
            }
            if (!Settings.canDrawOverlays(this)) {
                toast("اجازه «نمایش روی برنامه‌ها» (Display over other apps) را فعال کنید")
                startActivity(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName")))
                return@makeNeoButton
            }
            val i = Intent(this, FloatingBubbleService::class.java).apply { action = FloatingBubbleService.ACTION_START }
            ContextCompat.startForegroundService(this, i)
            toast("دکمه شناور فعال شد")
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) } })

        btnRow.addView(makeNeoButton("بستن", tokens.danger, Color.parseColor("#111827")) {
            startService(Intent(this, FloatingBubbleService::class.java).apply { action = FloatingBubbleService.ACTION_STOP })
            toast("دکمه شناور بسته شد")
        })
        card.addView(btnRow)

        card.addView(makeNeoButton("بازنشانی مکان دکمه شناور", tokens.cardAlt, tokens.text, compact = true) {
            prefs.edit().remove("bubble_x").remove("bubble_y").apply()
            if (FloatingBubbleService.isRunning) {
                startService(Intent(this, FloatingBubbleService::class.java).apply { action = FloatingBubbleService.ACTION_RESET_POS })
            }
            toast("مکان دکمه شناور به حالت پیش‌فرض برگشت")
        }.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(8)
            }
        })
        card.addView(makeSubtitle("نکته: از نوار ابزار بالای گوشی (Quick Settings) هم می‌توانید کاشی «Green Voice» را اضافه کنید."))
        col.addView(card)

        // Bubble History Card
        val histCard = makeCard()
        val hRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(8))
        }
        hRow.addView(makeTitle("تاریخچه دکمه شناور").apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            setPadding(0, 0, 0, 0)
        })
        hRow.addView(makeNeoButton("کپی آخرین", tokens.accent, tokens.accentInk, compact = true) {
            val last = prefs.getString("bubble_last_text", "").orEmpty()
            if (last.isBlank()) toast("متنی در تاریخچه نیست") else copyToClipboard(last)
        }.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                marginEnd = dp(6)
            }
        })
        hRow.addView(makeNeoButton("پاک کردن", tokens.danger, Color.parseColor("#111827"), compact = true) {
            prefs.edit().remove("bubble_history").remove("bubble_last_text").apply()
            refreshBubbleHistoryUi()
        })
        histCard.addView(hRow)

        bubbleHistoryTv = TextView(this).apply {
            setTextColor(tokens.text)
            textSize = 13f
            typeface = ThemeSystem.fontRegular(this@MainActivity)
            setLineSpacing(dp(4).toFloat(), 1.15f)
            background = ThemeSystem.flatBox(this@MainActivity, tokens.cardAlt, tokens.border, 10, 2)
            setPadding(dp(12), dp(10), dp(12), dp(10))
        }
        histCard.addView(bubbleHistoryTv)
        col.addView(histCard)
        refreshBubbleHistoryUi()

        return col
    }

    private fun refreshBubbleHistoryUi() {
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val raw = prefs.getString("bubble_history", "").orEmpty()
        bubbleHistoryTv?.text = raw.ifBlank { "هنوز متنی با دکمه شناور ضبط نشده است." }
    }

    // =========================================================================
    // SETTINGS SCREEN (Opened from Gear Icon: Light/Dark + 5 Palettes + Save Mode + Hotwords + Models)
    // =========================================================================
    private fun buildSettingsView(): View {
        val prefs = getSharedPreferences("gv_prefs", MODE_PRIVATE)
        val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        // 1. Appearance & 5x2 Theme Palettes Card
        val themeCard = makeCard()
        themeCard.addView(makeTitle("ظاهر و پالت رنگی"))
        themeCard.addView(makeSubtitle("حالت روشن یا تاریک و یکی از ۵ پالت رنگی نئوبروتالیسم را انتخاب کنید."))

        themeCard.addView(NeoToggleCard(
            this,
            "حالت تاریک (Dark Mode)",
            "کنتراست راحت‌تر در نور کم و شب",
            prefs.getBoolean("dark_mode", false),
            tokens
        ) { isDark ->
            prefs.edit().putBoolean("dark_mode", isDark).apply()
            reapplyThemePreservingState()
        })

        val curScheme = prefs.getString("color_scheme", "emerald") ?: "emerald"
        val palGrid = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(4), 0, dp(8))
        }
        ThemeSystem.PALETTES.forEach { pal ->
            val selected = pal.id == curScheme
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = if (selected) {
                    ThemeSystem.hardShadowBox(this@MainActivity, tokens.cardAlt, tokens.border, tokens.shadow, 10, 2, 2)
                } else {
                    ThemeSystem.flatBox(this@MainActivity, tokens.inputBg, tokens.border, 10, 2)
                }
                setPadding(dp(12), dp(9), dp(12), dp(9))
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(7)
                }
                setOnClickListener {
                    prefs.edit().putString("color_scheme", pal.id).apply()
                    reapplyThemePreservingState()
                }
            }
            val dot1 = View(this).apply {
                layoutParams = LinearLayout.LayoutParams(dp(22), dp(22)).apply { marginEnd = dp(6) }
                background = GradientDrawable().apply {
                    shape = GradientDrawable.OVAL
                    setColor(pal.swatch)
                    setStroke(dp(2), tokens.border)
                }
            }
            val dot2 = View(this).apply {
                layoutParams = LinearLayout.LayoutParams(dp(16), dp(16)).apply { marginEnd = dp(10) }
                background = GradientDrawable().apply {
                    shape = GradientDrawable.OVAL
                    setColor(pal.accentSwatch)
                    setStroke(dp(2), tokens.border)
                }
            }
            val nameTv = TextView(this).apply {
                text = pal.nameFa
                setTextColor(tokens.text)
                textSize = 13.5f
                typeface = ThemeSystem.fontBold(this@MainActivity)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            row.addView(dot1)
            row.addView(dot2)
            row.addView(nameTv)
            if (selected) {
                row.addView(makeBadge("فعال ✓", tokens.primary, tokens.primaryInk))
            }
            palGrid.addView(row)
        }
        themeCard.addView(palGrid)

        // Output Font Size Slider
        val curFont = prefs.getInt("font_size", 15)
        val fontLbl = TextView(this).apply {
            text = "اندازه فونت کادر متن: $curFont"
            setTextColor(tokens.text)
            textSize = 13f
            typeface = ThemeSystem.fontBold(this@MainActivity)
        }
        val fontSeek = SeekBar(this).apply {
            max = 8
            progress = (curFont - 12).coerceIn(0, 8)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(sb: SeekBar?, p: Int, fromUser: Boolean) {
                    val sz = 12 + p
                    fontLbl.text = "اندازه فونت کادر متن: $sz"
                    prefs.edit().putInt("font_size", sz).apply()
                    liveOutEt?.textSize = sz.toFloat()
                    fileOutEt?.textSize = sz.toFloat()
                }
                override fun onStartTrackingTouch(sb: SeekBar?) {}
                override fun onStopTrackingTouch(sb: SeekBar?) {}
            })
        }
        themeCard.addView(fontLbl)
        themeCard.addView(fontSeek)
        col.addView(themeCard)

        // 2. Save Location Preference Card
        val saveCard = makeCard()
        saveCard.addView(makeTitle("نحوه ذخیره فایل‌های متنی و زیرنویس"))
        saveCard.addView(makeSubtitle("تعیین کنید موقع زدن دکمه «ذخیره TXT / SRT» محل ذخیره پرسیده شود یا مستقیم ذخیره گردد."))
        val saveMode = prefs.getString("save_mode", "ask") ?: "ask"
        saveCard.addView(makeLangSelector(
            listOf("ask" to "هر بار بپرسد", "downloads" to "سریع در Downloads"),
            saveMode
        ) { mode ->
            prefs.edit().putString("save_mode", mode).apply()
            toast(if (mode == "ask") "هر بار گزینه انتخاب محل ذخیره نمایش داده می‌شود" else "ذخیره سریع در Downloads/GreenVoice فعال شد")
        })
        col.addView(saveCard)

        // 3. Speaker Diarization & Hotwords Card
        val asrCard = makeCard()
        asrCard.addView(makeTitle("تنظیمات موتور و کلیدواژه‌ها"))

        val threshVal = prefs.getFloat("diarize_threshold", 0.50f)
        val thLbl = TextView(this).apply {
            text = "حساسیت تفکیک گوینده (CAM++): ${String.format(Locale.US, "%.2f", threshVal)}"
            setTextColor(tokens.text)
            textSize = 13f
            typeface = ThemeSystem.fontBold(this@MainActivity)
        }
        val seek = SeekBar(this).apply {
            max = 35
            progress = ((threshVal - 0.35f) * 100f).toInt().coerceIn(0, 35)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(sb: SeekBar?, p: Int, fromUser: Boolean) {
                    val v = 0.35f + p / 100f
                    thLbl.text = "حساسیت تفکیک گوینده (CAM++): ${String.format(Locale.US, "%.2f", v)}"
                    prefs.edit().putFloat("diarize_threshold", v).apply()
                }
                override fun onStartTrackingTouch(sb: SeekBar?) {}
                override fun onStopTrackingTouch(sb: SeekBar?) {}
            })
        }
        asrCard.addView(thLbl)
        asrCard.addView(seek)
        asrCard.addView(makeSubtitle("عدد کمتر = ادغام بیشتر گویندگان | عدد بیشتر = جداسازی حساس‌تر"))

        asrCard.addView(makeTitle("کلیدواژه‌های اختصاصی (Hotwords)"))
        asrCard.addView(makeSubtitle("اسامی خاص یا اصطلاحات فنی را با ویرگول جدا کنید تا دقت تشخیص آن‌ها بالا برود:"))
        val hotEt = EditText(this).apply {
            setText(prefs.getString("hotwords", "گرین ویس، تلگرام، Rust"))
            setTextColor(tokens.text)
            textSize = 13.5f
            typeface = ThemeSystem.fontRegular(this@MainActivity)
            background = ThemeSystem.flatBox(this@MainActivity, tokens.inputBg, tokens.border, 9, 2)
            setPadding(dp(10), dp(9), dp(10), dp(9))
        }
        asrCard.addView(hotEt)
        asrCard.addView(makeNeoButton("ذخیره کلیدواژه‌ها", tokens.primary, tokens.primaryInk) {
            prefs.edit().putString("hotwords", hotEt.text.toString()).apply()
            toast("کلیدواژه‌ها ذخیره شد")
        }.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
            }
        })
        col.addView(asrCard)

        // 4. Bundled Offline Models Status Card
        val mCard = makeCard(alt = true)
        mCard.addView(makeTitle("مدل‌های آفلاین داخلی (All-in-One)"))
        modelsStatusTv = TextView(this).apply {
            text = "در حال بررسی..."
            setTextColor(tokens.text)
            textSize = 12.5f
            typeface = ThemeSystem.fontRegular(this@MainActivity)
            setLineSpacing(dp(3).toFloat(), 1.1f)
        }
        mCard.addView(modelsStatusTv)
        col.addView(mCard)

        // 5. Creator & Telegram GreenTunnel Card
        val cCard = makeCard()
        cCard.addView(makeNeoButton("✈ کانال تلگرام GreenTunnel", Color.parseColor("#229ED9"), Color.WHITE) {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://t.me/GreenTunnel")))
        }.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(8)
            }
        })
        cCard.addView(TextView(this).apply {
            text = "Created by Javad"
            gravity = Gravity.CENTER
            setTextColor(tokens.muted)
            textSize = 12f
            typeface = ThemeSystem.fontBold(this@MainActivity)
        })
        col.addView(cCard)

        return col
    }

    // =========================================================================
    // Smart Save (Ask Location / Quick Save to Downloads/GreenVoice) & Share
    // =========================================================================
    private fun saveTextWithChoice(content: String, suggestedName: String, mime: String) {
        if (content.isBlank()) {
            toast("متنی برای ذخیره وجود ندارد")
            return
        }
        val mode = getSharedPreferences("gv_prefs", MODE_PRIVATE).getString("save_mode", "ask") ?: "ask"
        if (mode == "downloads" && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            saveDirectlyToDownloads(content, suggestedName, mime)
            return
        }

        val options = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            arrayOf(
                "انتخاب پوشه و نام فایل دلخواه...",
                "ذخیره سریع در Downloads/GreenVoice"
            )
        } else {
            arrayOf("انتخاب پوشه و نام فایل دلخواه...")
        }

        AlertDialog.Builder(this)
            .setTitle("محل ذخیره فایل ($suggestedName)")
            .setItems(options) { _, which ->
                if (which == 0) {
                    pendingExportContent = content
                    pendingExportMime = mime
                    saveDocLauncher.launch(suggestedName)
                } else {
                    saveDirectlyToDownloads(content, suggestedName, mime)
                }
            }
            .setNegativeButton("انصراف", null)
            .show()
    }

    private fun saveDirectlyToDownloads(content: String, suggestedName: String, mime: String) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            pendingExportContent = content
            saveDocLauncher.launch(suggestedName)
            return
        }
        try {
            val stamp = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date())
            val ext = suggestedName.substringAfterLast('.', "txt")
            val stem = suggestedName.substringBeforeLast('.').ifBlank { "green-voice" }
            val finalName = "${stem}_${stamp}.$ext"

            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, finalName)
                put(MediaStore.Downloads.MIME_TYPE, mime)
                put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/GreenVoice")
            }
            val uri = contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                ?: throw IllegalStateException("ایجاد فایل در Downloads ممکن نشد")
            contentResolver.openOutputStream(uri)?.use { os ->
                OutputStreamWriter(os, Charsets.UTF_8).use { w -> w.write(content) }
            }
            toast("ذخیره شد: Downloads/GreenVoice/$finalName")
        } catch (e: Throwable) {
            toast("خطا در ذخیره: ${e.message}")
        }
    }

    private fun sharePlainText(text: String) {
        if (text.isBlank()) {
            toast("متنی برای اشتراک‌گذاری وجود ندارد")
            return
        }
        val i = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_TEXT, text)
        }
        startActivity(Intent.createChooser(i, "اشتراک‌گذاری متن Green Voice"))
    }

    private fun copyToClipboard(text: String) {
        if (text.isBlank()) {
            toast("متنی برای کپی وجود ندارد")
            return
        }
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("Green Voice", text))
        toast("متن در کلیپ‌بورد کپی شد")
    }

    private fun toast(msg: String) {
        Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
    }
}