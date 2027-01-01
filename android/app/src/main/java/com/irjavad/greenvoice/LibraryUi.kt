package com.irjavad.greenvoice

import android.app.Dialog
import android.content.Context
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.text.Editable
import android.text.InputType
import android.text.TextUtils
import android.text.TextWatcher
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.widget.Button
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

interface LibraryHostCallbacks {
    fun getTokens(): GvTokens
    fun getEditorFontSize(): Float
    fun onCopyText(text: String)
    fun onShareText(text: String)
    fun onExportToDownloads(content: String, suggestedName: String, mime: String)
    fun onExportChoosePath(content: String, suggestedName: String, mime: String)
    fun onLibraryChanged()
}

object LibraryUi {

    private val FOLDER_ICONS = listOf("📚", "🎓", "💼", "🎙", "🎧", "📝", "💻", "🔬", "⚖️", "💡", "🕌", "📁")
    private val FOLDER_COLORS = listOf(
        "#22C55E", "#D95D39", "#2563EB", "#F59E0B",
        "#7C3AED", "#EC4899", "#0EA5E9", "#14B8A6"
    )

    private fun dp(ctx: Context, v: Int): Int = ThemeSystem.dp(ctx, v)

    private fun safeColor(hex: String, fallback: Int): Int = try {
        Color.parseColor(hex)
    } catch (_: Throwable) {
        fallback
    }

    private fun fmtDate(epochSec: Long): String {
        if (epochSec <= 0L) return ""
        return SimpleDateFormat("yyyy/MM/dd · HH:mm", Locale.US).format(Date(epochSec * 1000L))
    }

    private fun readingMinsLabel(words: Int): String {
        val m = ((words + 179) / 180).coerceAtLeast(1)
        return "~$m دقیقه مطالعه"
    }

    private fun makeNeoBtn(
        ctx: Context,
        tokens: GvTokens,
        label: String,
        bg: Int,
        fg: Int,
        compact: Boolean = false,
        onClick: () -> Unit
    ): Button {
        return Button(ctx).apply {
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
            minHeight = 0
            minimumHeight = 0
            minWidth = 0
            minimumWidth = 0
            setPadding(
                dp(ctx, if (compact) 10 else 13),
                dp(ctx, if (compact) 7 else 9),
                dp(ctx, if (compact) 10 else 13),
                dp(ctx, if (compact) 7 else 9)
            )
            setOnClickListener { onClick() }
        }
    }

    private fun makeBadge(ctx: Context, tokens: GvTokens, label: String, bg: Int, fg: Int): TextView {
        return TextView(ctx).apply {
            text = label
            setTextColor(fg)
            textSize = 10.5f
            typeface = ThemeSystem.fontBold(ctx)
            background = ThemeSystem.flatBox(ctx, bg, tokens.border, 7, 2)
            setPadding(dp(ctx, 8), dp(ctx, 2), dp(ctx, 8), dp(ctx, 2))
        }
    }

    private fun makeInput(ctx: Context, tokens: GvTokens, hintText: String, initial: String = "", multiLine: Boolean = false): EditText {
        return EditText(ctx).apply {
            setText(initial)
            hint = hintText
            setTextColor(tokens.text)
            setHintTextColor(tokens.muted)
            textSize = 13.5f
            typeface = ThemeSystem.fontRegular(ctx)
            background = ThemeSystem.flatBox(ctx, tokens.inputBg, tokens.border, 9, 2)
            setPadding(dp(ctx, 11), dp(ctx, 9), dp(ctx, 11), dp(ctx, 9))
            if (multiLine) {
                gravity = Gravity.TOP or Gravity.START
                minLines = 3
                maxLines = 6
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
            } else {
                isSingleLine = true
            }
        }
    }

    private fun createNeoDialog(ctx: Context, fullHeight: Boolean = false): Dialog {
        return Dialog(ctx).apply {
            requestWindowFeature(Window.FEATURE_NO_TITLE)
            window?.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
            setOnShowListener {
                val dm = ctx.resources.displayMetrics
                val w = (dm.widthPixels * if (fullHeight) 0.96 else 0.93).toInt()
                val h = if (fullHeight) (dm.heightPixels * 0.92).toInt() else ViewGroup.LayoutParams.WRAP_CONTENT
                window?.setLayout(w, h)
            }
        }
    }

    // =========================================================================
    // 1. Neobrutalism Save Sheet (Library + Instant "+ New Folder" + Optional File Export)
    // =========================================================================
    fun showSaveSessionDialog(
        ctx: Context,
        host: LibraryHostCallbacks,
        defaultTitle: String,
        transcript: String,
        srt: String,
        source: String,
        lang: String,
        durationSec: Float,
        preselectedFolderId: String = ""
    ) {
        if (transcript.isBlank()) {
            Toast.makeText(ctx, "متنی برای ذخیره وجود ندارد", Toast.LENGTH_SHORT).show()
            return
        }
        val tokens = host.getTokens()
        val dlg = createNeoDialog(ctx, fullHeight = false)

        var selectedFolderId = preselectedFolderId
        var includeSrt = srt.isNotBlank()

        val shell = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
            background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 14, 3, 5)
            setPadding(dp(ctx, 16), dp(ctx, 14), dp(ctx, 16), dp(ctx, 18))
        }

        // Top Title + Close
        val head = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(ctx, 10))
        }
        head.addView(TextView(ctx).apply {
            text = "ذخیره متن و خروجی"
            setTextColor(tokens.text)
            textSize = 16f
            typeface = ThemeSystem.fontExtraBold(ctx)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        head.addView(makeNeoBtn(ctx, tokens, "✕", tokens.inputBg, tokens.text, compact = true) { dlg.dismiss() })
        shell.addView(head)

        val scroll = ScrollView(ctx).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            )
        }
        val body = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }

        // Title Input
        body.addView(TextView(ctx).apply {
            text = "عنوان جلسه یا فایل"
            setTextColor(tokens.text)
            textSize = 12.5f
            typeface = ThemeSystem.fontBold(ctx)
            setPadding(0, 0, 0, dp(ctx, 5))
        })
        val titleEt = makeInput(ctx, tokens, "مثلاً: جلسه ۴ - اقتصاد کلان", defaultTitle).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 10)
            }
        }
        body.addView(titleEt)

        // Folder Chips Selector + "+ پوشه جدید"
        val folderHead = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(ctx, 6))
        }
        folderHead.addView(TextView(ctx).apply {
            text = "انتخاب پوشه در کتابخانه اپ (اختیاری)"
            setTextColor(tokens.text)
            textSize = 12.5f
            typeface = ThemeSystem.fontBold(ctx)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })

        val chipsStrip = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val chipsScroll = HorizontalScrollView(ctx).apply {
            isHorizontalScrollBarEnabled = false
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 10)
            }
            addView(chipsStrip)
        }

        fun rebuildFolderChips() {
            chipsStrip.removeAllViews()
            val folders = LibraryStore.listFolders(ctx)
            val allChoices = mutableListOf<Triple<String, String, Int>>()
            allChoices.add(Triple("", "📥 عمومی", tokens.accent))
            folders.forEach { f ->
                allChoices.add(Triple(f.id, "${f.icon} ${f.name}", safeColor(f.color, tokens.primary)))
            }
            allChoices.forEach { (fid, lbl, accentCol) ->
                val isSel = fid == selectedFolderId
                val chip = Button(ctx).apply {
                    text = lbl
                    isAllCaps = false
                    textSize = 12f
                    typeface = ThemeSystem.fontBold(ctx)
                    minHeight = 0; minimumHeight = 0; minWidth = 0; minimumWidth = 0
                    setPadding(dp(ctx, 11), dp(ctx, 7), dp(ctx, 11), dp(ctx, 7))
                    layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        marginEnd = dp(ctx, 6)
                    }
                    if (isSel) {
                        background = ThemeSystem.hardShadowBox(ctx, accentCol, tokens.border, tokens.shadow, 9, 2, 2)
                        setTextColor(if (fid.isEmpty()) tokens.accentInk else Color.WHITE)
                    } else {
                        background = ThemeSystem.flatBox(ctx, tokens.inputBg, tokens.border, 9, 2)
                        setTextColor(tokens.text)
                    }
                    setOnClickListener {
                        selectedFolderId = fid
                        rebuildFolderChips()
                    }
                }
                chipsStrip.addView(chip)
            }
        }

        folderHead.addView(makeNeoBtn(ctx, tokens, "+ پوشه جدید", tokens.accent, tokens.accentInk, compact = true) {
            showFolderEditorDialog(ctx, host, null) { created ->
                selectedFolderId = created.id
                rebuildFolderChips()
                host.onLibraryChanged()
            }
        })
        body.addView(folderHead)
        body.addView(chipsScroll)
        rebuildFolderChips()

        // Tags & Notes (compact optional fields)
        val tagsEt = makeInput(ctx, tokens, "برچسب‌ها با ویرگول (اختیاری: امتحان، فصل ۲)").apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 8)
            }
        }
        val notesEt = makeInput(ctx, tokens, "توضیح کوتاه یا خلاصه (اختیاری)").apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 10)
            }
        }
        body.addView(tagsEt)
        body.addView(notesEt)

        // Optional SRT toggle when subtitles exist
        if (srt.isNotBlank()) {
            body.addView(NeoToggleCard(
                ctx,
                "ذخیره زیرنویس SRT همراه جلسه",
                "فایل .srt هم کنار متن داخل پوشه ذخیره می‌شود",
                includeSrt,
                tokens
            ) { includeSrt = it })
        }

        // Primary Action: Save inside App Library
        body.addView(makeNeoBtn(ctx, tokens, "📚 ذخیره در کتابخانه برنامه", tokens.primary, tokens.primaryInk) {
            val t = titleEt.text.toString().trim().ifBlank { defaultTitle }
            val res = LibraryStore.saveSession(
                ctx,
                folderId = selectedFolderId,
                title = t,
                transcript = transcript,
                srt = if (includeSrt) srt else "",
                source = source,
                lang = lang,
                durationSec = durationSec,
                tagsCsv = tagsEt.text.toString(),
                notes = notesEt.text.toString()
            )
            res.onSuccess { d ->
                Toast.makeText(ctx, "در «${d.item.folderName}» ذخیره شد", Toast.LENGTH_SHORT).show()
                host.onLibraryChanged()
                dlg.dismiss()
            }.onFailure { e ->
                Toast.makeText(ctx, e.message ?: "خطا در ذخیره", Toast.LENGTH_LONG).show()
            }
        }.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 10)
            }
        })

        // Divider + Optional External File Export (for users who just want a standalone file)
        body.addView(TextView(ctx).apply {
            text = "یا خروجی مستقیم به‌عنوان فایل معمولی (بدون کتابخانه):"
            setTextColor(tokens.muted)
            textSize = 11.5f
            typeface = ThemeSystem.fontMedium(ctx)
            setPadding(0, dp(ctx, 2), 0, dp(ctx, 6))
        })

        val extRow = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        extRow.addView(makeNeoBtn(ctx, tokens, "⬇ Downloads (TXT)", tokens.cardAlt, tokens.text, compact = true) {
            val stem = titleEt.text.toString().trim().ifBlank { defaultTitle }.substringBeforeLast('.')
            host.onExportToDownloads(transcript, "$stem.txt", "text/plain")
            dlg.dismiss()
        }.apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(ctx, 6) }
        })
        extRow.addView(makeNeoBtn(ctx, tokens, "📂 مسیر دلخواه (TXT)", tokens.inputBg, tokens.text, compact = true) {
            val stem = titleEt.text.toString().trim().ifBlank { defaultTitle }.substringBeforeLast('.')
            host.onExportChoosePath(transcript, "$stem.txt", "text/plain")
            dlg.dismiss()
        }.apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        body.addView(extRow)

        if (srt.isNotBlank()) {
            val srtRow = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                setPadding(0, dp(ctx, 6), 0, 0)
            }
            srtRow.addView(makeNeoBtn(ctx, tokens, "⬇ Downloads (SRT)", tokens.cardAlt, tokens.text, compact = true) {
                val stem = titleEt.text.toString().trim().ifBlank { defaultTitle }.substringBeforeLast('.')
                host.onExportToDownloads(srt, "$stem.srt", "application/x-subrip")
                dlg.dismiss()
            }.apply {
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(ctx, 6) }
            })
            srtRow.addView(makeNeoBtn(ctx, tokens, "📂 مسیر دلخواه (SRT)", tokens.inputBg, tokens.text, compact = true) {
                val stem = titleEt.text.toString().trim().ifBlank { defaultTitle }.substringBeforeLast('.')
                host.onExportChoosePath(srt, "$stem.srt", "application/x-subrip")
                dlg.dismiss()
            }.apply {
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            })
            body.addView(srtRow)
        }

        scroll.addView(body)
        shell.addView(scroll)
        dlg.setContentView(shell)
        dlg.show()
    }

    // =========================================================================
    // 2. Folder Create / Edit / Safe-Delete Dialog
    // =========================================================================
    fun showFolderEditorDialog(
        ctx: Context,
        host: LibraryHostCallbacks,
        existing: FolderItem?,
        onSaved: (FolderItem) -> Unit
    ) {
        val tokens = host.getTokens()
        val dlg = createNeoDialog(ctx, fullHeight = false)
        var pickedIcon = existing?.icon ?: "📚"
        var pickedColor = existing?.color ?: "#22C55E"

        val shell = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
            background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 14, 3, 5)
            setPadding(dp(ctx, 16), dp(ctx, 14), dp(ctx, 16), dp(ctx, 18))
        }

        val head = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(ctx, 10))
        }
        head.addView(TextView(ctx).apply {
            text = if (existing == null) "ساخت پوشه جدید" else "ویرایش پوشه"
            setTextColor(tokens.text)
            textSize = 16f
            typeface = ThemeSystem.fontExtraBold(ctx)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        head.addView(makeNeoBtn(ctx, tokens, "✕", tokens.inputBg, tokens.text, compact = true) { dlg.dismiss() })
        shell.addView(head)

        val nameEt = makeInput(ctx, tokens, "نام درس یا پروژه (مثلاً: اقتصاد کلان)", existing?.name.orEmpty()).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 10)
            }
        }
        shell.addView(nameEt)

        // Icon picker
        shell.addView(TextView(ctx).apply {
            text = "آیکون پوشه"
            setTextColor(tokens.text)
            textSize = 12f
            typeface = ThemeSystem.fontBold(ctx)
            setPadding(0, 0, 0, dp(ctx, 5))
        })
        val iconStrip = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        val iconScroll = HorizontalScrollView(ctx).apply {
            isHorizontalScrollBarEnabled = false
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 10)
            }
            addView(iconStrip)
        }
        fun refreshIcons() {
            iconStrip.removeAllViews()
            FOLDER_ICONS.forEach { ic ->
                val sel = ic == pickedIcon
                iconStrip.addView(Button(ctx).apply {
                    text = ic
                    textSize = 17f
                    minHeight = 0; minimumHeight = 0; minWidth = 0; minimumWidth = 0
                    setPadding(dp(ctx, 10), dp(ctx, 6), dp(ctx, 10), dp(ctx, 6))
                    layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        marginEnd = dp(ctx, 6)
                    }
                    background = if (sel) {
                        ThemeSystem.hardShadowBox(ctx, tokens.accent, tokens.border, tokens.shadow, 9, 2, 2)
                    } else {
                        ThemeSystem.flatBox(ctx, tokens.inputBg, tokens.border, 9, 2)
                    }
                    setOnClickListener {
                        pickedIcon = ic
                        refreshIcons()
                    }
                })
            }
        }
        refreshIcons()
        shell.addView(iconScroll)

        // Color picker
        shell.addView(TextView(ctx).apply {
            text = "رنگ پوشه"
            setTextColor(tokens.text)
            textSize = 12f
            typeface = ThemeSystem.fontBold(ctx)
            setPadding(0, 0, 0, dp(ctx, 6))
        })
        val colorRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 12)
            }
        }
        fun refreshColors() {
            colorRow.removeAllViews()
            FOLDER_COLORS.forEach { hex ->
                val sel = hex.equals(pickedColor, ignoreCase = true)
                val dot = View(ctx).apply {
                    val sz = dp(ctx, if (sel) 34 else 28)
                    layoutParams = LinearLayout.LayoutParams(sz, sz).apply {
                        marginEnd = dp(ctx, 8)
                        gravity = Gravity.CENTER_VERTICAL
                    }
                    background = GradientDrawable().apply {
                        shape = GradientDrawable.OVAL
                        setColor(safeColor(hex, tokens.primary))
                        setStroke(dp(ctx, if (sel) 4 else 2), tokens.border)
                    }
                    setOnClickListener {
                        pickedColor = hex
                        refreshColors()
                    }
                }
                colorRow.addView(dot)
            }
        }
        refreshColors()
        shell.addView(colorRow)

        // Folder-specific Hotwords
        shell.addView(TextView(ctx).apply {
            text = "کلیدواژه‌های تخصصی این درس (اختیاری)"
            setTextColor(tokens.text)
            textSize = 12f
            typeface = ThemeSystem.fontBold(ctx)
            setPadding(0, 0, 0, dp(ctx, 4))
        })
        val hwEt = makeInput(
            ctx, tokens,
            "مثلاً: کینز، تورم، سیاست پولی (با ویرگول)",
            existing?.hotwordsExtra.orEmpty()
        ).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 12)
            }
        }
        shell.addView(hwEt)

        val btnRow = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        btnRow.addView(makeNeoBtn(ctx, tokens, if (existing == null) "ساخت پوشه" else "ذخیره تغییرات", tokens.primary, tokens.primaryInk) {
            val nm = nameEt.text.toString().trim()
            if (nm.isEmpty()) {
                Toast.makeText(ctx, "نام پوشه را وارد کنید", Toast.LENGTH_SHORT).show()
                return@makeNeoBtn
            }
            val res = if (existing == null) {
                LibraryStore.createFolder(ctx, nm, pickedIcon, pickedColor, hwEt.text.toString())
            } else {
                LibraryStore.updateFolder(ctx, existing.id, nm, pickedIcon, pickedColor, hwEt.text.toString())
            }
            res.onSuccess { f ->
                Toast.makeText(ctx, if (existing == null) "پوشه «${f.name}» ساخته شد" else "پوشه به‌روزرسانی شد", Toast.LENGTH_SHORT).show()
                onSaved(f)
                dlg.dismiss()
            }.onFailure { e ->
                Toast.makeText(ctx, e.message ?: "خطا", Toast.LENGTH_LONG).show()
            }
        }.apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })

        if (existing != null) {
            btnRow.addView(makeNeoBtn(ctx, tokens, "حذف پوشه", tokens.danger, Color.parseColor("#111827")) {
                showDeleteFolderConfirm(ctx, host, existing) {
                    host.onLibraryChanged()
                    dlg.dismiss()
                }
            }.apply {
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    marginStart = dp(ctx, 8)
                }
            })
        }

        shell.addView(btnRow)
        dlg.setContentView(shell)
        dlg.show()
    }

    private fun showDeleteFolderConfirm(
        ctx: Context,
        host: LibraryHostCallbacks,
        folder: FolderItem,
        onDeleted: () -> Unit
    ) {
        val tokens = host.getTokens()
        val dlg = createNeoDialog(ctx, fullHeight = false)
        val shell = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
            background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 14, 3, 5)
            setPadding(dp(ctx, 16), dp(ctx, 14), dp(ctx, 16), dp(ctx, 18))
        }
        shell.addView(TextView(ctx).apply {
            text = "حذف پوشه «${folder.name}»"
            setTextColor(tokens.text)
            textSize = 15.5f
            typeface = ThemeSystem.fontExtraBold(ctx)
            setPadding(0, 0, 0, dp(ctx, 6))
        })
        shell.addView(TextView(ctx).apply {
            text = "تعداد جلسات داخل این پوشه: ${folder.sessionCount}. چطور حذف شود؟"
            setTextColor(tokens.muted)
            textSize = 12.5f
            typeface = ThemeSystem.fontRegular(ctx)
            setPadding(0, 0, 0, dp(ctx, 12))
        })
        shell.addView(makeNeoBtn(ctx, tokens, "حذف پوشه (انتقال جلسات به عمومی)", tokens.accent, tokens.accentInk) {
            LibraryStore.deleteFolder(ctx, folder.id, false).onSuccess {
                Toast.makeText(ctx, "پوشه حذف شد و جلسات به عمومی منتقل شدند", Toast.LENGTH_SHORT).show()
                dlg.dismiss()
                onDeleted()
            }
        }.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 8)
            }
        })
        shell.addView(makeNeoBtn(ctx, tokens, "حذف کامل پوشه و تمام فایل‌ها", tokens.danger, Color.parseColor("#111827")) {
            LibraryStore.deleteFolder(ctx, folder.id, true).onSuccess {
                Toast.makeText(ctx, "پوشه و فایل‌هایش حذف شدند", Toast.LENGTH_SHORT).show()
                dlg.dismiss()
                onDeleted()
            }
        }.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 8)
            }
        })
        shell.addView(makeNeoBtn(ctx, tokens, "انصراف", tokens.inputBg, tokens.text, compact = true) { dlg.dismiss() })
        dlg.setContentView(shell)
        dlg.show()
    }

    // =========================================================================
    // 3. Quick Target Folder Picker (for Live Studio & File Tabs Auto-Save + Hotwords)
    // =========================================================================
    fun showTargetFolderPicker(
        ctx: Context,
        host: LibraryHostCallbacks,
        currentFolderId: String,
        onPicked: (folderId: String) -> Unit
    ) {
        val tokens = host.getTokens()
        val dlg = createNeoDialog(ctx, fullHeight = false)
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
            text = "پوشه درس مقصد و کلیدواژه خودکار"
            setTextColor(tokens.text)
            textSize = 14.5f
            typeface = ThemeSystem.fontExtraBold(ctx)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        head.addView(makeNeoBtn(ctx, tokens, "+ جدید", tokens.accent, tokens.accentInk, compact = true) {
            showFolderEditorDialog(ctx, host, null) { created ->
                host.onLibraryChanged()
                onPicked(created.id)
                dlg.dismiss()
            }
        })
        shell.addView(head)

        shell.addView(TextView(ctx).apply {
            text = "در صورت انتخاب یک پوشه، کلیدواژه‌های تخصصی آن درس خودکار فعال شده و نتیجه تبدیل فایل نیز خودکار در آن ذخیره می‌شود."
            setTextColor(tokens.muted)
            textSize = 11.5f
            typeface = ThemeSystem.fontRegular(ctx)
            setPadding(0, 0, 0, dp(ctx, 10))
        })

        val listBox = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        val folders = LibraryStore.listFolders(ctx)

        fun addChoiceRow(fid: String, title: String, sub: String, dotColor: Int) {
            val selected = fid == currentFolderId
            val row = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = if (selected) {
                    ThemeSystem.hardShadowBox(ctx, tokens.cardAlt, tokens.border, tokens.shadow, 10, 2, 2)
                } else {
                    ThemeSystem.flatBox(ctx, tokens.inputBg, tokens.border, 10, 2)
                }
                setPadding(dp(ctx, 12), dp(ctx, 9), dp(ctx, 12), dp(ctx, 9))
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(ctx, 7)
                }
                setOnClickListener {
                    onPicked(fid)
                    dlg.dismiss()
                }
            }
            val dot = View(ctx).apply {
                layoutParams = LinearLayout.LayoutParams(dp(ctx, 14), dp(ctx, 14)).apply { marginEnd = dp(ctx, 9) }
                background = GradientDrawable().apply {
                    shape = GradientDrawable.OVAL
                    setColor(dotColor)
                    setStroke(dp(ctx, 2), tokens.border)
                }
            }
            val col = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            col.addView(TextView(ctx).apply {
                text = title
                setTextColor(tokens.text)
                textSize = 13f
                typeface = ThemeSystem.fontBold(ctx)
            })
            if (sub.isNotBlank()) {
                col.addView(TextView(ctx).apply {
                    text = sub
                    setTextColor(tokens.muted)
                    textSize = 11f
                    typeface = ThemeSystem.fontRegular(ctx)
                })
            }
            row.addView(dot)
            row.addView(col)
            if (selected) row.addView(makeBadge(ctx, tokens, "فعال ✓", tokens.primary, tokens.primaryInk))
            listBox.addView(row)
        }

        addChoiceRow("", "بدون پوشه مقصد (ذخیره دستی)", "فقط کلیدواژه‌های عمومی استفاده می‌شود", tokens.muted)
        folders.forEach { f ->
            val hwSub = if (f.hotwordsExtra.isNotBlank()) "کلیدواژه‌ها: ${f.hotwordsExtra.take(45)}" else "${f.sessionCount} جلسه"
            addChoiceRow(f.id, "${f.icon} ${f.name}", hwSub, safeColor(f.color, tokens.primary))
        }

        val sc = ScrollView(ctx).apply {
            addView(listBox)
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        }
        shell.addView(sc)
        dlg.setContentView(shell)
        dlg.show()
    }

    // =========================================================================
    // 4. Full In-App Session Reader, Editor, Speaker Renamer & Folder Mover
    // =========================================================================
    fun showSessionDetailDialog(
        ctx: Context,
        host: LibraryHostCallbacks,
        sessionId: String
    ) {
        val initialRes = LibraryStore.getSession(ctx, sessionId)
        val initial = initialRes.getOrElse {
            Toast.makeText(ctx, it.message ?: "جلسه باز نشد", Toast.LENGTH_SHORT).show()
            return
        }

        val tokens = host.getTokens()
        val dlg = createNeoDialog(ctx, fullHeight = true)

        var current = initial
        var pinned = current.item.pinned
        var showingSrt = false

        val shell = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
            background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 14, 3, 5)
            setPadding(dp(ctx, 13), dp(ctx, 11), dp(ctx, 13), dp(ctx, 15))
        }

        // Top Bar: Folder badge + Pin + Move + Delete + Close
        val topBar = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(ctx, 8))
        }
        val folderBadge = makeBadge(
            ctx, tokens,
            "${current.item.folderIcon} ${current.item.folderName}",
            safeColor(current.item.folderColor, tokens.primary),
            Color.WHITE
        )
        topBar.addView(folderBadge)
        topBar.addView(View(ctx).apply { layoutParams = LinearLayout.LayoutParams(0, 1, 1f) })

        val pinBtn = makeNeoBtn(
            ctx, tokens,
            if (pinned) "📌 پین" else "پین",
            if (pinned) tokens.accent else tokens.inputBg,
            if (pinned) tokens.accentInk else tokens.text,
            compact = true
        ) {
            pinned = !pinned
        }
        // We rebind pin visual inside listener below after var ref
        topBar.addView(pinBtn.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                marginEnd = dp(ctx, 5)
            }
        })
        val moveBtn = makeNeoBtn(ctx, tokens, "جابجایی", tokens.cardAlt, tokens.text, compact = true) {
            showTargetFolderPicker(ctx, host, current.item.folderId) { targetFid ->
                LibraryStore.moveSession(ctx, current.item.id, targetFid).onSuccess { moved ->
                    folderBadge.text = "${moved.folderIcon} ${moved.folderName}"
                    folderBadge.background = ThemeSystem.flatBox(ctx, safeColor(moved.folderColor, tokens.primary), tokens.border, 7, 2)
                    Toast.makeText(ctx, "به «${moved.folderName}» منتقل شد", Toast.LENGTH_SHORT).show()
                    host.onLibraryChanged()
                }
            }
        }.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                marginEnd = dp(ctx, 5)
            }
        }
        topBar.addView(moveBtn)
        topBar.addView(makeNeoBtn(ctx, tokens, "✕", tokens.danger, Color.parseColor("#111827"), compact = true) {
            dlg.dismiss()
        })
        shell.addView(topBar)

        pinBtn.setOnClickListener {
            pinned = !pinned
            pinBtn.text = if (pinned) "📌 پین" else "پین"
            pinBtn.setTextColor(if (pinned) tokens.accentInk else tokens.text)
            pinBtn.background = ThemeSystem.hardShadowBox(
                ctx, if (pinned) tokens.accent else tokens.inputBg, tokens.border, tokens.shadow, 8, 2, 2
            )
        }

        // Editable Title + Meta stats
        val titleEt = makeInput(ctx, tokens, "عنوان جلسه", current.item.title).apply {
            typeface = ThemeSystem.fontBold(ctx)
            textSize = 14.5f
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 6)
            }
        }
        shell.addView(titleEt)

        val metaTv = TextView(ctx).apply {
            text = "${current.item.wordCount} کلمه · ${readingMinsLabel(current.item.wordCount)} · ${fmtDate(current.item.updatedAt)}"
            setTextColor(tokens.muted)
            textSize = 11f
            typeface = ThemeSystem.fontMedium(ctx)
            setPadding(0, 0, 0, dp(ctx, 7))
        }
        shell.addView(metaTv)

        // Editable Tags & Notes compact row
        val metaRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 8)
            }
        }
        val tagsEt = makeInput(ctx, tokens, "برچسب‌ها (با ویرگول)", current.item.tags.joinToString("، ")).apply {
            textSize = 12f
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(ctx, 6) }
        }
        val notesEt = makeInput(ctx, tokens, "یادداشت کوتاه...", current.item.notes).apply {
            textSize = 12f
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        metaRow.addView(tagsEt)
        metaRow.addView(notesEt)
        shell.addView(metaRow)

        // Editor Text / SRT Switcher + Speaker Rename button
        val modeRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 8)
            }
        }
        var draftTranscript = current.transcript
        var draftSrt = current.srt

        val editorEt = EditText(ctx).apply {
            setText(draftTranscript)
            setTextColor(tokens.text)
            setHintTextColor(tokens.muted)
            textSize = host.getEditorFontSize()
            typeface = ThemeSystem.fontRegular(ctx)
            setLineSpacing(dp(ctx, 4).toFloat(), 1.18f)
            gravity = Gravity.TOP or Gravity.START
            isVerticalScrollBarEnabled = true
            background = ThemeSystem.flatBox(ctx, tokens.inputBg, tokens.border, 10, 2)
            setPadding(dp(ctx, 12), dp(ctx, 10), dp(ctx, 12), dp(ctx, 10))
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f).apply {
                bottomMargin = dp(ctx, 9)
            }
        }

        val txtTabBtn = makeNeoBtn(ctx, tokens, "متن جلسه", tokens.primary, tokens.primaryInk, compact = true) {}
        val srtTabBtn = makeNeoBtn(ctx, tokens, "زیرنویس SRT", tokens.inputBg, tokens.text, compact = true) {}
        val spkBtn = makeNeoBtn(ctx, tokens, "👥 نام", tokens.accent, tokens.accentInk, compact = true) {}
        val extSpkBtn = makeNeoBtn(ctx, tokens, "✂️ فقط ۱ نفر", tokens.info, Color.parseColor("#0F172A"), compact = true) {}

        fun syncModeBtns() {
            txtTabBtn.background = ThemeSystem.hardShadowBox(
                ctx, if (!showingSrt) tokens.primary else tokens.inputBg, tokens.border, tokens.shadow, 8, 2, 2
            )
            txtTabBtn.setTextColor(if (!showingSrt) tokens.primaryInk else tokens.text)
            srtTabBtn.background = ThemeSystem.hardShadowBox(
                ctx, if (showingSrt) tokens.primary else tokens.inputBg, tokens.border, tokens.shadow, 8, 2, 2
            )
            srtTabBtn.setTextColor(if (showingSrt) tokens.primaryInk else tokens.text)
            srtTabBtn.visibility = if (draftSrt.isNotBlank()) View.VISIBLE else View.GONE
            val hasSpk = current.speakers.isNotEmpty()
            spkBtn.visibility = if (hasSpk) View.VISIBLE else View.GONE
            extSpkBtn.visibility = if (hasSpk) View.VISIBLE else View.GONE
        }

        txtTabBtn.setOnClickListener {
            if (showingSrt) {
                draftSrt = editorEt.text.toString()
                showingSrt = false
                editorEt.setText(draftTranscript)
                syncModeBtns()
            }
        }
        srtTabBtn.setOnClickListener {
            if (!showingSrt && draftSrt.isNotBlank()) {
                draftTranscript = editorEt.text.toString()
                showingSrt = true
                editorEt.setText(draftSrt)
                syncModeBtns()
            }
        }
        spkBtn.setOnClickListener {
            if (showingSrt) draftSrt = editorEt.text.toString() else draftTranscript = editorEt.text.toString()
            showSpeakerRenameDialog(ctx, host, current.item.id, current.speakers) { updated ->
                current = updated
                draftTranscript = updated.transcript
                draftSrt = updated.srt
                editorEt.setText(if (showingSrt) draftSrt else draftTranscript)
                syncModeBtns()
                host.onLibraryChanged()
            }
        }

        modeRow.addView(txtTabBtn.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = dp(ctx, 6) }
        })
        modeRow.addView(srtTabBtn.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = dp(ctx, 6) }
        })
        extSpkBtn.setOnClickListener {
            showExtractSpeakerDialog(ctx, host, current) { created ->
                host.onLibraryChanged()
                dlg.dismiss()
                showSessionDetailDialog(ctx, host, created.item.id)
            }
        }

        modeRow.addView(View(ctx).apply { layoutParams = LinearLayout.LayoutParams(0, 1, 1f) })
        modeRow.addView(spkBtn.apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = dp(ctx, 5) }
        })
        modeRow.addView(extSpkBtn)
        syncModeBtns()
        shell.addView(modeRow)

        // Sticky Action Toolbar ABOVE Editor
        val actRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 8)
            }
        }
        actRow.addView(makeNeoBtn(ctx, tokens, "💾 ذخیره", tokens.primary, tokens.primaryInk, compact = true) {
            if (showingSrt) draftSrt = editorEt.text.toString() else draftTranscript = editorEt.text.toString()
            LibraryStore.updateSession(
                ctx,
                id = current.item.id,
                title = titleEt.text.toString().trim(),
                transcript = draftTranscript,
                srt = draftSrt,
                updateSrt = draftSrt.isNotBlank() || current.item.hasSrt,
                tagsCsv = tagsEt.text.toString(),
                notes = notesEt.text.toString(),
                pinned = pinned
            ).onSuccess { u ->
                current = u
                metaTv.text = "${u.item.wordCount} کلمه · ${readingMinsLabel(u.item.wordCount)} · ${fmtDate(u.item.updatedAt)}"
                syncModeBtns()
                Toast.makeText(ctx, "تغییرات ذخیره شد", Toast.LENGTH_SHORT).show()
                host.onLibraryChanged()
            }.onFailure { e ->
                Toast.makeText(ctx, e.message ?: "خطا در ذخیره", Toast.LENGTH_LONG).show()
            }
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1.15f).apply { marginEnd = dp(ctx, 5) } })

        actRow.addView(makeNeoBtn(ctx, tokens, "کپی", tokens.accent, tokens.accentInk, compact = true) {
            host.onCopyText(editorEt.text.toString())
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.85f).apply { marginEnd = dp(ctx, 5) } })

        actRow.addView(makeNeoBtn(ctx, tokens, "اشتراک", tokens.info, Color.parseColor("#0F172A"), compact = true) {
            host.onShareText(editorEt.text.toString())
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.9f).apply { marginEnd = dp(ctx, 5) } })

        actRow.addView(makeNeoBtn(ctx, tokens, "⬇ فایل", tokens.cardAlt, tokens.text, compact = true) {
            val content = editorEt.text.toString()
            val ext = if (showingSrt) "srt" else "txt"
            val mime = if (showingSrt) "application/x-subrip" else "text/plain"
            val stem = titleEt.text.toString().trim().ifBlank { "session" }
            host.onExportToDownloads(content, "$stem.$ext", mime)
        }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.9f).apply { marginEnd = dp(ctx, 5) } })

        actRow.addView(makeNeoBtn(ctx, tokens, "🗑", tokens.danger, Color.parseColor("#111827"), compact = true) {
            LibraryStore.deleteSession(ctx, current.item.id).onSuccess {
                Toast.makeText(ctx, "جلسه حذف شد", Toast.LENGTH_SHORT).show()
                host.onLibraryChanged()
                dlg.dismiss()
            }
        })
        shell.addView(actRow)
        shell.addView(editorEt)

        dlg.setContentView(shell)
        dlg.show()
    }

    // =========================================================================
    // 5. One-Click Speaker Rename Dialog
    // =========================================================================
    private fun showSpeakerRenameDialog(
        ctx: Context,
        host: LibraryHostCallbacks,
        sessionId: String,
        speakers: List<String>,
        onRenamed: (SessionDetail) -> Unit
    ) {
        val tokens = host.getTokens()
        val dlg = createNeoDialog(ctx, fullHeight = false)
        val shell = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
            background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 14, 3, 5)
            setPadding(dp(ctx, 16), dp(ctx, 14), dp(ctx, 16), dp(ctx, 18))
        }
        shell.addView(TextView(ctx).apply {
            text = "نام‌گذاری گویندگان (یک‌کلیکی)"
            setTextColor(tokens.text)
            textSize = 15.5f
            typeface = ThemeSystem.fontExtraBold(ctx)
            setPadding(0, 0, 0, dp(ctx, 4))
        })
        shell.addView(TextView(ctx).apply {
            text = "نام واقعی هر گوینده را بنویسید (مثلاً: استاد، دانشجو) تا در کل متن و زیرنویس SRT یک‌جا عوض شود:"
            setTextColor(tokens.muted)
            textSize = 11.5f
            typeface = ThemeSystem.fontRegular(ctx)
            setPadding(0, 0, 0, dp(ctx, 10))
        })

        val inputs = mutableListOf<Pair<String, EditText>>()
        speakers.forEach { spk ->
            val row = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(ctx, 8)
                }
            }
            row.addView(makeBadge(ctx, tokens, spk, tokens.cardAlt, tokens.text).apply {
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    marginEnd = dp(ctx, 8)
                }
            })
            val et = makeInput(ctx, tokens, "نام جدید برای $spk...", spk).apply {
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            inputs.add(Pair(spk, et))
            row.addView(et)
            shell.addView(row)
        }

        val btns = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(ctx, 6), 0, 0)
        }
        btns.addView(makeNeoBtn(ctx, tokens, "اعمال روی کل جلسه", tokens.primary, tokens.primaryInk) {
            val map = inputs.map { (oldLbl, et) -> Pair(oldLbl, et.text.toString().trim()) }
            LibraryStore.renameSpeakers(ctx, sessionId, map).onSuccess { updated ->
                Toast.makeText(ctx, "نام گویندگان به‌روزرسانی شد", Toast.LENGTH_SHORT).show()
                onRenamed(updated)
                dlg.dismiss()
            }.onFailure { e ->
                Toast.makeText(ctx, e.message ?: "خطا", Toast.LENGTH_LONG).show()
            }
        }.apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(ctx, 8) }
        })
        btns.addView(makeNeoBtn(ctx, tokens, "لغو", tokens.inputBg, tokens.text) { dlg.dismiss() })
        shell.addView(btns)
        dlg.setContentView(shell)
        dlg.show()
    }

    // =========================================================================
    // 5b. One-Click Extract Only Speaker X Dialog
    // =========================================================================
    private fun showExtractSpeakerDialog(
        ctx: Context,
        host: LibraryHostCallbacks,
        detail: SessionDetail,
        onExtracted: (SessionDetail) -> Unit
    ) {
        if (detail.speakers.isEmpty()) return
        val tokens = host.getTokens()
        val dlg = createNeoDialog(ctx, fullHeight = false)
        var chosen = detail.speakers.first()

        val shell = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutDirection = View.LAYOUT_DIRECTION_RTL
            background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 14, 3, 5)
            setPadding(dp(ctx, 16), dp(ctx, 14), dp(ctx, 16), dp(ctx, 18))
        }
        shell.addView(TextView(ctx).apply {
            text = "✂️ استخراج خالص یک گوینده"
            setTextColor(tokens.text); textSize = 15.5f; typeface = ThemeSystem.fontExtraBold(ctx)
            setPadding(0, 0, 0, dp(ctx, 4))
        })
        shell.addView(TextView(ctx).apply {
            text = "فقط صحبت‌های گوینده انتخاب‌شده (بدون بقیه افراد) به‌عنوان یک جلسه جدید در همین پوشه ساخته می‌شود:"
            setTextColor(tokens.muted); textSize = 11.5f; typeface = ThemeSystem.fontRegular(ctx)
            setPadding(0, 0, 0, dp(ctx, 10))
        })

        val titleEt = makeInput(ctx, tokens, "عنوان جلسه جدید...", "${detail.item.title} — فقط $chosen").apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 10)
            }
        }

        val chipsStrip = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        val chipsScroll = HorizontalScrollView(ctx).apply {
            isHorizontalScrollBarEnabled = false
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 10)
            }
            addView(chipsStrip)
        }
        fun refreshChips() {
            chipsStrip.removeAllViews()
            detail.speakers.forEach { spk ->
                val act = spk == chosen
                chipsStrip.addView(makeNeoBtn(
                    ctx, tokens, "👤 $spk",
                    if (act) tokens.primary else tokens.inputBg,
                    if (act) tokens.primaryInk else tokens.text,
                    compact = true
                ) {
                    chosen = spk
                    titleEt.setText("${detail.item.title} — فقط $spk")
                    refreshChips()
                }.apply {
                    layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        marginEnd = dp(ctx, 6)
                    }
                })
            }
        }
        refreshChips()
        shell.addView(chipsScroll)
        shell.addView(titleEt)

        val btns = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        btns.addView(makeNeoBtn(ctx, tokens, "ساخت جزوه خالص", tokens.primary, tokens.primaryInk) {
            LibraryStore.extractSpeaker(ctx, detail.item.id, chosen, titleEt.text.toString().trim()).onSuccess { created ->
                Toast.makeText(ctx, "جزوه خالص «$chosen» ساخته شد", Toast.LENGTH_SHORT).show()
                dlg.dismiss()
                onExtracted(created)
            }.onFailure { e ->
                Toast.makeText(ctx, e.message ?: "خطا", Toast.LENGTH_LONG).show()
            }
        }.apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(ctx, 8) }
        })
        btns.addView(makeNeoBtn(ctx, tokens, "لغو", tokens.inputBg, tokens.text) { dlg.dismiss() })
        shell.addView(btns)
        dlg.setContentView(shell)
        dlg.show()
    }

    // =========================================================================
    // 6. Library Tab Controller (Search + Color Folders + Session List + Merge Booklet)
    // =========================================================================
    class LibraryTabController(
        private val ctx: Context,
        private val host: LibraryHostCallbacks
    ) {
        private var selectedFilter: String = "__all__" // "__all__", "" (inbox), or folderId
        private var searchQuery: String = ""
        private var mergeMode: Boolean = false
        private val selectedForMerge = linkedSetOf<String>()

        private lateinit var foldersWrap: LinearLayout
        private lateinit var sessionsWrap: LinearLayout
        private lateinit var listHeaderTv: TextView
        private lateinit var editFolderBtn: Button
        private lateinit var mergeToggleBtn: Button
        private lateinit var mergeActionBar: LinearLayout
        private lateinit var mergeCountTv: TextView

        fun buildView(): View {
            val tokens = host.getTokens()
            val root = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }

            // 1. Search + New Folder Card
            val topCard = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 13, 3, 4)
                setPadding(dp(ctx, 13), dp(ctx, 12), dp(ctx, 13), dp(ctx, 16))
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(ctx, 11)
                }
            }
            val titleRow = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, 0, 0, dp(ctx, 8))
            }
            titleRow.addView(TextView(ctx).apply {
                text = "کتابخانه جزوه‌ها و جلسات"
                setTextColor(tokens.text)
                textSize = 15.5f
                typeface = ThemeSystem.fontExtraBold(ctx)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            })
            titleRow.addView(makeNeoBtn(ctx, tokens, "+ پوشه جدید", tokens.primary, tokens.primaryInk, compact = true) {
                showFolderEditorDialog(ctx, host, null) { created ->
                    selectedFilter = created.id
                    refresh()
                    host.onLibraryChanged()
                }
            })
            topCard.addView(titleRow)

            // Global Offline Search Input
            val searchEt = makeInput(ctx, tokens, "🔍 جستجو در کل جزوه‌ها، عنوان‌ها و برچسب‌ها...", searchQuery).apply {
                addTextChangedListener(object : TextWatcher {
                    override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                    override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                    override fun afterTextChanged(s: Editable?) {
                        searchQuery = s?.toString().orEmpty().trim()
                        renderSessions()
                    }
                })
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(ctx, 10)
                }
            }
            topCard.addView(searchEt)

            // Color-coded Folder Chips
            foldersWrap = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
            }
            val folderScroll = HorizontalScrollView(ctx).apply {
                isHorizontalScrollBarEnabled = false
                addView(foldersWrap)
            }
            topCard.addView(folderScroll)
            root.addView(topCard)

            // 2. Sessions List + Merge Mode Card
            val listCard = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                background = ThemeSystem.hardShadowBox(ctx, tokens.card, tokens.border, tokens.shadow, 13, 3, 4)
                setPadding(dp(ctx, 13), dp(ctx, 12), dp(ctx, 13), dp(ctx, 16))
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(ctx, 12)
                }
            }

            val barRow = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, 0, 0, dp(ctx, 8))
            }
            listHeaderTv = TextView(ctx).apply {
                setTextColor(tokens.text)
                textSize = 13.5f
                typeface = ThemeSystem.fontExtraBold(ctx)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            editFolderBtn = makeNeoBtn(ctx, tokens, "ویرایش پوشه", tokens.cardAlt, tokens.text, compact = true) {
                val f = LibraryStore.listFolders(ctx).find { it.id == selectedFilter } ?: return@makeNeoBtn
                showFolderEditorDialog(ctx, host, f) {
                    refresh()
                    host.onLibraryChanged()
                }
            }.apply {
                visibility = View.GONE
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    marginEnd = dp(ctx, 5)
                }
            }
            mergeToggleBtn = makeNeoBtn(ctx, tokens, "📑 ادغام", tokens.accent, tokens.accentInk, compact = true) {
                mergeMode = !mergeMode
                selectedForMerge.clear()
                renderSessions()
            }
            barRow.addView(listHeaderTv)
            barRow.addView(editFolderBtn)
            barRow.addView(mergeToggleBtn)
            listCard.addView(barRow)

            // Merge Booklet Export Bar (visible only in Merge Mode)
            mergeActionBar = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                background = ThemeSystem.flatBox(ctx, tokens.cardAlt, tokens.border, 10, 2)
                setPadding(dp(ctx, 10), dp(ctx, 8), dp(ctx, 10), dp(ctx, 8))
                visibility = View.GONE
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(ctx, 10)
                }
            }
            mergeCountTv = TextView(ctx).apply {
                text = "جلسات مورد نظر برای ساخت جزوه یکپارچه را لمس کنید"
                setTextColor(tokens.text)
                textSize = 12f
                typeface = ThemeSystem.fontBold(ctx)
                setPadding(0, 0, 0, dp(ctx, 6))
            }
            val mergeBtns = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
            mergeBtns.addView(makeNeoBtn(ctx, tokens, "جزوه MD", tokens.primary, tokens.primaryInk, compact = true) {
                exportMerged("md")
            }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(ctx, 5) } })
            mergeBtns.addView(makeNeoBtn(ctx, tokens, "جزوه TXT", tokens.accent, tokens.accentInk, compact = true) {
                exportMerged("txt")
            }.apply { layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(ctx, 5) } })
            mergeBtns.addView(makeNeoBtn(ctx, tokens, "کپی", tokens.info, Color.parseColor("#0F172A"), compact = true) {
                if (selectedForMerge.isEmpty()) { Toast.makeText(ctx, "جلسه‌ای انتخاب نشده", Toast.LENGTH_SHORT).show(); return@makeNeoBtn }
                LibraryStore.mergeSessions(ctx, selectedForMerge.toList(), "txt").onSuccess { merged ->
                    host.onCopyText(merged)
                }
            })
            mergeActionBar.addView(mergeCountTv)
            mergeActionBar.addView(mergeBtns)
            listCard.addView(mergeActionBar)

            sessionsWrap = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
            listCard.addView(sessionsWrap)
            root.addView(listCard)

            refresh()
            return root
        }

        private fun exportMerged(fmt: String) {
            if (selectedForMerge.isEmpty()) {
                Toast.makeText(ctx, "حداقل یک جلسه انتخاب کنید", Toast.LENGTH_SHORT).show()
                return
            }
            LibraryStore.mergeSessions(ctx, selectedForMerge.toList(), fmt).onSuccess { merged ->
                val ext = if (fmt == "md") "md" else "txt"
                val mime = if (fmt == "md") "text/markdown" else "text/plain"
                val name = "green-voice-booklet.$ext"
                host.onExportToDownloads(merged, name, mime)
                mergeMode = false
                selectedForMerge.clear()
                renderSessions()
            }.onFailure { e ->
                Toast.makeText(ctx, e.message ?: "خطا در ادغام", Toast.LENGTH_SHORT).show()
            }
        }

        fun refresh() {
            if (!::foldersWrap.isInitialized) return
            renderFolders()
            renderSessions()
        }

        private fun renderFolders() {
            val tokens = host.getTokens()
            foldersWrap.removeAllViews()
            val folders = LibraryStore.listFolders(ctx)
            if (selectedFilter != "__all__" && selectedFilter != "" && folders.none { it.id == selectedFilter }) {
                selectedFilter = "__all__"
            }

            fun addFolderPill(id: String, label: String, colorHex: String, subCount: String?) {
                val active = selectedFilter == id
                val colInt = safeColor(colorHex, tokens.primary)
                val pill = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    background = if (active) {
                        ThemeSystem.hardShadowBox(ctx, colInt, tokens.border, tokens.shadow, 10, 2, 2)
                    } else {
                        ThemeSystem.flatBox(ctx, tokens.inputBg, tokens.border, 10, 2)
                    }
                    setPadding(dp(ctx, 11), dp(ctx, 7), dp(ctx, 11), dp(ctx, 7))
                    layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        marginEnd = dp(ctx, 7)
                    }
                    setOnClickListener {
                        selectedFilter = id
                        renderFolders()
                        renderSessions()
                    }
                }
                if (!active && id != "__all__") {
                    pill.addView(View(ctx).apply {
                        layoutParams = LinearLayout.LayoutParams(dp(ctx, 10), dp(ctx, 10)).apply { marginEnd = dp(ctx, 6) }
                        background = GradientDrawable().apply {
                            shape = GradientDrawable.OVAL
                            setColor(colInt)
                            setStroke(dp(ctx, 1), tokens.border)
                        }
                    })
                }
                pill.addView(TextView(ctx).apply {
                    text = if (subCount != null) "$label ($subCount)" else label
                    setTextColor(if (active) Color.WHITE else tokens.text)
                    textSize = 12f
                    typeface = ThemeSystem.fontBold(ctx)
                })
                foldersWrap.addView(pill)
            }

            addFolderPill("__all__", "همه", "#111827", null)
            addFolderPill("", "📥 عمومی", "#6B7280", null)
            folders.forEach { f ->
                addFolderPill(f.id, "${f.icon} ${f.name}", f.color, f.sessionCount.toString())
            }
        }

        private fun renderSessions() {
            val tokens = host.getTokens()
            sessionsWrap.removeAllViews()

            val folders = LibraryStore.listFolders(ctx)
            val activeFolder = folders.find { it.id == selectedFilter }
            editFolderBtn.visibility = if (activeFolder != null && searchQuery.isBlank()) View.VISIBLE else View.GONE
            mergeActionBar.visibility = if (mergeMode) View.VISIBLE else View.GONE
            mergeToggleBtn.text = if (mergeMode) "لغو ادغام" else "📑 ادغام"
            mergeCountTv.text = if (selectedForMerge.isEmpty()) {
                "جلسات مورد نظر برای ساخت جزوه یکپارچه را انتخاب کنید:"
            } else {
                "${selectedForMerge.size} جلسه برای ادغام انتخاب شد"
            }

            if (searchQuery.isNotBlank()) {
                val hits = LibraryStore.search(ctx, searchQuery)
                listHeaderTv.text = "نتایج جستجو (${hits.size})"
                if (hits.isEmpty()) {
                    sessionsWrap.addView(emptyHint("موردی برای «$searchQuery» پیدا نشد."))
                    return
                }
                hits.forEach { hit ->
                    sessionsWrap.addView(buildSessionCard(hit.session, hit.snippet))
                }
                return
            }

            val sessions = LibraryStore.listSessions(ctx, selectedFilter)
            listHeaderTv.text = when {
                selectedFilter == "__all__" -> "همه جلسات (${sessions.size})"
                selectedFilter.isEmpty() -> "عمومی (${sessions.size})"
                else -> "${activeFolder?.icon ?: ""} ${activeFolder?.name ?: ""} (${sessions.size})"
            }

            if (sessions.isEmpty()) {
                sessionsWrap.addView(
                    emptyHint("هنوز جلسه‌ای اینجا ذخیره نشده است.\nپس از تبدیل فایل یا استودیو زنده، روی «ذخیره» بزنید و این پوشه را انتخاب کنید.")
                )
                return
            }
            sessions.forEach { item ->
                sessionsWrap.addView(buildSessionCard(item, item.excerpt))
            }
        }

        private fun emptyHint(msg: String): TextView {
            val tokens = host.getTokens()
            return TextView(ctx).apply {
                text = msg
                setTextColor(tokens.muted)
                textSize = 12.5f
                typeface = ThemeSystem.fontRegular(ctx)
                setLineSpacing(dp(ctx, 3).toFloat(), 1.15f)
                gravity = Gravity.CENTER
                background = ThemeSystem.flatBox(ctx, tokens.inputBg, tokens.border, 10, 2)
                setPadding(dp(ctx, 14), dp(ctx, 18), dp(ctx, 14), dp(ctx, 18))
            }
        }

        private fun buildSessionCard(s: SessionItem, snippet: String): View {
            val tokens = host.getTokens()
            val isPicked = selectedForMerge.contains(s.id)
            val card = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                background = if (isPicked) {
                    ThemeSystem.hardShadowBox(ctx, tokens.cardAlt, tokens.primary, tokens.shadow, 11, 3, 3)
                } else {
                    ThemeSystem.flatBox(ctx, tokens.inputBg, tokens.border, 11, 2)
                }
                setPadding(dp(ctx, 12), dp(ctx, 10), dp(ctx, 12), dp(ctx, 10))
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = dp(ctx, 8)
                }
                setOnClickListener {
                    if (mergeMode) {
                        if (selectedForMerge.contains(s.id)) selectedForMerge.remove(s.id) else selectedForMerge.add(s.id)
                        renderSessions()
                    } else {
                        showSessionDetailDialog(ctx, host, s.id)
                    }
                }
            }

            // Header row: checkbox (if merge) + pin + title + folder badge
            val top = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, 0, 0, dp(ctx, 5))
            }
            if (mergeMode) {
                top.addView(makeBadge(
                    ctx, tokens,
                    if (isPicked) "✓" else " ",
                    if (isPicked) tokens.primary else tokens.card,
                    if (isPicked) tokens.primaryInk else tokens.text
                ).apply {
                    layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        marginEnd = dp(ctx, 7)
                    }
                })
            }
            val titlePrefix = if (s.pinned) "📌 " else ""
            top.addView(TextView(ctx).apply {
                text = titlePrefix + s.title
                setTextColor(tokens.text)
                textSize = 13.5f
                typeface = ThemeSystem.fontExtraBold(ctx)
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginEnd = dp(ctx, 6)
                }
            })
            if (s.hasSrt) {
                top.addView(makeBadge(ctx, tokens, "SRT", tokens.accent, tokens.accentInk).apply {
                    layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        marginEnd = dp(ctx, 5)
                    }
                })
            }
            top.addView(makeBadge(ctx, tokens, "${s.folderIcon} ${s.folderName}", safeColor(s.folderColor, tokens.primary), Color.WHITE))
            card.addView(top)

            // Excerpt / search match snippet
            if (snippet.isNotBlank()) {
                card.addView(TextView(ctx).apply {
                    text = snippet
                    setTextColor(tokens.muted)
                    textSize = 12f
                    typeface = ThemeSystem.fontRegular(ctx)
                    maxLines = 2
                    ellipsize = TextUtils.TruncateAt.END
                    setLineSpacing(dp(ctx, 2).toFloat(), 1.1f)
                    setPadding(0, 0, 0, dp(ctx, 6))
                })
            }

            // Footer meta
            val tagsSuffix = if (s.tags.isNotEmpty()) " · #${s.tags.take(3).joinToString(" #")}" else ""
            card.addView(TextView(ctx).apply {
                text = "${s.wordCount} کلمه · ${readingMinsLabel(s.wordCount)} · ${fmtDate(s.updatedAt)}$tagsSuffix"
                setTextColor(tokens.muted)
                textSize = 10.5f
                typeface = ThemeSystem.fontMedium(ctx)
            })
            return card
        }
    }
}