package com.openplay.app

import android.content.Context
import android.graphics.Color
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.os.Build
import android.provider.Settings
import android.util.Log
import android.view.Display
import android.view.Gravity
import android.view.View
import android.view.WindowManager

/**
 * Manages AYN Thor dual-screen & docked TV display controls from the isolated `:overlay` service:
 *  - Strictly distinguishes internal Screen-2 from external HDMI/TV displays.
 *  - Never spawns opaque blackout overlays (preventing any chance of blacking out an HDMI TV).
 *  - Dims the handheld's physical panel backlight cleanly (without darkening mirrored TV output)
 *    and restores the user's exact previous brightness setting on undock / toggle-off.
 */
class DockedDisplayManager(
    private val serviceContext: Context,
    private val useAccessibilityOverlayType: Boolean = true
) {
    companion object {
        private const val TAG = "OpenPlayDockDisp"

        fun isInternalSecondaryDisplay(d: Display): Boolean {
            if (d.displayId == Display.DEFAULT_DISPLAY) return false
            val name = (d.name ?: "").lowercase()
            return name.contains("screen-2") || name.contains("screen 2")
        }
    }

    private val displayManager =
        serviceContext.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
    private val windowManager =
        serviceContext.getSystemService(Context.WINDOW_SERVICE) as WindowManager

    private var topDimWindow: View? = null

    private var savedBrightness: Int? = null
    private var savedBrightnessMode: Int? = null

    var isHandheldDimmed: Boolean = false
        private set

    fun findBuiltInSecondaryDisplay(): Display? {
        return displayManager.displays.firstOrNull { isInternalSecondaryDisplay(it) }
    }

    fun findExternalTvDisplay(): Display? {
        return displayManager.displays.firstOrNull { d ->
            if (d.displayId == Display.DEFAULT_DISPLAY || isInternalSecondaryDisplay(d)) {
                return@firstOrNull false
            }
            val name = (d.name ?: "").lowercase()
            val isVirtualOverlay = name.contains("overlay") || name.contains("scrcpy") || name.contains("virtual")
            !isVirtualOverlay
        }
    }

    fun isDockedToExternalDisplay(): Boolean = findExternalTvDisplay() != null

    fun hasBuiltInSecondaryDisplay(): Boolean = findBuiltInSecondaryDisplay() != null

    private fun overlayWindowType(): Int {
        return if (useAccessibilityOverlayType && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY
        } else {
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
        }
    }

    fun setHandheldDimmed(dim: Boolean): Boolean {
        if (dim == isHandheldDimmed) return true
        if (dim) {
            // 1. Lower system backlight brightness (dims handheld panels without affecting HDMI TV signal)
            if (OverlayConfig.hasWriteSettingsPermission(serviceContext)) {
                try {
                    val cr = serviceContext.contentResolver
                    if (savedBrightness == null) {
                        savedBrightness = Settings.System.getInt(cr, Settings.System.SCREEN_BRIGHTNESS, 128)
                    }
                    if (savedBrightnessMode == null) {
                        savedBrightnessMode = Settings.System.getInt(
                            cr,
                            Settings.System.SCREEN_BRIGHTNESS_MODE,
                            Settings.System.SCREEN_BRIGHTNESS_MODE_MANUAL
                        )
                    }
                    Settings.System.putInt(
                        cr,
                        Settings.System.SCREEN_BRIGHTNESS_MODE,
                        Settings.System.SCREEN_BRIGHTNESS_MODE_MANUAL
                    )
                    Settings.System.putInt(cr, Settings.System.SCREEN_BRIGHTNESS, 1)
                } catch (t: Throwable) {
                    Log.w(TAG, "System brightness dim skipped: ${t.message}")
                }
            }

            // 2. Attach a 1x1 transparent window with minimum screenBrightness so the handheld panel dims
            // immediately without drawing a single dark pixel onto the mirrored HDMI TV framebuffer.
            if (topDimWindow == null) {
                try {
                    val v = View(serviceContext).apply {
                        setBackgroundColor(Color.TRANSPARENT)
                    }
                    val params = WindowManager.LayoutParams(
                        1,
                        1,
                        overlayWindowType(),
                        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                            WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                            WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL,
                        PixelFormat.TRANSLUCENT
                    ).apply {
                        gravity = Gravity.TOP or Gravity.START
                        screenBrightness = 0.01f
                    }
                    windowManager.addView(v, params)
                    topDimWindow = v
                } catch (t: Throwable) {
                    Log.w(TAG, "Handheld dim brightness window failed: ${t.message}")
                }
            }
            isHandheldDimmed = true
            Log.i(TAG, "Handheld screens dimmed for TV play")
            return true
        } else {
            topDimWindow?.let { v ->
                try {
                    windowManager.removeViewImmediate(v)
                } catch (_: Throwable) {}
            }
            topDimWindow = null

            if (OverlayConfig.hasWriteSettingsPermission(serviceContext)) {
                try {
                    val cr = serviceContext.contentResolver
                    savedBrightness?.let { b ->
                        Settings.System.putInt(cr, Settings.System.SCREEN_BRIGHTNESS, b.coerceIn(1, 255))
                    }
                    savedBrightnessMode?.let { mode ->
                        Settings.System.putInt(cr, Settings.System.SCREEN_BRIGHTNESS_MODE, mode)
                    }
                } catch (t: Throwable) {
                    Log.w(TAG, "System brightness restore skipped: ${t.message}")
                }
            }
            savedBrightness = null
            savedBrightnessMode = null
            isHandheldDimmed = false
            Log.i(TAG, "Handheld screen brightness restored")
            return true
        }
    }

    fun releaseAll() {
        setHandheldDimmed(false)
    }
}
