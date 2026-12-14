package com.openplay.app

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.provider.Settings
import org.json.JSONObject
import java.io.File

data class OverlayConfig(
    val autoLaunchOnDock: Boolean = true,
    val dockDimTopScreen: Boolean = true,
    val dockOledOffBottomScreen: Boolean = true,
    val hotkeyCombo: String = "guide", // "guide" | "select_start" | "l1_r1_start" | "l3_r3"
    val accentColorHex: String = "#8B5CF6"
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("autoLaunchOnDock", autoLaunchOnDock)
        put("dockDimTopScreen", dockDimTopScreen)
        put("dockOledOffBottomScreen", dockOledOffBottomScreen)
        put("hotkeyCombo", hotkeyCombo)
        put("accentColorHex", accentColorHex)
    }

    fun accentColorInt(): Int {
        return try {
            Color.parseColor(accentColorHex)
        } catch (_: Throwable) {
            Color.parseColor("#8B5CF6")
        }
    }

    companion object {
        const val ACTION_CONFIG_UPDATED = "com.openplay.app.ACTION_OVERLAY_CONFIG_UPDATED"
        const val ACTION_TOGGLE_OVERLAY = "com.openplay.app.ACTION_OVERLAY_TOGGLE"
        const val ACTION_DOCK_STATE_CHANGED = "com.openplay.app.ACTION_DOCK_STATE_CHANGED"

        const val EXTRA_DOCKED = "docked"
        const val EXTRA_ENTER_CONSOLE_MODE = "enter_console_mode"

        private const val CONFIG_FILE_NAME = "overlay_config.json"

        fun load(context: Context): OverlayConfig {
            return try {
                val file = File(context.applicationContext.filesDir, CONFIG_FILE_NAME)
                if (!file.isFile) return OverlayConfig()
                val obj = JSONObject(file.readText())
                OverlayConfig(
                    autoLaunchOnDock = obj.optBoolean("autoLaunchOnDock", true),
                    dockDimTopScreen = obj.optBoolean("dockDimTopScreen", true),
                    dockOledOffBottomScreen = obj.optBoolean("dockOledOffBottomScreen", true),
                    hotkeyCombo = obj.optString("hotkeyCombo", "guide")
                        .ifBlank { "guide" }
                        .let { if (it == "guide_only") "guide" else it },
                    accentColorHex = obj.optString("accentColorHex", "#8B5CF6").ifBlank { "#8B5CF6" }
                )
            } catch (_: Throwable) {
                OverlayConfig()
            }
        }

        fun save(context: Context, config: OverlayConfig) {
            try {
                val dir = context.applicationContext.filesDir
                val tmp = File(dir, "$CONFIG_FILE_NAME.tmp")
                val dest = File(dir, CONFIG_FILE_NAME)
                tmp.writeText(config.toJson().toString())
                if (!tmp.renameTo(dest)) {
                    dest.writeText(config.toJson().toString())
                    tmp.delete()
                }
            } catch (_: Throwable) {}

            try {
                val intent = Intent(ACTION_CONFIG_UPDATED).apply {
                    setPackage(context.packageName)
                }
                context.sendBroadcast(intent)
            } catch (_: Throwable) {}
        }

        fun isAccessibilityServiceEnabled(context: Context): Boolean {
            return try {
                val expected = ComponentName(context, OpenPlayOverlayService::class.java).flattenToString()
                val shortExpected = ComponentName(context, OpenPlayOverlayService::class.java).flattenToShortString()
                val enabled = Settings.Secure.getString(
                    context.contentResolver,
                    Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES
                ) ?: return false
                enabled.split(':').any { entry ->
                    entry.equals(expected, ignoreCase = true) ||
                        entry.equals(shortExpected, ignoreCase = true)
                }
            } catch (_: Throwable) {
                false
            }
        }

        fun hasOverlayPermission(context: Context): Boolean {
            return try {
                Settings.canDrawOverlays(context)
            } catch (_: Throwable) {
                false
            }
        }

        fun hasWriteSettingsPermission(context: Context): Boolean {
            return try {
                Settings.System.canWrite(context)
            } catch (_: Throwable) {
                false
            }
        }
    }
}
