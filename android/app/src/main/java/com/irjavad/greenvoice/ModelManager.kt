package com.irjavad.greenvoice

import android.content.Context
import java.io.File
import java.io.FileOutputStream

object ModelManager {
    private val EXPECTED_FILES = listOf(
        "silero_vad.onnx",
        "tinypar.tpar",
        "tinylid.bin",
        "fa.tzf",
        "en-fa.tzf",
        "en-ru-uk.tzf",
        "campplus.onnx"
    )

    fun modelsDir(context: Context): File {
        val dir = File(context.filesDir, "models")
        if (!dir.exists()) dir.mkdirs()
        return dir
    }

    fun isReady(context: Context): Boolean {
        val dir = modelsDir(context)
        return File(dir, "silero_vad.onnx").length() > 10_000 &&
            File(dir, "fa.tzf").length() > 10_000
    }

    @Synchronized
    fun ensureUnpacked(context: Context, onProgress: (Int, Int, String) -> Unit = { _, _, _ -> }): File {
        val dir = modelsDir(context)
        val assetFiles = context.assets.list("models")?.toList().orEmpty()
        val toCopy = EXPECTED_FILES.filter { it in assetFiles }
        val total = toCopy.size.coerceAtLeast(1)

        toCopy.forEachIndexed { idx, name ->
            val dst = File(dir, name)
            onProgress(idx + 1, total, name)
            if (dst.exists() && dst.length() > 10_000) return@forEachIndexed
            val tmp = File(dir, "$name.tmp")
            context.assets.open("models/$name").use { input ->
                FileOutputStream(tmp).use { output ->
                    val buf = ByteArray(65536)
                    while (true) {
                        val n = input.read(buf)
                        if (n <= 0) break
                        output.write(buf, 0, n)
                    }
                    output.flush()
                }
            }
            if (dst.exists()) dst.delete()
            tmp.renameTo(dst)
        }
        return dir
    }
}