package com.irjavad.greenvoice

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

data class FolderItem(
    val id: String,
    val name: String,
    val slug: String,
    val icon: String,
    val color: String,
    val hotwordsExtra: String,
    val sessionCount: Int,
    val totalWords: Int,
    val dirPath: String
)

data class SessionItem(
    val id: String,
    val folderId: String,
    val title: String,
    val source: String,
    val lang: String,
    val durationSec: Double,
    val wordCount: Int,
    val charCount: Int,
    val hasSrt: Boolean,
    val pinned: Boolean,
    val tags: List<String>,
    val notes: String,
    val excerpt: String,
    val createdAt: Long,
    val updatedAt: Long,
    val folderName: String,
    val folderColor: String,
    val folderIcon: String,
    val txtPath: String,
    val srtPath: String?
)

data class SessionDetail(
    val item: SessionItem,
    val transcript: String,
    val srt: String,
    val speakers: List<String>
)

data class SearchHitItem(
    val session: SessionItem,
    val snippet: String,
    val matchIn: String
)

object LibraryStore {
    @Volatile
    private var initialized = false

    fun libraryDir(context: Context): File {
        val dir = File(context.filesDir, "library")
        if (!dir.exists()) dir.mkdirs()
        return dir
    }

    @Synchronized
    fun ensureInit(context: Context) {
        if (!initialized) {
            NativeEngine.nativeLibInit(libraryDir(context).absolutePath)
            initialized = true
        }
    }

    private fun parseFolder(o: JSONObject): FolderItem = FolderItem(
        id = o.optString("id", ""),
        name = o.optString("name", ""),
        slug = o.optString("slug", ""),
        icon = o.optString("icon", "📚").ifBlank { "📚" },
        color = o.optString("color", "#22C55E").ifBlank { "#22C55E" },
        hotwordsExtra = o.optString("hotwords_extra", ""),
        sessionCount = o.optInt("session_count", 0),
        totalWords = o.optInt("total_words", 0),
        dirPath = o.optString("dir_path", "")
    )

    private fun parseStringList(arr: JSONArray?): List<String> {
        if (arr == null) return emptyList()
        val out = ArrayList<String>(arr.length())
        for (i in 0 until arr.length()) {
            val v = arr.optString(i, "").trim()
            if (v.isNotEmpty()) out.add(v)
        }
        return out
    }

    private fun parseSession(o: JSONObject): SessionItem = SessionItem(
        id = o.optString("id", ""),
        folderId = o.optString("folder_id", ""),
        title = o.optString("title", ""),
        source = o.optString("source", "manual"),
        lang = o.optString("lang", "fa"),
        durationSec = o.optDouble("duration_sec", 0.0),
        wordCount = o.optInt("word_count", 0),
        charCount = o.optInt("char_count", 0),
        hasSrt = o.optBoolean("has_srt", false),
        pinned = o.optBoolean("pinned", false),
        tags = parseStringList(o.optJSONArray("tags")),
        notes = o.optString("notes", ""),
        excerpt = o.optString("excerpt", ""),
        createdAt = o.optLong("created_at", 0L),
        updatedAt = o.optLong("updated_at", 0L),
        folderName = o.optString("folder_name", "عمومی"),
        folderColor = o.optString("folder_color", "#6B7280"),
        folderIcon = o.optString("folder_icon", "📥"),
        txtPath = o.optString("txt_path", ""),
        srtPath = if (o.isNull("srt_path")) null else o.optString("srt_path", "").ifBlank { null }
    )

    private fun parseDetail(o: JSONObject): SessionDetail = SessionDetail(
        item = parseSession(o),
        transcript = o.optString("transcript", ""),
        srt = o.optString("srt", ""),
        speakers = parseStringList(o.optJSONArray("speakers"))
    )

    fun listFolders(context: Context): List<FolderItem> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeLibListFolders())
        if (!root.optBoolean("ok", false)) return emptyList()
        val arr = root.optJSONArray("data") ?: return emptyList()
        return (0 until arr.length()).map { parseFolder(arr.getJSONObject(it)) }
    }

    fun createFolder(
        context: Context,
        name: String,
        icon: String,
        color: String,
        hotwordsExtra: String
    ): Result<FolderItem> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeLibCreateFolder(name, icon, color, hotwordsExtra))
        return if (root.optBoolean("ok", false)) {
            Result.success(parseFolder(root.getJSONObject("data")))
        } else {
            Result.failure(IllegalStateException(root.optString("error", "خطا در ساخت پوشه")))
        }
    }

    fun updateFolder(
        context: Context,
        id: String,
        name: String,
        icon: String,
        color: String,
        hotwordsExtra: String
    ): Result<FolderItem> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeLibUpdateFolder(id, name, icon, color, hotwordsExtra))
        return if (root.optBoolean("ok", false)) {
            Result.success(parseFolder(root.getJSONObject("data")))
        } else {
            Result.failure(IllegalStateException(root.optString("error", "خطا در ویرایش پوشه")))
        }
    }

    fun deleteFolder(context: Context, id: String, deleteFiles: Boolean): Result<Unit> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeLibDeleteFolder(id, deleteFiles))
        return if (root.optBoolean("ok", false)) {
            Result.success(Unit)
        } else {
            Result.failure(IllegalStateException(root.optString("error", "خطا در حذف پوشه")))
        }
    }

    fun listSessions(context: Context, folderFilter: String = "__all__"): List<SessionItem> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeLibListSessions(folderFilter))
        if (!root.optBoolean("ok", false)) return emptyList()
        val arr = root.optJSONArray("data") ?: return emptyList()
        return (0 until arr.length()).map { parseSession(arr.getJSONObject(it)) }
    }

    fun getSession(context: Context, id: String): Result<SessionDetail> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeLibGetSession(id))
        return if (root.optBoolean("ok", false)) {
            Result.success(parseDetail(root.getJSONObject("data")))
        } else {
            Result.failure(IllegalStateException(root.optString("error", "جلسه پیدا نشد")))
        }
    }

    fun saveSession(
        context: Context,
        folderId: String,
        title: String,
        transcript: String,
        srt: String,
        source: String,
        lang: String,
        durationSec: Float,
        tagsCsv: String,
        notes: String
    ): Result<SessionDetail> {
        ensureInit(context)
        val root = JSONObject(
            NativeEngine.nativeLibSaveSession(
                folderId, title, transcript, srt, source, lang, durationSec, tagsCsv, notes
            )
        )
        return if (root.optBoolean("ok", false)) {
            Result.success(parseDetail(root.getJSONObject("data")))
        } else {
            Result.failure(IllegalStateException(root.optString("error", "ذخیره جلسه ناموفق بود")))
        }
    }

    fun updateSession(
        context: Context,
        id: String,
        title: String,
        transcript: String,
        srt: String,
        updateSrt: Boolean,
        tagsCsv: String,
        notes: String,
        pinned: Boolean
    ): Result<SessionDetail> {
        ensureInit(context)
        val root = JSONObject(
            NativeEngine.nativeLibUpdateSession(
                id, title, transcript, srt, updateSrt, tagsCsv, notes, pinned
            )
        )
        return if (root.optBoolean("ok", false)) {
            Result.success(parseDetail(root.getJSONObject("data")))
        } else {
            Result.failure(IllegalStateException(root.optString("error", "ذخیره تغییرات ناموفق بود")))
        }
    }

    fun moveSession(context: Context, id: String, targetFolderId: String): Result<SessionItem> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeLibMoveSession(id, targetFolderId))
        return if (root.optBoolean("ok", false)) {
            Result.success(parseSession(root.getJSONObject("data")))
        } else {
            Result.failure(IllegalStateException(root.optString("error", "جابجایی جلسه ناموفق بود")))
        }
    }

    fun deleteSession(context: Context, id: String): Result<Unit> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeLibDeleteSession(id))
        return if (root.optBoolean("ok", false)) {
            Result.success(Unit)
        } else {
            Result.failure(IllegalStateException(root.optString("error", "حذف جلسه ناموفق بود")))
        }
    }

    fun renameSpeakers(context: Context, id: String, mappings: List<Pair<String, String>>): Result<SessionDetail> {
        ensureInit(context)
        val arr = JSONArray()
        mappings.forEach { (oldLbl, newLbl) ->
            val pair = JSONArray()
            pair.put(oldLbl)
            pair.put(newLbl)
            arr.put(pair)
        }
        val root = JSONObject(NativeEngine.nativeLibRenameSpeakers(id, arr.toString()))
        return if (root.optBoolean("ok", false)) {
            Result.success(parseDetail(root.getJSONObject("data")))
        } else {
            Result.failure(IllegalStateException(root.optString("error", "تغییر نام گویندگان ناموفق بود")))
        }
    }

    fun extractSpeaker(context: Context, id: String, speaker: String, newTitle: String): Result<SessionDetail> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeLibExtractSpeaker(id, speaker, newTitle))
        return if (root.optBoolean("ok", false)) {
            Result.success(parseDetail(root.getJSONObject("data")))
        } else {
            Result.failure(IllegalStateException(root.optString("error", "استخراج گوینده ناموفق بود")))
        }
    }

    fun search(context: Context, query: String): List<SearchHitItem> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeLibSearch(query))
        if (!root.optBoolean("ok", false)) return emptyList()
        val arr = root.optJSONArray("data") ?: return emptyList()
        return (0 until arr.length()).map { i ->
            val o = arr.getJSONObject(i)
            SearchHitItem(
                session = parseSession(o.getJSONObject("session")),
                snippet = o.optString("snippet", ""),
                matchIn = o.optString("match_in", "transcript")
            )
        }
    }

    fun mergeSessions(context: Context, ids: List<String>, format: String): Result<String> {
        ensureInit(context)
        val arr = JSONArray()
        ids.forEach { arr.put(it) }
        val root = JSONObject(NativeEngine.nativeLibMergeSessions(arr.toString(), format))
        return if (root.optBoolean("ok", false)) {
            Result.success(root.optString("data", ""))
        } else {
            Result.failure(IllegalStateException(root.optString("error", "ادغام جلسات ناموفق بود")))
        }
    }

    fun combinedHotwords(context: Context, globalHotwords: String, folderId: String): String {
        if (folderId.isBlank()) return globalHotwords
        val folder = listFolders(context).find { it.id == folderId } ?: return globalHotwords
        val extra = folder.hotwordsExtra.trim()
        if (extra.isEmpty()) return globalHotwords
        return if (globalHotwords.isBlank()) extra else "$globalHotwords، $extra"
    }
}