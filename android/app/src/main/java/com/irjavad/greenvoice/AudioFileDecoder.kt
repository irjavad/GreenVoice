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

    /**
     * Decodes any Android-supported audio/video URI (including Telegram .ogg Opus, .mp4, .m4a, .mp3, .wav, .aac, .3gp)
     * into a 16kHz mono f32le raw PCM file with constant low memory.
     * Returns Pair(filePath, isRawPcm16k).
     */
    fun prepareForEngine(context: Context, uri: Uri): Pair<File, Boolean> {
        val pcmOut = File(context.cacheDir, "gv_decoded_16k.pcm")
        if (pcmOut.exists()) pcmOut.delete()

        try {
            decodeWithMediaCodec(context, uri, pcmOut)
            if (pcmOut.exists() && pcmOut.length() > 1024) {
                return Pair(pcmOut, true)
            }
        } catch (_: Throwable) {
            if (pcmOut.exists()) pcmOut.delete()
        }

        // Fallback: copy original file to cache for pure-Rust Symphonia decoder
        val name = getDisplayName(context, uri)
        val ext = name.substringAfterLast('.', "bin").take(8)
        val rawCopy = File(context.cacheDir, "gv_input.$ext")
        context.contentResolver.openInputStream(uri)?.use { input ->
            FileOutputStream(rawCopy).use { output ->
                input.copyTo(output, 65536)
            }
        } ?: throw IllegalStateException("خواندن فایل انتخاب‌شده ممکن نشد")
        return Pair(rawCopy, false)
    }

    private fun decodeWithMediaCodec(context: Context, uri: Uri, outFile: File) {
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

        val writeBuf = ByteBuffer.allocate(32768).order(ByteOrder.LITTLE_ENDIAN)

        BufferedOutputStream(FileOutputStream(outFile), 65536).use { out ->
            try {
                while (!outputDone) {
                    if (!inputDone) {
                        val inIdx = codec.dequeueInputBuffer(10_000)
                        if (inIdx >= 0) {
                            val inBuf = codec.getInputBuffer(inIdx)!!
                            val sampleSize = extractor.readSampleData(inBuf, 0)
                            if (sampleSize < 0) {
                                codec.queueInputBuffer(inIdx, 0, 0, 0L, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                                inputDone = true
                            } else {
                                codec.queueInputBuffer(inIdx, 0, sampleSize, extractor.sampleTime, 0)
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
                            codec.releaseOutputBuffer(outIdx, false)
                            if ((bufInfo.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) {
                                outputDone = true
                            }
                        }
                    }
                }
            } finally {
                codec.stop()
                codec.release()
                extractor.release()
            }
        }
    }
}