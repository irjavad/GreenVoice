package com.irjavad.greenvoice

object NativeEngine {
    init {
        System.loadLibrary("gv_android")
    }

    external fun nativeInit(modelsDir: String): String
    external fun nativeListModels(): String
    external fun nativeLiveStart(
        langMode: String,
        beam: Int,
        usePara: Boolean,
        diarize: Boolean,
        threshold: Float,
        hotwordsCsv: String
    ): String

    external fun nativeLivePush(pcm: FloatArray): String
    external fun nativeLiveFinish(): String

    external fun nativeStartFileJob(
        inputPath: String,
        isRawPcm16k: Boolean,
        langMode: String,
        beam: Int,
        usePara: Boolean,
        diarize: Boolean,
        threshold: Float,
        hotwordsCsv: String
    ): String

    external fun nativeCancelFileJob()
    external fun nativeGetFileState(): String
}