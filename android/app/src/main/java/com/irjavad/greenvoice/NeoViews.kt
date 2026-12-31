package com.irjavad.greenvoice

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView

/**
 * Custom Neobrutalism Candy-Striped Progress Bar with bold border, diagonal animated stripes,
 * and crisp high-contrast percentage label.
 */
class NeoProgressBar(context: Context, private var tokens: GvTokens) : View(context) {
    private var progress: Float = 0f
    private var isIndeterminateMode: Boolean = false
    private var stripeOffset: Float = 0f
    private var labelOverride: String? = null

    private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val stripePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        typeface = ThemeSystem.fontExtraBold(context)
    }

    private val rect = RectF()
    private val fillRect = RectF()
    private val clipPath = Path()
    private val d = context.resources.displayMetrics.density

    private val animTick = object : Runnable {
        override fun run() {
            if (isAttachedToWindow && (progress > 0f && progress < 100f || isIndeterminateMode)) {
                stripeOffset = (stripeOffset + 2.2f * d) % (20f * d)
                invalidate()
                postDelayed(this, 40L)
            }
        }
    }

    init {
        minimumHeight = (30 * d).toInt()
        applyTokens(tokens)
    }

    fun applyTokens(t: GvTokens) {
        tokens = t
        bgPaint.color = t.inputBg
        fillPaint.color = t.primary
        stripePaint.color = t.primaryDark
        stripePaint.strokeWidth = 7f * d
        borderPaint.color = t.border
        borderPaint.strokeWidth = 2.5f * d
        textPaint.textSize = 12.5f * d
        invalidate()
    }

    fun setProgressState(pct: Float, indeterminate: Boolean = false, label: String? = null) {
        val wasAnimating = (progress > 0f && progress < 100f) || isIndeterminateMode
        progress = pct.coerceIn(0f, 100f)
        isIndeterminateMode = indeterminate
        labelOverride = label
        val shouldAnimate = (progress > 0f && progress < 100f) || isIndeterminateMode
        if (shouldAnimate && !wasAnimating) {
            removeCallbacks(animTick)
            post(animTick)
        }
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val pad = 2f * d
        val radius = 9f * d
        rect.set(pad, pad, width - pad, height - pad)

        // Track background
        canvas.drawRoundRect(rect, radius, radius, bgPaint)

        // Clipped fill + diagonal stripes
        val frac = if (isIndeterminateMode) 1f else (progress / 100f)
        if (frac > 0.005f) {
            canvas.save()
            clipPath.reset()
            clipPath.addRoundRect(rect, radius, radius, Path.Direction.CW)
            canvas.clipPath(clipPath)

            val fillRight = rect.left + rect.width() * frac
            fillRect.set(rect.left, rect.top, fillRight, rect.bottom)
            canvas.drawRect(fillRect, fillPaint)

            // Diagonal candy stripes clipped to the filled bar
            canvas.save()
            canvas.clipRect(fillRect)
            val step = 20f * d
            var x = rect.left - rect.height() + stripeOffset
            while (x < fillRight + rect.height()) {
                canvas.drawLine(x, rect.bottom + 4f * d, x + rect.height(), rect.top - 4f * d, stripePaint)
                x += step
            }
            canvas.restore()
            canvas.restore()
        }

        // Crisp outer Neobrutalism border
        canvas.drawRoundRect(rect, radius, radius, borderPaint)

        // Centered bold percentage pill label
        val txt = labelOverride ?: "${progress.toInt()}%"
        val textX = width / 2f
        val textY = (height / 2f) - ((textPaint.descent() + textPaint.ascent()) / 2f)

        // Contrast-aware pill behind text so percentage is always razor-sharp
        val tw = textPaint.measureText(txt)
        val pillW = tw + 16f * d
        val pillH = 20f * d
        val pillRect = RectF(textX - pillW / 2f, (height - pillH) / 2f, textX + pillW / 2f, (height + pillH) / 2f)
        val pillBg = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = if (progress >= 99.5f) tokens.primary else tokens.card
            alpha = 235
        }
        canvas.drawRoundRect(pillRect, 6f * d, 6f * d, pillBg)
        textPaint.color = if (progress >= 99.5f) tokens.primaryInk else tokens.text
        canvas.drawText(txt, textX, textY, textPaint)
    }
}

/**
 * 12-Bar Tactile Audio Equalizer / VU Meter for Live Studio.
 */
class NeoVuMeter(context: Context, private var tokens: GvTokens) : View(context) {
    private val bars = FloatArray(12) { 0.14f }
    private val weights = floatArrayOf(0.42f, 0.65f, 0.82f, 0.94f, 1.0f, 0.96f, 0.98f, 0.88f, 0.76f, 0.62f, 0.50f, 0.38f)
    private var phase = 0f
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val barRect = RectF()
    private val d = context.resources.displayMetrics.density

    init {
        minimumHeight = (34 * d).toInt()
        applyTokens(tokens)
    }

    fun applyTokens(t: GvTokens) {
        tokens = t
        fillPaint.color = t.primary
        borderPaint.color = t.border
        borderPaint.strokeWidth = 1.6f * d
        invalidate()
    }

    fun updateLevel(level0To100: Int, active: Boolean) {
        if (active) {
            phase += 0.45f
            val norm = (level0To100.coerceIn(4, 100) / 100f)
            for (i in bars.indices) {
                val wave = (kotlin.math.sin((phase + i * 0.65f).toDouble()).toFloat() * 0.5f + 0.5f) * 0.45f + 0.55f
                val target = (0.16f + norm * 0.84f * weights[i] * wave).coerceIn(0.16f, 1f)
                bars[i] += (target - bars[i]) * 0.42f
            }
        } else {
            for (i in bars.indices) {
                bars[i] += (0.14f - bars[i]) * 0.35f
            }
        }
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val count = bars.size
        val gap = 5f * d
        val padX = 6f * d
        val padY = 4f * d
        val usableW = (width - padX * 2 - gap * (count - 1)).coerceAtLeast(12f)
        val barW = usableW / count
        val maxH = (height - padY * 2).coerceAtLeast(8f)
        val centerY = height / 2f

        for (i in 0 until count) {
            val bh = (maxH * bars[i]).coerceAtLeast(5f * d)
            val left = padX + i * (barW + gap)
            barRect.set(left, centerY - bh / 2f, left + barW, centerY + bh / 2f)
            fillPaint.color = if (bars[i] > 0.78f) tokens.accent else tokens.primary
            canvas.drawRoundRect(barRect, 4f * d, 4f * d, fillPaint)
            canvas.drawRoundRect(barRect, 4f * d, 4f * d, borderPaint)
        }
    }
}

/**
 * Custom High-Contrast Neobrutalism Pill Switch (100% visible in Light & Dark modes, replaces raw CheckBox).
 */
class NeoPillSwitch(context: Context, private var tokens: GvTokens) : View(context) {
    var isChecked: Boolean = false
        set(value) {
            if (field != value) {
                field = value
                invalidate()
            }
        }

    private val trackPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val thumbPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val rect = RectF()
    private val d = context.resources.displayMetrics.density

    init {
        layoutParams = LinearLayout.LayoutParams((52 * d).toInt(), (28 * d).toInt())
        applyTokens(tokens)
    }

    fun applyTokens(t: GvTokens) {
        tokens = t
        borderPaint.color = t.border
        borderPaint.strokeWidth = 2.2f * d
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val pad = 2f * d
        rect.set(pad, pad, width - pad, height - pad)
        val r = rect.height() / 2f

        trackPaint.color = if (isChecked) tokens.primary else tokens.disabledBg
        canvas.drawRoundRect(rect, r, r, trackPaint)
        canvas.drawRoundRect(rect, r, r, borderPaint)

        val thumbR = (rect.height() / 2f) - 4.5f * d
        val cx = if (isChecked) rect.right - thumbR - 4.5f * d else rect.left + thumbR + 4.5f * d
        val cy = rect.centerY()

        thumbPaint.color = if (isChecked) tokens.primaryInk else tokens.card
        canvas.drawCircle(cx, cy, thumbR, thumbPaint)
        canvas.drawCircle(cx, cy, thumbR, borderPaint)
    }
}

/**
 * Full-width clickable Neobrutalism Option Card containing Title, Subtitle, and NeoPillSwitch.
 */
class NeoToggleCard(
    context: Context,
    title: String,
    subtitle: String,
    initial: Boolean,
    private var tokens: GvTokens,
    private val onToggle: (Boolean) -> Unit = {}
) : LinearLayout(context) {

    private val titleTv: TextView
    private val subTv: TextView
    private val pill: NeoPillSwitch

    var isChecked: Boolean
        get() = pill.isChecked
        set(value) {
            pill.isChecked = value
            refreshColors()
        }

    init {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        val dp = { v: Int -> ThemeSystem.dp(context, v) }
        setPadding(dp(12), dp(10), dp(12), dp(10))
        layoutParams = LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            bottomMargin = dp(8)
        }

        val textCol = LinearLayout(context).apply {
            orientation = VERTICAL
            layoutParams = LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginEnd = dp(10)
            }
        }
        titleTv = TextView(context).apply {
            text = title
            textSize = 13.5f
            typeface = ThemeSystem.fontBold(context)
        }
        subTv = TextView(context).apply {
            text = subtitle
            textSize = 11f
            typeface = ThemeSystem.fontRegular(context)
            setPadding(0, dp(2), 0, 0)
        }
        textCol.addView(titleTv)
        textCol.addView(subTv)

        pill = NeoPillSwitch(context, tokens).apply {
            isChecked = initial
        }

        addView(textCol)
        addView(pill)

        isClickable = true
        isFocusable = true
        setOnClickListener {
            pill.isChecked = !pill.isChecked
            refreshColors()
            onToggle(pill.isChecked)
        }

        applyTokens(tokens)
    }

    fun applyTokens(t: GvTokens) {
        tokens = t
        pill.applyTokens(t)
        refreshColors()
    }

    private fun refreshColors() {
        val bg = if (pill.isChecked) tokens.cardAlt else tokens.inputBg
        background = ThemeSystem.flatBox(context, bg, tokens.border, 10, 2)
        titleTv.setTextColor(tokens.text)
        subTv.setTextColor(tokens.muted)
    }
}