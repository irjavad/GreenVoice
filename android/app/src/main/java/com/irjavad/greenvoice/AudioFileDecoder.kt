package com.irjavad.greenvoice

import android.content.Context
import android.media.AudioFormat
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.net.Uri
import android.provider.OpenableColumns
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CancellationException
import java.util.concurrent.atomic.AtomicBoolean

object AudioFileDecoder {
    fun getDisplayName(context: Context, uri: Uri): String {
        context.contentResolver.query(uri, null, null, null, null)?.use { c ->
            val idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (idx >= 0 && c.moveToFirst()) {
                return c.getString(idx) ?: "audio"
            }
        }
        return uri.lastPathSegment?.substringAfterLast('/') ?: "audio"
    }

    fun getFileSizeBytes(context: Context, uri: Uri): Long {
        context.contentResolver.query(uri, null, null, null, null)?.use { c ->
            val idx = c.getColumnIndex(OpenableColumns.SIZE)
            if (idx >= 0 && c.moveToFirst() && !c.isNull(idx)) {
                return c.getLong(idx)
            }
        }
        return 0L
    }

    /**
     * Decodes any Android-supported audio/video URI into 16kHz mono f32le PCM with:
     * - Smooth live progress callback (0..100%)
     * - Instant cancellation via cancelFlag
     * - Automatic cleanup of partial files on cancel/error
     */
    fun prepareForEngine(
        context: Context,
        uri: Uri,
        cancelFlag: AtomicBoolean,
        onProgress: (pct: Int, decodedSec: Double, totalSec: Double) -> Unit
    ): Pair<File, Boolean> {
        // Clean any leftover temp files from previous interrupted runs
        context.cacheDir.listFiles()?.forEach { f ->
            if (f.name.startsWith("gv_decoded_") || f.name.startsWith("gv_input.")) {
                f.delete()
            }
        }

        val pcmOut = File(context.cacheDir, "gv_decoded_${System.currentTimeMillis()}.pcm")
        try {
            decodeWithMediaCodec(context, uri, pcmOut, cancelFlag, onProgress)
            if (cancelFlag.get()) {
                pcmOut.delete()
                throw CancellationException("توسط کاربر متوقف شد")
            }
            if (pcmOut.exists() && pcmOut.length() > 1024) {
                return Pair(pcmOut, true)
            }
        } catch (ce: CancellationException) {
            pcmOut.delete()
            throw ce
        } catch (_: Throwable) {
            pcmOut.delete()
        }

        if (cancelFlag.get()) {
            throw CancellationException("توسط کاربر متوقف شد")
        }

        // Fallback: copy original file to cache for pure-Rust Symphonia decoder
        val name = getDisplayName(context, uri)
        val ext = name.substringAfterLast('.', "bin").take(8)
        val rawCopy = File(context.cacheDir, "gv_input.$ext")
        val totalBytes = getFileSizeBytes(context, uri).coerceAtLeast(1L)
        var copied = 0L
        context.contentResolver.openInputStream(uri)?.use { input ->
            FileOutputStream(rawCopy).use { output ->
                val buf = ByteArray(65536)
                while (true) {
                    if (cancelFlag.get()) {
                        rawCopy.delete()
                        throw CancellationException("توسط کاربر متوقف شد")
                    }
                    val n = input.read(buf)
                    if (n <= 0) break
                    output.write(buf, 0, n)
                    copied += n
                    val pct = ((copied * 100L) / totalBytes).toInt().coerceIn(0, 99)
                    onProgress(pct, 0.0, 0.0)
                }
            }
        } ?: throw IllegalStateException("خواندن فایل انتخاب‌شده ممکن نشد")
        onProgress(100, 0.0, 0.0)
        return Pair(rawCopy, false)
    }

    private fun decodeWithMediaCodec(
        context: Context,
        uri: Uri,
        outFile: File,
        cancelFlag: AtomicBoolean,
        onProgress: (pct: Int, decodedSec: Double, totalSec: Double) -> Unit
    ) {
        val extractor = MediaExtractor()
        extractor.setDataSource(context, uri, null)

        var audioTrack = -1
        var format: MediaFormat? = null
        for (i in 0 until extractor.trackCount) {
            val f = extractor.getTrackFormat(i)
            val mime = f.getString(MediaFormat.KEY_MIME) ?: continue
            if (mime.startsWith("audio/")) {
                audioTrack = i
                format = f
                break
            }
        }
        if (audioTrack < 0 || format == null) {
            extractor.release()
            throw IllegalStateException("تراک صوتی در فایل پیدا نشد")
        }

        extractor.selectTrack(audioTrack)
        val mime = format.getString(MediaFormat.KEY_MIME)!!
        val durationUs = if (format.containsKey(MediaFormat.KEY_DURATION)) {
            format.getLong(MediaFormat.KEY_DURATION)
        } else {
            0L
        }
        val totalSec = if (durationUs > 0L) durationUs / 1_000_000.0 else 0.0

        var sampleRate = format.getInteger(MediaFormat.KEY_SAMPLE_RATE)
        var channels = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT).coerceAtLeast(1)
        var pcmEncoding = if (format.containsKey(MediaFormat.KEY_PCM_ENCODING)) {
            format.getInteger(MediaFormat.KEY_PCM_ENCODING)
        } else {
            AudioFormat.ENCODING_PCM_16BIT
        }

        val codec = MediaCodec.createDecoderByType(mime)
        codec.configure(format, null, null, 0)
        codec.start()

        val bufInfo = MediaCodec.BufferInfo()
        var pos = 0.0
        var prev = 0f
        var hasPrev = false
        var inputDone = false
        var outputDone = false
        var lastReportAt = 0L
        var samplesWritten = 0L

        val writeBuf = ByteBuffer.allocate(32768).order(ByteOrder.LITTLE_ENDIAN)

        BufferedOutputStream(FileOutputStream(outFile), 65536).use { out ->
            try {
                while (!outputDone) {
                    if (cancelFlag.get()) {
                        throw CancellationException("توسط کاربر متوقف شد")
                    }
                    if (!inputDone) {
                        val inIdx = codec.dequeueInputBuffer(10_000)
                        if (inIdx >= 0) {
                            val inBuf = codec.getInputBuffer(inIdx)!!
                            val sampleSize = extractor.readSampleData(inBuf, 0)
                            if (sampleSize < 0) {
                                codec.queueInputBuffer(inIdx, 0, 0, 0L, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                                inputDone = true
                            } else {
                                val pts = extractor.sampleTime
                                codec.queueInputBuffer(inIdx, 0, sampleSize, pts, 0)
                                extractor.advance()
                            }
                        }
                    }

                    val outIdx = codec.dequeueOutputBuffer(bufInfo, 10_000)
                    when {
                        outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                            val nf = codec.outputFormat
                            if (nf.containsKey(MediaFormat.KEY_SAMPLE_RATE)) {
                                sampleRate = nf.getInteger(MediaFormat.KEY_SAMPLE_RATE)
                            }
                            if (nf.containsKey(MediaFormat.KEY_CHANNEL_COUNT)) {
                                channels = nf.getInteger(MediaFormat.KEY_CHANNEL_COUNT).coerceAtLeast(1)
                            }
                            if (nf.containsKey(MediaFormat.KEY_PCM_ENCODING)) {
                                pcmEncoding = nf.getInteger(MediaFormat.KEY_PCM_ENCODING)
                            }
                        }
                        outIdx >= 0 -> {
                            if (bufInfo.size > 0) {
                                val outBuf = codec.getOutputBuffer(outIdx)!!
                                outBuf.position(bufInfo.offset)
                                outBuf.limit(bufInfo.offset + bufInfo.size)
                                val slice = outBuf.slice().order(ByteOrder.LITTLE_ENDIAN)

                                val mono: FloatArray = if (pcmEncoding == AudioFormat.ENCODING_PCM_FLOAT) {
                                    val fb = slice.asFloatBuffer()
                                    val total = fb.remaining()
                                    val frames = total / channels
                                    FloatArray(frames) { fi ->
                                        var sum = 0f
                                        for (c in 0 until channels) sum += fb.get(fi * channels + c)
                                        sum / channels
                                    }
                                } else {
                                    val sb = slice.asShortBuffer()
                                    val total = sb.remaining()
                                    val frames = total / channels
                                    FloatArray(frames) { fi ->
                                        var sum = 0f
                                        for (c in 0 until channels) sum += sb.get(fi * channels + c) / 32768f
                                        sum / channels
                                    }
                                }

                                if (mono.isNotEmpty()) {
                                    writeBuf.clear()
                                    if (sampleRate == 16000) {
                                        for (s in mono) {
                                            if (writeBuf.remaining() < 4) {
                                                out.write(writeBuf.array(), 0, writeBuf.position())
                                                writeBuf.clear()
                                            }
                                            writeBuf.putFloat(s)
                                            samplesWritten++
                                        }
                                        prev = mono.last()
                                        hasPrev = true
                                    } else {
                                        val step = sampleRate.toDouble() / 16000.0
                                        val n = mono.size.toDouble()
                                        if (!hasPrev) {
                                            prev = mono[0]
                                            hasPrev = true
                                        }
                                        while (pos < n - 1.0) {
                                            val idx = kotlin.math.floor(pos).toInt()
                                            val frac = (pos - idx).toFloat()
                                            val s0 = if (idx < 0) prev else mono[idx]
                                            val s1 = if (idx + 1 < 0) prev else mono[idx + 1]
                                            if (writeBuf.remaining() < 4) {
                                                out.write(writeBuf.array(), 0, writeBuf.position())
                                                writeBuf.clear()
                                            }
                                            writeBuf.putFloat(s0 + (s1 - s0) * frac)
                                            samplesWritten++
                                            pos += step
                                        }
                                        pos -= n
                                        prev = mono.last()
                                    }
                                    if (writeBuf.position() > 0) {
                                        out.write(writeBuf.array(), 0, writeBuf.position())
                                    }
                                }
                            }
                            val now = System.currentTimeMillis()
                            if (now - lastReportAt >= 120L) {
                                lastReportAt = now
                                val decodedSec = samplesWritten / 16000.0
                                val pct = if (totalSec > 0.1) {
                                    ((decodedSec / totalSec) * 100.0).toInt().coerceIn(0, 99)
                                } else {
                                    0
                                }
                                onProgress(pct, decodedSec, totalSec)
                            }
                            codec.releaseOutputBuffer(outIdx, false)
                            if ((bufInfo.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) {
                                outputDone = true
                            }
                        }
                    }
                }
                val finalSec = samplesWritten / 16000.0
                onProgress(100, finalSec, totalSec.coerceAtLeast(finalSec))
            } finally {
                try { codec.stop() } catch (_: Throwable) {}
                try { codec.release() } catch (_: Throwable) {}
                try { extractor.release() } catch (_: Throwable) {}
            }
        }
    }
}