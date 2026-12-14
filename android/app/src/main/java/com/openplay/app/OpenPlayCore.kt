package com.openplay.app

import android.content.Context
import android.os.Build
import android.util.Log
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList

object OpenPlayCore {
    private const val TAG = "OpenPlayCore"

    interface EventCallback {
        fun onCoreEvent(eventJson: String)
    }

    private val eventListeners = CopyOnWriteArrayList<(String) -> Unit>()

    @Volatile
    private var initialized = false

    init {
        System.loadLibrary("openplay_lib")
    }

    private external fun nativeInit(
        dataDir: String,
        cacheDir: String,
        deviceName: String,
        osVersion: String,
        callback: EventCallback
    ): String

    private external fun nativeInvoke(requestJson: String): String

    @Synchronized
    fun ensureInitialized(context: Context): String {
        if (initialized) return "OK"

        val dataDir = File(context.filesDir, "OpenPlay").apply { mkdirs() }
        val cacheDir = File(context.cacheDir, "OpenPlay").apply { mkdirs() }
        val manufacturer = Build.MANUFACTURER?.trim().orEmpty()
        val rawModel = Build.MODEL?.trim().orEmpty()
        val model = when {
            rawModel.isBlank() && manufacturer.isBlank() -> "Android Device"
            rawModel.isBlank() -> manufacturer
            manufacturer.isBlank() || rawModel.startsWith(manufacturer, ignoreCase = true) -> rawModel
            else -> "$manufacturer $rawModel"
        }
        val osVersion = "Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})"

        val callback = object : EventCallback {
            override fun onCoreEvent(eventJson: String) {
                for (listener in eventListeners) {
                    try {
                        listener(eventJson)
                    } catch (t: Throwable) {
                        Log.w(TAG, "Event listener error", t)
                    }
                }
            }
        }

        val result = nativeInit(
            dataDir.absolutePath,
            cacheDir.absolutePath,
            model,
            osVersion,
            callback
        )
        if (result == "OK") {
            initialized = true
            Log.i(TAG, "Initialized openplay-core for $model ($osVersion) at ${dataDir.absolutePath}")
        } else {
            Log.e(TAG, "Failed to initialize openplay-core: $result")
        }
        return result
    }

    fun invokeSync(requestJson: String): String {
        return nativeInvoke(requestJson)
    }

    fun addEventListener(listener: (String) -> Unit): () -> Unit {
        eventListeners.add(listener)
        return { eventListeners.remove(listener) }
    }
}
