package com.irjavad.greenvoice

object NativeEngine {
    init {
        System.loadLibrary("gv_android")
    }

    external fun nativeInit(modelsDir: String): String
    external fun nativeListModels(): String
    external fun nativeSetSpeakerOptions(maxSpeakers: Int, voiceprintId: String, lockThreshold: Float)
    external fun nativeLiveLockSpeaker(speakerNum: Int): String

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
        cleanupAfter: Boolean,
        langMode: String,
        beam: Int,
        usePara: Boolean,
        diarize: Boolean,
        threshold: Float,
        hotwordsCsv: String
    ): String

    external fun nativeCancelFileJob()
    external fun nativeGetFileStateDelta(sinceBytes: Int): String
    external fun nativeGetFileSrt(): String

    // Voiceprints (v4.5)
    external fun nativeVpInit(vpPath: String): String
    external fun nativeVpList(): String
    external fun nativeVpEnroll(name: String, pcm: FloatArray): String
    external fun nativeVpRename(id: String, newName: String): String
    external fun nativeVpDelete(id: String): String

    // Built-in Offline Library & Folders
    external fun nativeLibInit(libraryDir: String): String
    external fun nativeLibListFolders(): String
    external fun nativeLibCreateFolder(name: String, icon: String, color: String, hotwordsExtra: String): String
    external fun nativeLibUpdateFolder(id: String, name: String, icon: String, color: String, hotwordsExtra: String): String
    external fun nativeLibDeleteFolder(id: String, deleteFiles: Boolean): String
    external fun nativeLibListSessions(folderFilter: String): String
    external fun nativeLibGetSession(id: String): String
    external fun nativeLibSaveSession(
        folderId: String,
        title: String,
        transcript: String,
        srt: String,
        source: String,
        lang: String,
        durationSec: Float,
        tagsCsv: String,
        notes: String
    ): String
    external fun nativeLibUpdateSession(
        id: String,
        title: String,
        transcript: String,
        srt: String,
        updateSrt: Boolean,
        tagsCsv: String,
        notes: String,
        pinned: Boolean
    ): String
    external fun nativeLibMoveSession(id: String, targetFolderId: String): String
    external fun nativeLibDeleteSession(id: String): String
    external fun nativeLibRenameSpeakers(id: String, mappingJson: String): String
    external fun nativeLibExtractSpeaker(id: String, speaker: String, newTitle: String): String
    external fun nativeLibSearch(query: String): String
    external fun nativeLibMergeSessions(idsJson: String, format: String): String
}