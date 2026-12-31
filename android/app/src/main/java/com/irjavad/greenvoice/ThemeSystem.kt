package com.irjavad.greenvoice

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.LayerDrawable
import androidx.core.content.res.ResourcesCompat

data class GvTokens(
    val bg: Int,
    val card: Int,
    val cardAlt: Int,
    val text: Int,
    val muted: Int,
    val border: Int,
    val shadow: Int,
    val primary: Int,
    val primaryDark: Int,
    val primaryInk: Int,
    val accent: Int,
    val accentInk: Int,
    val danger: Int,
    val info: Int,
    val inputBg: Int,
    val disabledBg: Int,
    val disabledText: Int,
    val isDark: Boolean
)

data class GvPalette(
    val id: String,
    val nameFa: String,
    val swatch: Int,
    val accentSwatch: Int,
    val light: GvTokens,
    val dark: GvTokens
)

object ThemeSystem {
    private fun c(hex: String) = Color.parseColor(hex)

    val PALETTES: List<GvPalette> = listOf(
        GvPalette(
            id = "emerald",
            nameFa = "سبز کلاسیک",
            swatch = c("#22C55E"),
            accentSwatch = c("#FACC15"),
            light = GvTokens(
                bg = c("#F4F1EA"), card = c("#FFFFFF"), cardAlt = c("#ECFDF5"),
                text = c("#111827"), muted = c("#4B5563"), border = c("#111827"), shadow = c("#111827"),
                primary = c("#22C55E"), primaryDark = c("#16A34A"), primaryInk = c("#052E16"),
                accent = c("#FACC15"), accentInk = c("#111827"),
                danger = c("#F87171"), info = c("#93C5FD"), inputBg = c("#FAFAFA"),
                disabledBg = c("#D1D5DB"), disabledText = c("#6B7280"), isDark = false
            ),
            dark = GvTokens(
                bg = c("#0D120F"), card = c("#161E19"), cardAlt = c("#12291D"),
                text = c("#F3F4F6"), muted = c("#9CA3AF"), border = c("#4ADE80"), shadow = c("#000000"),
                primary = c("#22C55E"), primaryDark = c("#4ADE80"), primaryInk = c("#052E16"),
                accent = c("#FDE047"), accentInk = c("#111827"),
                danger = c("#FB7185"), info = c("#60A5FA"), inputBg = c("#101613"),
                disabledBg = c("#26302A"), disabledText = c("#6B7280"), isDark = true
            )
        ),
        GvPalette(
            id = "terracotta",
            nameFa = "سفالی گرم",
            swatch = c("#D95D39"),
            accentSwatch = c("#F2B84B"),
            light = GvTokens(
                bg = c("#F7F1E8"), card = c("#FFFDF9"), cardAlt = c("#FCEEE8"),
                text = c("#1C1512"), muted = c("#5E4F47"), border = c("#1C1512"), shadow = c("#1C1512"),
                primary = c("#D95D39"), primaryDark = c("#B84727"), primaryInk = c("#FFFFFF"),
                accent = c("#F2B84B"), accentInk = c("#1C1512"),
                danger = c("#EF4444"), info = c("#7DD3FC"), inputBg = c("#FBF7F1"),
                disabledBg = c("#DDD5CC"), disabledText = c("#786B63"), isDark = false
            ),
            dark = GvTokens(
                bg = c("#14100E"), card = c("#201916"), cardAlt = c("#2C1D18"),
                text = c("#F8F1EA"), muted = c("#B8A59B"), border = c("#E8714F"), shadow = c("#000000"),
                primary = c("#E8714F"), primaryDark = c("#F28D70"), primaryInk = c("#1C0B06"),
                accent = c("#F5C45E"), accentInk = c("#1C1512"),
                danger = c("#FB7185"), info = c("#60A5FA"), inputBg = c("#181210"),
                disabledBg = c("#332925"), disabledText = c("#827067"), isDark = true
            )
        ),
        GvPalette(
            id = "cobalt",
            nameFa = "آبی اقیانوسی",
            swatch = c("#2563EB"),
            accentSwatch = c("#FFD200"),
            light = GvTokens(
                bg = c("#F0F4FA"), card = c("#FFFFFF"), cardAlt = c("#EFF6FF"),
                text = c("#0F172A"), muted = c("#475569"), border = c("#0F172A"), shadow = c("#0F172A"),
                primary = c("#2563EB"), primaryDark = c("#1D4ED8"), primaryInk = c("#FFFFFF"),
                accent = c("#FFD200"), accentInk = c("#0F172A"),
                danger = c("#F87171"), info = c("#38BDF8"), inputBg = c("#F8FAFC"),
                disabledBg = c("#CBD5E1"), disabledText = c("#64748B"), isDark = false
            ),
            dark = GvTokens(
                bg = c("#0B1120"), card = c("#131C31"), cardAlt = c("#172554"),
                text = c("#F1F5F9"), muted = c("#94A3B8"), border = c("#60A5FA"), shadow = c("#000000"),
                primary = c("#3B82F6"), primaryDark = c("#60A5FA"), primaryInk = c("#FFFFFF"),
                accent = c("#FFD200"), accentInk = c("#0F172A"),
                danger = c("#FB7185"), info = c("#38BDF8"), inputBg = c("#0F172A"),
                disabledBg = c("#1E293B"), disabledText = c("#64748B"), isDark = true
            )
        ),
        GvPalette(
            id = "amber",
            nameFa = "کهربایی طلایی",
            swatch = c("#F59E0B"),
            accentSwatch = c("#10B981"),
            light = GvTokens(
                bg = c("#FAF6EC"), card = c("#FFFFFF"), cardAlt = c("#FEF3C7"),
                text = c("#1C1917"), muted = c("#57534E"), border = c("#1C1917"), shadow = c("#1C1917"),
                primary = c("#F59E0B"), primaryDark = c("#D97706"), primaryInk = c("#1C1917"),
                accent = c("#34D399"), accentInk = c("#052E16"),
                danger = c("#F87171"), info = c("#93C5FD"), inputBg = c("#FFFDF7"),
                disabledBg = c("#E7E5E4"), disabledText = c("#78716C"), isDark = false
            ),
            dark = GvTokens(
                bg = c("#15120C"), card = c("#211C13"), cardAlt = c("#2F2411"),
                text = c("#FAFAF9"), muted = c("#A8A29E"), border = c("#FBBF24"), shadow = c("#000000"),
                primary = c("#FBBF24"), primaryDark = c("#FCD34D"), primaryInk = c("#1C1917"),
                accent = c("#34D399"), accentInk = c("#052E16"),
                danger = c("#FB7185"), info = c("#60A5FA"), inputBg = c("#1A160E"),
                disabledBg = c("#332C1E"), disabledText = c("#78716C"), isDark = true
            )
        ),
        GvPalette(
            id = "violet",
            nameFa = "بنفش نئون",
            swatch = c("#7C3AED"),
            accentSwatch = c("#A3E635"),
            light = GvTokens(
                bg = c("#F5F3FF"), card = c("#FFFFFF"), cardAlt = c("#EDE9FE"),
                text = c("#1E1B4B"), muted = c("#4C1D95"), border = c("#1E1B4B"), shadow = c("#1E1B4B"),
                primary = c("#7C3AED"), primaryDark = c("#6D28D9"), primaryInk = c("#FFFFFF"),
                accent = c("#A3E635"), accentInk = c("#1A2E05"),
                danger = c("#FB7185"), info = c("#60A5FA"), inputBg = c("#FAF9FF"),
                disabledBg = c("#DDD6FE"), disabledText = c("#6D28D9"), isDark = false
            ),
            dark = GvTokens(
                bg = c("#100D1A"), card = c("#1A152B"), cardAlt = c("#261D42"),
                text = c("#F5F3FF"), muted = c("#B4A7D6"), border = c("#A78BFA"), shadow = c("#000000"),
                primary = c("#A78BFA"), primaryDark = c("#C4B5FD"), primaryInk = c("#1E1B4B"),
                accent = c("#BEF264"), accentInk = c("#1A2E05"),
                danger = c("#FB7185"), info = c("#60A5FA"), inputBg = c("#141022"),
                disabledBg = c("#2A2242"), disabledText = c("#7C70A3"), isDark = true
            )
        )
    )

    fun current(context: Context): GvTokens {
        val prefs = context.getSharedPreferences("gv_prefs", Context.MODE_PRIVATE)
        val dark = prefs.getBoolean("dark_mode", false)
        val scheme = prefs.getString("color_scheme", "emerald") ?: "emerald"
        val pal = PALETTES.find { it.id == scheme } ?: PALETTES.first()
        return if (dark) pal.dark else pal.light
    }

    fun fontRegular(context: Context): Typeface =
        try { ResourcesCompat.getFont(context, R.font.vazirmatn_regular) ?: Typeface.DEFAULT } catch (_: Throwable) { Typeface.DEFAULT }

    fun fontMedium(context: Context): Typeface =
        try { ResourcesCompat.getFont(context, R.font.vazirmatn_medium) ?: Typeface.DEFAULT } catch (_: Throwable) { Typeface.DEFAULT }

    fun fontBold(context: Context): Typeface =
        try { ResourcesCompat.getFont(context, R.font.vazirmatn_bold) ?: Typeface.DEFAULT_BOLD } catch (_: Throwable) { Typeface.DEFAULT_BOLD }

    fun fontExtraBold(context: Context): Typeface =
        try { ResourcesCompat.getFont(context, R.font.vazirmatn_extrabold) ?: Typeface.DEFAULT_BOLD } catch (_: Throwable) { Typeface.DEFAULT_BOLD }

    fun dp(context: Context, v: Int): Int = (v * context.resources.displayMetrics.density).toInt()

    /** Flat bordered Neobrutalism box */
    fun flatBox(context: Context, bg: Int, border: Int, radiusDp: Int = 10, borderDp: Int = 2): GradientDrawable {
        return GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(context, radiusDp).toFloat()
            setColor(bg)
            setStroke(dp(context, borderDp), border)
        }
    }

    /** Signature hard-offset Neobrutalism card/button with crisp solid shadow */
    fun hardShadowBox(
        context: Context,
        bg: Int,
        border: Int,
        shadow: Int,
        radiusDp: Int = 12,
        borderDp: Int = 3,
        shadowDp: Int = 4
    ): Drawable {
        val sh = dp(context, shadowDp)
        val r = dp(context, radiusDp).toFloat()
        val shadowLayer = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = r
            setColor(shadow)
        }
        val fgLayer = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = r
            setColor(bg)
            setStroke(dp(context, borderDp), border)
        }
        return LayerDrawable(arrayOf(shadowLayer, fgLayer)).apply {
            setLayerInset(0, sh, sh, 0, 0)
            setLayerInset(1, 0, 0, sh, sh)
        }
    }
}