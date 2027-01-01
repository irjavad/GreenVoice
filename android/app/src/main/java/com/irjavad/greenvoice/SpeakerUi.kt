package com.irjavad.greenvoice

import android.Manifest
import android.app.Dialog
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView
import android.widget.Toast
import androidx.core.content.ContextCompat
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs

object SpeakerUi {

    private fun dp(ctx: Context, v: Int): Int = ThemeSystem.dp(ctx, v)

    private fun makeBtn(
        ctx: Context,
        tokens: GvTokens,
        label: String,
        bg: Int,
        fg: Int,
        compact: Boolean = false,
        onClick: () -> Unit
    ): Button = Button(ctx).apply {
        text = label
        isAllCaps = false
        setTextColor(fg)
        textSize = if (compact) 11.5f else 13f
        typeface = ThemeSystem.fontBold(ctx)
        background = ThemeSystem.hardShadowBox(
            ctx, bg, tokens.border, tokens.shadow,
            radiusDp = if (compact) 8 else 10,
            borderDp = 2,
            shadowDp = if (compact) 2 else 3
        )
        minHeight = 0; minimumHeight = 0; minWidth = 0; minimumWidth = 0
        setPadding(
            dp(ctx, if (compact) 10 else 13),
            dp(ctx, if (compact) 7 else 9),
            dp(ctx, if (compact) 10 else 13),
            dp(ctx, if (compact) 7 else 9)
        )
        setOnClickListener { onClick() }
    }

    private fun makeBadge(ctx: Context, tokens: GvTokens, label: String, bg: Int, fg: Int): TextView =
        TextView(ctx).apply {
            text = label
            setTextColor(fg)
            textSize = 10.5f
            typeface = ThemeSystem.fontBold(ctx)
            background = ThemeSystem.flatBox(ctx, bg, tokens.border, 7, 2)
            setPadding(dp(ctx, 8), dp(ctx, 2), dp(ctx, 8), dp(ctx, 2))
        }

    private fun createDialog(ctx: Context): Dialog = Dialog(ctx).apply {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        window?.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
        setOnShowListener {
            val w = (ctx.resources.displayMetrics.widthPixels * 0.93).toInt()
            window?.setLayout(w, ViewGroup.LayoutParams.WRAP_CONTENT)
        }
    }

    fun lockSensitivityLabel(v: Float): String {
        val tag = when {
            v <= 0.42f -> "منعطف"
            v >= 0.56f -> "سخت‌گیر"
            else -> "متعادل"
        }
        return "$tag (${String.format(Locale.US, "%.2f", v)})"
    }

    // =========================================================================
    // 1. 5-Second Voiceprint Enrollment Dialog ("صدای من" / "استاد")
    // =========================================================================
    fun showEnrollDialog(
        ctx: Context,
        tokens: GvTokens,
        onEnrolled: (VoiceprintItem) -> Unit
    ) {
        if (ContextCompat.checkSelfPermission(ctx, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            Toast.makeText(ctx, "ابتدا دسترسی میکروفون را بدهید", Toast.LENGTH_SHORT).show()
            return
        }
        val dlg = createDialog(ctx)
        val mainHandler = Handler(Looper.getMainLooper())
        val cancelled = AtomicBoolean(false)
        var recording = false

        val shell = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
            background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 14, 3, 5)
            setPadding(dp(ctx, 16), dp(ctx, 14), dp(ctx, 16), dp(ctx, 18))
        }

        val head = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(ctx, 8))
        }
        head.addView(TextView(ctx).apply {
            text = "🎙 ثبت پروفایل صدا (۵ ثانیه)"
            setTextColor(tokens.text)
            textSize = 15.5f
            typeface = ThemeSystem.fontExtraBold(ctx)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        val closeBtn = makeBtn(ctx, tokens, "✕", tokens.inputBg, tokens.text, compact = true) {
            cancelled.set(true)
            dlg.dismiss()
        }
        head.addView(closeBtn)
        shell.addView(head)

        shell.addView(TextView(ctx).apply {
            text = "نام پروفایل (مثلاً «صدای من» یا «استاد») را بنویسید، روی شروع بزنید و ۵ ثانیه با لحن عادی و واضح صحبت کنید:"
            setTextColor(tokens.muted)
            textSize = 12f
            typeface = ThemeSystem.fontRegular(ctx)
            setLineSpacing(dp(ctx, 2).toFloat(), 1.15f)
            setPadding(0, 0, 0, dp(ctx, 10))
        })

        val nameEt = EditText(ctx).apply {
            setText("صدای من")
            hint = "مثلاً: صدای من"
            isSingleLine = true
            setTextColor(tokens.text)
            setHintTextColor(tokens.muted)
            textSize = 13.5f
            typeface = ThemeSystem.fontBold(ctx)
            background = ThemeSystem.flatBox(ctx, tokens.inputBg, tokens.border, 9, 2)
            setPadding(dp(ctx, 11), dp(ctx, 9), dp(ctx, 11), dp(ctx, 9))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 10)
            }
        }
        shell.addView(nameEt)

        val meterBox = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            background = ThemeSystem.flatBox(ctx, tokens.cardAlt, tokens.border, 10, 2)
            setPadding(dp(ctx, 10), dp(ctx, 8), dp(ctx, 10), dp(ctx, 8))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 12)
            }
        }
        val statusTv = TextView(ctx).apply {
            text = "آماده ضبط نمونه ۵ ثانیه‌ای"
            setTextColor(tokens.text)
            textSize = 12f
            typeface = ThemeSystem.fontBold(ctx)
            setPadding(0, 0, 0, dp(ctx, 6))
        }
        val vu = NeoVuMeter(ctx, tokens).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(ctx, 30)).apply {
                bottomMargin = dp(ctx, 7)
            }
        }
        val prog = NeoProgressBar(ctx, tokens).apply {
            setProgressState(0f, false, "00:05")
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(ctx, 28))
        }
        meterBox.addView(statusTv)
        meterBox.addView(vu)
        meterBox.addView(prog)
        shell.addView(meterBox)

        lateinit var startBtn: Button
        startBtn = makeBtn(ctx, tokens, "🎙 شروع ضبط ۵ ثانیه‌ای", tokens.primary, tokens.primaryInk) {
            if (recording) return@makeBtn
            val nm = nameEt.text.toString().trim()
            if (nm.isEmpty()) {
                Toast.makeText(ctx, "نام پروفایل صدا را وارد کنید", Toast.LENGTH_SHORT).show()
                return@makeBtn
            }
            recording = true
            cancelled.set(false)
            startBtn.isEnabled = false
            startBtn.alpha = 0.7f
            startBtn.text = "در حال ضبط... صحبت کنید"
            nameEt.isEnabled = false
            statusTv.text = "واضح و طبیعی صحبت کنید..."

            Thread {
                try {
                    val dir = ModelManager.ensureUnpacked(ctx)
                    NativeEngine.nativeInit(dir.absolutePath)
                    VoiceprintStore.ensureInit(ctx)

                    val targetSamples = 16000 * 5
                    val minBuf = AudioRecord.getMinBufferSize(
                        16000, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT
                    ).coerceAtLeast(3200)
                    val rec = AudioRecord(
                        MediaRecorder.AudioSource.MIC, 16000,
                        AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, minBuf * 2
                    )
                    val pcm = FloatArray(targetSamples)
                    val shortBuf = ShortArray(1600)
                    var written = 0
                    rec.startRecording()

                    while (written < targetSamples && !cancelled.get()) {
                        val toRead = shortBuf.size.coerceAtMost(targetSamples - written)
                        val n = rec.read(shortBuf, 0, toRead)
                        if (n > 0) {
                            var peak = 0f
                            for (i in 0 until n) {
                                val v = shortBuf[i] / 32768f
                                pcm[written + i] = v
                                val a = abs(v)
                                if (a > peak) peak = a
                            }
                            written += n
                            val pct = (written * 100f / targetSamples).coerceIn(0f, 100f)
                            val rem = ((targetSamples - written) / 16000.0 + 0.99).toInt().coerceIn(0, 5)
                            val lvl = (peak * 220f).toInt().coerceIn(0, 100)
                            mainHandler.post {
                                vu.updateLevel(lvl, true)
                                prog.setProgressState(pct, false, "00:0$rem")
                            }
                        }
                    }

                    rec.stop()
                    rec.release()

                    if (cancelled.get()) return@Thread

                    mainHandler.post {
                        vu.updateLevel(0, false)
                        statusTv.text = "در حال استخراج اثر انگشت صوتی با CAM++..."
                        prog.setProgressState(100f, true, "پردازش...")
                    }

                    val res = VoiceprintStore.enroll(ctx, nm, pcm)
                    mainHandler.post {
                        recording = false
                        res.onSuccess { created ->
                            Toast.makeText(ctx, "پروفایل «${created.name}» با موفقیت ثبت شد", Toast.LENGTH_SHORT).show()
                            onEnrolled(created)
                            dlg.dismiss()
                        }.onFailure { e ->
                            startBtn.isEnabled = true
                            startBtn.alpha = 1f
                            startBtn.text = "🎙 تلاش مجدد (۵ ثانیه)"
                            nameEt.isEnabled = true
                            statusTv.text = e.message ?: "خطا در ثبت صدا"
                            prog.setProgressState(0f, false, "خطا")
                        }
                    }
                } catch (t: Throwable) {
                    mainHandler.post {
                        recording = false
                        startBtn.isEnabled = true
                        startBtn.alpha = 1f
                        startBtn.text = "🎙 تلاش مجدد (۵ ثانیه)"
                        nameEt.isEnabled = true
                        statusTv.text = "خطا: ${t.message}"
                        prog.setProgressState(0f, false, "خطا")
                    }
                }
            }.start()
        }
        startBtn.layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        shell.addView(startBtn)

        dlg.setOnDismissListener { cancelled.set(true) }
        dlg.setContentView(shell)
        dlg.show()
    }

    // =========================================================================
    // 2. Voiceprint Picker Dialog (All Voices vs Locked Voiceprint + Enroll Inline)
    // =========================================================================
    fun showVoiceprintPicker(
        ctx: Context,
        tokens: GvTokens,
        title: String,
        currentVpId: String,
        onPicked: (vpId: String) -> Unit
    ) {
        val dlg = createDialog(ctx)
        val shell = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
            background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 14, 3, 5)
            setPadding(dp(ctx, 16), dp(ctx, 14), dp(ctx, 16), dp(ctx, 18))
        }

        val head = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(ctx, 8))
        }
        head.addView(TextView(ctx).apply {
            text = title
            setTextColor(tokens.text)
            textSize = 14.5f
            typeface = ThemeSystem.fontExtraBold(ctx)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        head.addView(makeBtn(ctx, tokens, "+ ثبت جدید", tokens.accent, tokens.accentInk, compact = true) {
            showEnrollDialog(ctx, tokens) { created ->
                onPicked(created.id)
                dlg.dismiss()
            }
        })
        shell.addView(head)

        shell.addView(TextView(ctx).apply {
            text = "با انتخاب یک پروفایل صدا، فقط صحبت‌های همان شخص ثبت شده و بقیه صداهای محیط نادیده گرفته می‌شوند."
            setTextColor(tokens.muted)
            textSize = 11.5f
            typeface = ThemeSystem.fontRegular(ctx)
            setPadding(0, 0, 0, dp(ctx, 10))
        })

        val listBox = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        fun addRow(id: String, label: String, sub: String) {
            val sel = id == currentVpId
            val row = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = if (sel) {
                    ThemeSystem.hardShadowBox(ctx, tokens.cardAlt, tokens.border, tokens.shadow, 10, 2, 2)
                } else {
                    ThemeSystem.flatBox(ctx, tokens.inputBg, tokens.border, 10, 2)
                }
                setPadding(dp(ctx, 12), dp(ctx, 9), dp(ctx, 12), dp(ctx, 9))
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(ctx, 7)
                }
                setOnClickListener {
                    onPicked(id)
                    dlg.dismiss()
                }
            }
            val col = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            col.addView(TextView(ctx).apply {
                text = label
                setTextColor(tokens.text); textSize = 13f; typeface = ThemeSystem.fontBold(ctx)
            })
            if (sub.isNotBlank()) {
                col.addView(TextView(ctx).apply {
                    text = sub
                    setTextColor(tokens.muted); textSize = 11f; typeface = ThemeSystem.fontRegular(ctx)
                })
            }
            row.addView(col)
            if (sel) row.addView(makeBadge(ctx, tokens, "فعال ✓", tokens.primary, tokens.primaryInk))
            listBox.addView(row)
        }

        addRow("", "🔓 همه صداها (بدون قفل)", "حالت عادی — همه گویندگان ثبت می‌شوند")
        VoiceprintStore.list(ctx).forEach { vp ->
            addRow(vp.id, "🔒 فقط صدای ${vp.name}", "نمونه ${String.format(Locale.US, "%.1f", vp.durationSec)} ثانیه‌ای · CAM++")
        }

        shell.addView(ScrollView(ctx).apply { addView(listBox) })
        dlg.setContentView(shell)
        dlg.show()
    }

    // =========================================================================
    // 3. Max Speakers Picker Dialog (2 .. 20 Speakers)
    // =========================================================================
    fun showMaxSpeakersPicker(
        ctx: Context,
        tokens: GvTokens,
        currentMax: Int,
        onPicked: (Int) -> Unit
    ) {
        val dlg = createDialog(ctx)
        val shell = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
            background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 14, 3, 5)
            setPadding(dp(ctx, 16), dp(ctx, 14), dp(ctx, 16), dp(ctx, 18))
        }
        shell.addView(TextView(ctx).apply {
            text = "👥 حداکثر تعداد گویندگان"
            setTextColor(tokens.text); textSize = 15f; typeface = ThemeSystem.fontExtraBold(ctx)
            setPadding(0, 0, 0, dp(ctx, 4))
        })
        shell.addView(TextView(ctx).apply {
            text = "اگر تعداد تقریبی افراد جلسه را مشخص کنید، خوشه‌بندی ۲ مرحله‌ای دقت بالاتری خواهد داشت:"
            setTextColor(tokens.muted); textSize = 11.5f; typeface = ThemeSystem.fontRegular(ctx)
            setPadding(0, 0, 0, dp(ctx, 10))
        })

        val opts = listOf(
            2 to "۲ نفر (مصاحبه دونفره)",
            4 to "۴ نفر (جلسه کوچک)",
            6 to "۶ نفر (تیم)",
            10 to "خودکار تا ۱۰ نفر (پیشنهادی)",
            15 to "تا ۱۵ نفر",
            20 to "تا ۲۰ نفر (میزگرد شلوغ)"
        )
        opts.forEach { (num, lbl) ->
            val sel = num == currentMax
            val b = makeBtn(
                ctx, tokens,
                if (sel) "✓ $lbl" else lbl,
                if (sel) tokens.primary else tokens.inputBg,
                if (sel) tokens.primaryInk else tokens.text
            ) {
                onPicked(num)
                dlg.dismiss()
            }.apply {
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(ctx, 7)
                }
            }
            shell.addView(b)
        }
        dlg.setContentView(shell)
        dlg.show()
    }

    // =========================================================================
    // 4. Settings Card: Voiceprint Manager + Lock Sensitivity Slider
    // =========================================================================
    fun buildSettingsVoiceprintsCard(
        ctx: Context,
        tokens: GvTokens,
        onChanged: () -> Unit
    ): View {
        val prefs = ctx.getSharedPreferences("gv_prefs", Context.MODE_PRIVATE)
        val card = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 13, 3, 4)
            setPadding(dp(ctx, 14), dp(ctx, 14), dp(ctx, 14), dp(ctx, 18))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = dp(ctx, 12) }
        }

        val head = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(ctx, 6))
        }
        head.addView(TextView(ctx).apply {
            text = "🎙 پروفایل‌های صدا (قفل گوینده)"
            setTextColor(tokens.text); textSize = 14.5f; typeface = ThemeSystem.fontExtraBold(ctx)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })

        val listBox = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(ctx, 4), 0, dp(ctx, 10))
        }

        fun renderList() {
            listBox.removeAllViews()
            val vps = VoiceprintStore.list(ctx)
            if (vps.isEmpty()) {
                listBox.addView(TextView(ctx).apply {
                    text = "هنوز پروفایل صدایی ثبت نشده است؛ روی «+ ثبت جدید» بزنید و ۵ ثانیه صحبت کنید تا قابلیت «فقط صدای من» فعال شود."
                    setTextColor(tokens.muted); textSize = 12f; typeface = ThemeSystem.fontRegular(ctx)
                    background = ThemeSystem.flatBox(ctx, tokens.inputBg, tokens.border, 9, 2)
                    setPadding(dp(ctx, 10), dp(ctx, 10), dp(ctx, 10), dp(ctx, 10))
                })
                return
            }
            vps.forEach { vp ->
                val row = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    background = ThemeSystem.flatBox(ctx, tokens.cardAlt, tokens.border, 9, 2)
                    setPadding(dp(ctx, 10), dp(ctx, 8), dp(ctx, 10), dp(ctx, 8))
                    layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        bottomMargin = dp(ctx, 7)
                    }
                }
                val infoCol = LinearLayout(ctx).apply {
                    orientation = LinearLayout.VERTICAL
                    layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
                }
                infoCol.addView(TextView(ctx).apply {
                    text = "🎙 ${vp.name}"
                    setTextColor(tokens.text); textSize = 13f; typeface = ThemeSystem.fontBold(ctx)
                })
                infoCol.addView(TextView(ctx).apply {
                    text = "${String.format(Locale.US, "%.1f", vp.durationSec)} ثانیه · آماده قفل گوینده"
                    setTextColor(tokens.muted); textSize = 10.5f; typeface = ThemeSystem.fontRegular(ctx)
                })
                row.addView(infoCol)
                row.addView(makeBtn(ctx, tokens, "نام", tokens.inputBg, tokens.text, compact = true) {
                    showRenameVpDialog(ctx, tokens, vp) {
                        renderList()
                        onChanged()
                    }
                }.apply {
                    layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        marginEnd = dp(ctx, 5)
                    }
                })
                row.addView(makeBtn(ctx, tokens, "🗑", tokens.danger, Color.parseColor("#111827"), compact = true) {
                    VoiceprintStore.delete(ctx, vp.id).onSuccess {
                        if (prefs.getString("bubble_vp_id", "") == vp.id) {
                            prefs.edit().remove("bubble_vp_id").apply()
                        }
                        Toast.makeText(ctx, "پروفایل صدا حذف شد", Toast.LENGTH_SHORT).show()
                        renderList()
                        onChanged()
                    }
                })
                listBox.addView(row)
            }
        }

        head.addView(makeBtn(ctx, tokens, "+ ثبت جدید", tokens.primary, tokens.primaryInk, compact = true) {
            showEnrollDialog(ctx, tokens) {
                renderList()
                onChanged()
            }
        })
        card.addView(head)
        card.addView(listBox)
        renderList()

        // Lock Sensitivity Slider
        val curVpTh = prefs.getFloat("vp_threshold", 0.48f)
        val thLbl = TextView(ctx).apply {
            text = "حساسیت قفل گوینده: ${lockSensitivityLabel(curVpTh)}"
            setTextColor(tokens.text); textSize = 12.5f; typeface = ThemeSystem.fontBold(ctx)
        }
        val seek = SeekBar(ctx).apply {
            max = 30
            progress = ((curVpTh - 0.35f) * 100f).toInt().coerceIn(0, 30)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(sb: SeekBar?, p: Int, fromUser: Boolean) {
                    val v = 0.35f + p / 100f
                    thLbl.text = "حساسیت قفل گوینده: ${lockSensitivityLabel(v)}"
                    prefs.edit().putFloat("vp_threshold", v).apply()
                }
                override fun onStartTrackingTouch(sb: SeekBar?) {}
                override fun onStopTrackingTouch(sb: SeekBar?) {}
            })
        }
        card.addView(thLbl)
        card.addView(seek)
        card.addView(TextView(ctx).apply {
            text = "کمتر = منعطف‌تر در محیط با اکو | بیشتر = سخت‌گیرتر در رد صدای اطرافیان"
            setTextColor(tokens.muted); textSize = 11f; typeface = ThemeSystem.fontRegular(ctx)
        })
        return card
    }

    private fun showRenameVpDialog(
        ctx: Context,
        tokens: GvTokens,
        vp: VoiceprintItem,
        onRenamed: () -> Unit
    ) {
        val dlg = createDialog(ctx)
        val shell = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
            background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 14, 3, 5)
            setPadding(dp(ctx, 16), dp(ctx, 14), dp(ctx, 16), dp(ctx, 18))
        }
        shell.addView(TextView(ctx).apply {
            text = "تغییر نام پروفایل صدا"
            setTextColor(tokens.text); textSize = 15f; typeface = ThemeSystem.fontExtraBold(ctx)
            setPadding(0, 0, 0, dp(ctx, 8))
        })
        val et = EditText(ctx).apply {
            setText(vp.name)
            isSingleLine = true
            setTextColor(tokens.text); textSize = 13.5f; typeface = ThemeSystem.fontBold(ctx)
            background = ThemeSystem.flatBox(ctx, tokens.inputBg, tokens.border, 9, 2)
            setPadding(dp(ctx, 11), dp(ctx, 9), dp(ctx, 11), dp(ctx, 9))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 10)
            }
        }
        shell.addView(et)
        val row = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        row.addView(makeBtn(ctx, tokens, "ذخیره", tokens.primary, tokens.primaryInk) {
            val nn = et.text.toString().trim()
            if (nn.isNotEmpty()) {
                VoiceprintStore.rename(ctx, vp.id, nn).onSuccess {
                    onRenamed()
                    dlg.dismiss()
                }
            }
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(ctx, 8) } })
        row.addView(makeBtn(ctx, tokens, "لغو", tokens.inputBg, tokens.text) { dlg.dismiss() })
        shell.addView(row)
        dlg.setContentView(shell)
        dlg.show()
    }
}
