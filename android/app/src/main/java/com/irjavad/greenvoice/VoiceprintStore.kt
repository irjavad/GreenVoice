package com.irjavad.greenvoice

import android.content.Context
import org.json.JSONObject
import java.io.File

data class VoiceprintItem(
    val id: String,
    val name: String,
    val durationSec: Float,
    val createdAt: Long,
    val dim: Int
)

object VoiceprintStore {
    @Volatile
    private var initialized = false

    fun voiceprintsFile(context: Context): File = File(context.filesDir, "voiceprints.json")

    @Synchronized
    fun ensureInit(context: Context) {
        if (!initialized) {
            NativeEngine.nativeVpInit(voiceprintsFile(context).absolutePath)
            initialized = true
        }
    }

    private fun parse(o: JSONObject): VoiceprintItem = VoiceprintItem(
        id = o.optString("id", ""),
        name = o.optString("name", ""),
        durationSec = o.optDouble("duration_sec", 5.0).toFloat(),
        createdAt = o.optLong("created_at", 0L),
        dim = o.optInt("dim", 192)
    )

    fun list(context: Context): List<VoiceprintItem> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeVpList())
        if (!root.optBoolean("ok", false)) return emptyList()
        val arr = root.optJSONArray("data") ?: return emptyList()
        return (0 until arr.length()).map { parse(arr.getJSONObject(it)) }
    }

    fun enroll(context: Context, name: String, pcm16k: FloatArray): Result<VoiceprintItem> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeVpEnroll(name, pcm16k))
        return if (root.optBoolean("ok", false)) {
            Result.success(parse(root.getJSONObject("data")))
        } else {
            Result.failure(IllegalStateException(root.optString("error", "ثبت پروفایل صدا ناموفق بود")))
        }
    }

    fun rename(context: Context, id: String, newName: String): Result<VoiceprintItem> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeVpRename(id, newName))
        return if (root.optBoolean("ok", false)) {
            Result.success(parse(root.getJSONObject("data")))
        } else {
            Result.failure(IllegalStateException(root.optString("error", "تغییر نام ناموفق بود")))
        }
    }

    fun delete(context: Context, id: String): Result<Unit> {
        ensureInit(context)
        val root = JSONObject(NativeEngine.nativeVpDelete(id))
        return if (root.optBoolean("ok", false)) {
            Result.success(Unit)
        } else {
            Result.failure(IllegalStateException(root.optString("error", "حذف پروفایل صدا ناموفق بود")))
        }
    }

    fun findName(context: Context, id: String): String? {
        if (id.isBlank()) return null
        return list(context).find { it.id == id }?.name
    }
}
