package com.openplay.app

import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.media.AudioManager
import android.os.BatteryManager
import android.os.Build
import android.os.SystemClock
import android.util.Log
import android.view.Gravity
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

data class RecentAppEntry(
    val packageName: String,
    val label: String
)

/**
 * Right-side frosted dark slide-over Console Side Menu (Steam Deck / Xbox Guide style).
 * Focusable window that captures 100% of gamepad/stick/D-pad/button inputs while open so
 * zero events leak into the game underneath.
 */
class ConsoleOverlayDrawer(
    private val serviceContext: Context,
    private val callbacks: Callbacks
) {
    interface Callbacks {
        fun onResumeGame()
        fun onSwitchToOpenPlayConsole()
        fun getRecentApps(): List<RecentAppEntry>
        fun onSwitchToApp(packageName: String)
        fun onCloseApp(packageName: String)
        fun isDocked(): Boolean
        fun isHandheldDimmed(): Boolean
        fun onToggleHandheldDimmed(): Boolean
        fun isVirtualMouseActive(): Boolean
        fun onToggleVirtualMouse(): Boolean
        fun onSystemBack()
        fun onSystemHome()
        fun onSystemSleep()
    }

    companion object {
        private const val TAG = "OpenPlayDrawer"
        private const val AXIS_THRESHOLD = 0.55f
        private const val AXIS_REPEAT_MS = 175L
    }

    private enum class RowId {
        RESUME,
        OPENPLAY_CONSOLE,
        RECENT_APP,
        VOLUME,
        DIM_SCREENS,
        VIRTUAL_MOUSE,
        SYSTEM_ACTIONS
    }

    private data class FocusableItem(
        val id: RowId,
        val container: View,
        val packageName: String? = null
    )

    private val windowManager =
        serviceContext.getSystemService(Context.WINDOW_SERVICE) as WindowManager
    private val audioManager =
        serviceContext.getSystemService(Context.AUDIO_SERVICE) as AudioManager

    private var rootView: DrawerRootView? = null
    private var scrollView: ScrollView? = null
    private var items: MutableList<FocusableItem> = mutableListOf()
    private var focusIndex: Int = 0
    private var systemSubIndex: Int = 0 // 0=Back, 1=Home, 2=Sleep
    private var systemButtons: List<TextView> = emptyList()

    private var volumeFillView: View? = null
    private var volumeValueText: TextView? = null
    private var accentColor: Int = Color.parseColor("#8B5CF6")
    private var lastConfig: OverlayConfig = OverlayConfig()

    // Stick / Hat repeat tracking for smooth single-step navigation
    private var lastAxisDirY: Int = 0
    private var lastAxisDirX: Int = 0
    private var lastAxisStepAtMs: Long = 0L

    var isShowing: Boolean = false
        private set

    fun show(config: OverlayConfig) {
        if (isShowing) return
        lastConfig = config
        accentColor = config.accentColorInt()
        buildAndShowWindow(preserveFocusIndex = 0)
    }

    private fun buildAndShowWindow(preserveFocusIndex: Int) {
        val density = serviceContext.resources.displayMetrics.density
        val dp = { v: Int -> (v * density).toInt() }

        items.clear()
        systemSubIndex = 0
        lastAxisDirX = 0
        lastAxisDirY = 0

        val root = DrawerRootView(serviceContext).apply {
            setBackgroundColor(Color.argb(138, 3, 5, 10))
            isFocusable = true
            isFocusableInTouchMode = true
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
            setOnClickListener {
                dismiss()
                callbacks.onResumeGame()
            }
        }

        val drawerWidth = dp(316)
        val panelWrapper = FrameLayout(serviceContext).apply {
            layoutParams = FrameLayout.LayoutParams(
                drawerWidth,
                ViewGroup.LayoutParams.MATCH_PARENT,
                Gravity.END
            )
        }
        val panel = LinearLayout(serviceContext).apply {
            orientation = LinearLayout.VERTICAL
            isClickable = true
            background = GradientDrawable().apply {
                setColor(Color.argb(244, 11, 14, 23))
            }
            layoutParams = FrameLayout.LayoutParams(
                drawerWidth,
                ViewGroup.LayoutParams.MATCH_PARENT,
                Gravity.END
            )
        }
        val leftBorder = View(serviceContext).apply {
            setBackgroundColor(withAlpha(accentColor, 185))
            layoutParams = FrameLayout.LayoutParams(dp(2), ViewGroup.LayoutParams.MATCH_PARENT, Gravity.START)
        }

        // Header bar
        val header = LinearLayout(serviceContext).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(18), dp(14), dp(18), dp(10))
        }
        val brandCol = LinearLayout(serviceContext).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        brandCol.addView(TextView(serviceContext).apply {
            text = "OPENPLAY"
            setTextColor(Color.WHITE)
            textSize = 14f
            typeface = Typeface.create("sans-serif-black", Typeface.BOLD)
            letterSpacing = 0.12f
        })
        brandCol.addView(TextView(serviceContext).apply {
            text = if (callbacks.isDocked()) "DOCKED TV · CONSOLE MENU" else "HANDHELD · CONSOLE MENU"
            setTextColor(withAlpha(accentColor, 235))
            textSize = 9.5f
            typeface = Typeface.DEFAULT_BOLD
            letterSpacing = 0.08f
        })
        header.addView(brandCol)
        header.addView(TextView(serviceContext).apply {
            text = buildClockBatteryString()
            setTextColor(Color.argb(195, 203, 213, 225))
            textSize = 11f
            typeface = Typeface.DEFAULT_BOLD
        })
        panel.addView(header)
        panel.addView(makeDivider(dp))

        // Scrollable body
        val scroll = ScrollView(serviceContext).apply {
            isVerticalScrollBarEnabled = false
            isFocusable = false
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }
        val body = LinearLayout(serviceContext).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(14), dp(8), dp(14), dp(10))
        }

        // 1. Quick Switch
        body.addView(makeSectionLabel("QUICK SWITCH", dp))
        body.addView(makeActionRow(RowId.RESUME, "Resume Game", "Return to active screen", null, dp) {
            dismiss()
            callbacks.onResumeGame()
        })
        body.addView(makeActionRow(RowId.OPENPLAY_CONSOLE, "OpenPlay Console", "Switch to Console Mode", null, dp) {
            dismiss()
            callbacks.onSwitchToOpenPlayConsole()
        })

        // 2. Controller-native Recent Apps Switcher (replaces Android's touch-only Recents screen)
        val recentApps = callbacks.getRecentApps()
        if (recentApps.isNotEmpty()) {
            body.addView(makeSectionLabel("RECENT APPS", dp))
            for (app in recentApps) {
                body.addView(makeRecentAppRow(app, dp))
            }
        }

        // 3. Audio
        body.addView(makeSectionLabel("AUDIO", dp))
        body.addView(makeVolumeRow(dp))

        // 4. Display (AYN Thor)
        body.addView(makeSectionLabel("DISPLAY", dp))
        val dimBadge = makeStatusPill(if (callbacks.isHandheldDimmed()) "DIMMED" else "NORMAL", callbacks.isHandheldDimmed(), dp)
        body.addView(makeActionRow(RowId.DIM_SCREENS, "Dim Handheld Screens", "Min backlight for TV play", dimBadge, dp) {
            val nowDim = callbacks.onToggleHandheldDimmed()
            updatePill(dimBadge, if (nowDim) "DIMMED" else "NORMAL", nowDim, dp)
        })

        // 5. Controls & System
        body.addView(makeSectionLabel("CONTROLS & SYSTEM", dp))
        val mouseBadge = makeStatusPill(if (callbacks.isVirtualMouseActive()) "ACTIVE" else "OFF", callbacks.isVirtualMouseActive(), dp)
        body.addView(makeActionRow(RowId.VIRTUAL_MOUSE, "Virtual Mouse", "Stick/D-Pad pointer · A click", mouseBadge, dp) {
            val nowActive = callbacks.onToggleVirtualMouse()
            updatePill(mouseBadge, if (nowActive) "ACTIVE" else "OFF", nowActive, dp)
            if (nowActive) {
                dismiss()
            }
        })
        body.addView(makeSystemActionsRow(dp))

        scroll.addView(body)
        scrollView = scroll
        panel.addView(scroll)

        // Footer hint strip
        panel.addView(makeDivider(dp))
        panel.addView(TextView(serviceContext).apply {
            text = if (recentApps.isNotEmpty()) {
                "A Open  ·  X Close App  ·  B Back  ·  ◀▶ Vol"
            } else {
                "A Select  ·  B Close  ·  ◀▶ Volume"
            }
            setTextColor(Color.argb(155, 148, 163, 184))
            textSize = 9.5f
            gravity = Gravity.CENTER
            setPadding(dp(10), dp(9), dp(10), dp(11))
        })

        panelWrapper.addView(panel)
        panelWrapper.addView(leftBorder)
        root.addView(panelWrapper)

        val overlayType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY
        } else {
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
        }

        // IMPORTANT: NO FLAG_NOT_FOCUSABLE — drawer MUST own input focus so D-Pad, Left Stick,
        // Hat D-Pad, A/B/X work reliably and ZERO inputs leak to the background game!
        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.MATCH_PARENT,
            WindowManager.LayoutParams.MATCH_PARENT,
            overlayType,
            WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
        }

        try {
            windowManager.addView(root, params)
            rootView = root
            isShowing = true
            focusIndex = preserveFocusIndex.coerceIn(0, (items.size - 1).coerceAtLeast(0))
            refreshVolumeUi()
            refreshFocusVisuals()
            root.post { root.requestFocus() }

            panelWrapper.translationX = drawerWidth.toFloat()
            panelWrapper.animate()
                .translationX(0f)
                .setDuration(170L)
                .setInterpolator(DecelerateInterpolator())
                .start()
        } catch (t: Throwable) {
            Log.w(TAG, "Failed adding ConsoleOverlayDrawer window: ${t.message}")
            dismiss()
        }
    }

    fun dismiss() {
        isShowing = false
        val root = rootView ?: return
        rootView = null
        scrollView = null
        items.clear()
        systemButtons = emptyList()
        try {
            windowManager.removeViewImmediate(root)
        } catch (_: Throwable) {}
    }

    fun handleKeyEvent(event: KeyEvent): Boolean {
        if (!isShowing) return false
        val code = event.keyCode
        val isDown = event.action == KeyEvent.ACTION_DOWN

        when (code) {
            KeyEvent.KEYCODE_DPAD_UP -> {
                if (isDown) stepVertical(-1)
                return true
            }
            KeyEvent.KEYCODE_DPAD_DOWN -> {
                if (isDown) stepVertical(+1)
                return true
            }
            KeyEvent.KEYCODE_DPAD_LEFT -> {
                if (isDown) stepHorizontal(-1)
                return true
            }
            KeyEvent.KEYCODE_DPAD_RIGHT -> {
                if (isDown) stepHorizontal(+1)
                return true
            }
            KeyEvent.KEYCODE_BUTTON_A, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER -> {
                if (isDown && event.repeatCount == 0) activateFocusedItem()
                return true
            }
            KeyEvent.KEYCODE_BUTTON_X -> {
                if (isDown && event.repeatCount == 0) closeFocusedRecentApp()
                return true
            }
            KeyEvent.KEYCODE_BUTTON_B, KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_ESCAPE, KeyEvent.KEYCODE_BUTTON_MODE -> {
                if (isDown && event.repeatCount == 0) {
                    dismiss()
                    callbacks.onResumeGame()
                }
                return true
            }
        }
        // Swallow all other gamepad buttons while drawer is open so nothing leaks underneath
        val isGamepad = (event.source and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD ||
            (event.source and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK ||
            (event.source and InputDevice.SOURCE_DPAD) == InputDevice.SOURCE_DPAD
        return isGamepad
    }

    fun handleGenericMotionEvent(event: MotionEvent): Boolean {
        if (!isShowing) return false
        val isController = (event.source and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK ||
            (event.source and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD ||
            (event.source and InputDevice.SOURCE_DPAD) == InputDevice.SOURCE_DPAD
        if (!isController) return false

        val lx = event.getAxisValue(MotionEvent.AXIS_X)
        val ly = event.getAxisValue(MotionEvent.AXIS_Y)
        val hx = event.getAxisValue(MotionEvent.AXIS_HAT_X)
        val hy = event.getAxisValue(MotionEvent.AXIS_HAT_Y)

        val dirY = when {
            hy < -AXIS_THRESHOLD || ly < -AXIS_THRESHOLD -> -1
            hy > AXIS_THRESHOLD || ly > AXIS_THRESHOLD -> 1
            else -> 0
        }
        val dirX = when {
            hx < -AXIS_THRESHOLD || lx < -AXIS_THRESHOLD -> -1
            hx > AXIS_THRESHOLD || lx > AXIS_THRESHOLD -> 1
            else -> 0
        }

        val now = SystemClock.uptimeMillis()
        if (dirY != 0) {
            if (dirY != lastAxisDirY || now - lastAxisStepAtMs >= AXIS_REPEAT_MS) {
                stepVertical(dirY)
                lastAxisStepAtMs = now
            }
        } else if (dirX != 0) {
            if (dirX != lastAxisDirX || now - lastAxisStepAtMs >= AXIS_REPEAT_MS) {
                stepHorizontal(dirX)
                lastAxisStepAtMs = now
            }
        }
        lastAxisDirY = dirY
        lastAxisDirX = dirX
        return true
    }

    private fun stepVertical(delta: Int) {
        if (items.isEmpty()) return
        focusIndex = (focusIndex + delta + items.size) % items.size
        refreshFocusVisuals()
        scrollFocusedIntoView()
    }

    private fun stepHorizontal(delta: Int) {
        val cur = items.getOrNull(focusIndex) ?: return
        when (cur.id) {
            RowId.VOLUME -> adjustMediaVolume(delta)
            RowId.SYSTEM_ACTIONS -> {
                systemSubIndex = (systemSubIndex + delta + 3) % 3
                refreshFocusVisuals()
            }
            else -> Unit
        }
    }

    private fun scrollFocusedIntoView() {
        val sc = scrollView ?: return
        val v = items.getOrNull(focusIndex)?.container ?: return
        sc.post {
            try {
                val targetY = (v.top - sc.height / 3).coerceAtLeast(0)
                sc.smoothScrollTo(0, targetY)
            } catch (_: Throwable) {}
        }
    }

    private fun activateFocusedItem() {
        val cur = items.getOrNull(focusIndex) ?: return
        when (cur.id) {
            RowId.VOLUME -> adjustMediaVolume(+1)
            RowId.SYSTEM_ACTIONS -> {
                when (systemSubIndex) {
                    0 -> { dismiss(); callbacks.onSystemBack() }
                    1 -> { dismiss(); callbacks.onSystemHome() }
                    2 -> { dismiss(); callbacks.onSystemSleep() }
                }
            }
            else -> cur.container.performClick()
        }
    }

    private fun closeFocusedRecentApp() {
        val cur = items.getOrNull(focusIndex) ?: return
        if (cur.id != RowId.RECENT_APP) return
        val pkg = cur.packageName ?: return
        dismiss()
        callbacks.onCloseApp(pkg)
    }

    private fun adjustMediaVolume(delta: Int) {
        try {
            val max = audioManager.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)
            val current = audioManager.getStreamVolume(AudioManager.STREAM_MUSIC)
            val next = (current + delta).coerceIn(0, max)
            audioManager.setStreamVolume(AudioManager.STREAM_MUSIC, next, 0)
            refreshVolumeUi()
        } catch (_: Throwable) {}
    }

    private fun refreshVolumeUi() {
        try {
            val max = audioManager.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)
            val current = audioManager.getStreamVolume(AudioManager.STREAM_MUSIC)
            val pct = ((current * 100f) / max).toInt().coerceIn(0, 100)
            volumeValueText?.text = "$pct%"
            val fill = volumeFillView ?: return
            val lp = fill.layoutParams as? LinearLayout.LayoutParams ?: return
            lp.weight = pct.coerceAtLeast(1).toFloat()
            fill.layoutParams = lp
            (fill.parent as? LinearLayout)?.let { track ->
                val spacer = track.getChildAt(1)
                val slp = spacer?.layoutParams as? LinearLayout.LayoutParams
                if (slp != null) {
                    slp.weight = (100 - pct).coerceAtLeast(0).toFloat()
                    spacer.layoutParams = slp
                }
            }
        } catch (_: Throwable) {}
    }

    private fun refreshFocusVisuals() {
        val density = serviceContext.resources.displayMetrics.density
        val radius = 12f * density
        val strokePx = (1.5f * density).toInt().coerceAtLeast(1)

        items.forEachIndexed { idx, item ->
            val focused = idx == focusIndex
            if (item.id == RowId.SYSTEM_ACTIONS) {
                systemButtons.forEachIndexed { subIdx, btn ->
                    val subFocused = focused && subIdx == systemSubIndex
                    btn.background = GradientDrawable().apply {
                        cornerRadius = 10f * density
                        if (subFocused) {
                            setColor(withAlpha(accentColor, 75))
                            setStroke(strokePx, withAlpha(accentColor, 245))
                        } else {
                            setColor(Color.argb(18, 255, 255, 255))
                            setStroke((1 * density).toInt(), Color.argb(26, 255, 255, 255))
                        }
                    }
                    btn.setTextColor(if (subFocused) Color.WHITE else Color.argb(215, 203, 213, 225))
                }
            } else {
                item.container.background = GradientDrawable().apply {
                    cornerRadius = radius
                    if (focused) {
                        setColor(withAlpha(accentColor, 64))
                        setStroke(strokePx, withAlpha(accentColor, 245))
                    } else {
                        setColor(Color.argb(14, 255, 255, 255))
                        setStroke((1 * density).toInt(), Color.argb(18, 255, 255, 255))
                    }
                }
            }
        }
    }

    private fun makeSectionLabel(title: String, dp: (Int) -> Int): TextView {
        return TextView(serviceContext).apply {
            text = title
            setTextColor(Color.argb(135, 148, 163, 184))
            textSize = 9.5f
            typeface = Typeface.DEFAULT_BOLD
            letterSpacing = 0.12f
            setPadding(dp(4), dp(9), dp(4), dp(4))
        }
    }

    private fun makeDivider(dp: (Int) -> Int): View {
        return View(serviceContext).apply {
            setBackgroundColor(Color.argb(24, 255, 255, 255))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1).coerceAtLeast(1))
        }
    }

    private fun makeStatusPill(label: String, active: Boolean, dp: (Int) -> Int): TextView {
        return TextView(serviceContext).apply {
            textSize = 9.5f
            typeface = Typeface.DEFAULT_BOLD
            letterSpacing = 0.06f
            setPadding(dp(9), dp(3), dp(9), dp(3))
            updatePill(this, label, active, dp)
        }
    }

    private fun updatePill(pill: TextView, label: String, active: Boolean, dp: (Int) -> Int) {
        pill.text = label
        pill.setTextColor(if (active) Color.WHITE else Color.argb(180, 148, 163, 184))
        pill.background = GradientDrawable().apply {
            cornerRadius = 999f
            if (active) {
                setColor(withAlpha(accentColor, 190))
            } else {
                setColor(Color.argb(26, 255, 255, 255))
                setStroke(dp(1).coerceAtLeast(1), Color.argb(36, 255, 255, 255))
            }
        }
    }

    private fun makeActionRow(
        id: RowId,
        title: String,
        subtitle: String,
        badge: TextView?,
        dp: (Int) -> Int,
        onClick: () -> Unit
    ): View {
        val row = LinearLayout(serviceContext).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), dp(9), dp(12), dp(9))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply {
                bottomMargin = dp(5)
            }
            setOnClickListener { onClick() }
        }

        val textCol = LinearLayout(serviceContext).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        textCol.addView(TextView(serviceContext).apply {
            text = title
            setTextColor(Color.WHITE)
            textSize = 12.5f
            typeface = Typeface.DEFAULT_BOLD
            maxLines = 1
        })
        textCol.addView(TextView(serviceContext).apply {
            text = subtitle
            setTextColor(Color.argb(165, 148, 163, 184))
            textSize = 10f
            maxLines = 1
        })
        row.addView(textCol)
        if (badge != null) {
            row.addView(badge)
        }

        items.add(FocusableItem(id, row))
        return row
    }

    private fun makeRecentAppRow(app: RecentAppEntry, dp: (Int) -> Int): View {
        val row = LinearLayout(serviceContext).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), dp(8), dp(10), dp(8))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply {
                bottomMargin = dp(5)
            }
            setOnClickListener {
                dismiss()
                callbacks.onSwitchToApp(app.packageName)
            }
        }

        val textCol = LinearLayout(serviceContext).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        textCol.addView(TextView(serviceContext).apply {
            text = app.label
            setTextColor(Color.WHITE)
            textSize = 12.5f
            typeface = Typeface.DEFAULT_BOLD
            maxLines = 1
        })
        textCol.addView(TextView(serviceContext).apply {
            text = "A Switch · X Stop"
            setTextColor(Color.argb(150, 148, 163, 184))
            textSize = 9.5f
            maxLines = 1
        })

        val closeBtn = TextView(serviceContext).apply {
            text = "CLOSE"
            setTextColor(Color.argb(225, 251, 113, 133))
            textSize = 9.5f
            typeface = Typeface.DEFAULT_BOLD
            letterSpacing = 0.05f
            setPadding(dp(8), dp(4), dp(8), dp(4))
            background = GradientDrawable().apply {
                cornerRadius = 999f
                setColor(Color.argb(35, 244, 63, 94))
                setStroke(dp(1).coerceAtLeast(1), Color.argb(75, 244, 63, 94))
            }
            setOnClickListener {
                dismiss()
                callbacks.onCloseApp(app.packageName)
            }
        }

        row.addView(textCol)
        row.addView(closeBtn)

        items.add(FocusableItem(RowId.RECENT_APP, row, packageName = app.packageName))
        return row
    }

    private fun makeVolumeRow(dp: (Int) -> Int): View {
        val box = LinearLayout(serviceContext).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(12), dp(9), dp(12), dp(9))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply {
                bottomMargin = dp(5)
            }
        }

        val topRow = LinearLayout(serviceContext).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        topRow.addView(TextView(serviceContext).apply {
            text = "Media Volume"
            setTextColor(Color.WHITE)
            textSize = 12.5f
            typeface = Typeface.DEFAULT_BOLD
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        topRow.addView(TextView(serviceContext).apply {
            text = "−"
            setTextColor(Color.WHITE)
            textSize = 14f
            gravity = Gravity.CENTER
            setPadding(dp(8), dp(2), dp(8), dp(2))
            setOnClickListener { adjustMediaVolume(-1) }
        })
        val valTv = TextView(serviceContext).apply {
            text = "50%"
            setTextColor(Color.argb(230, 226, 232, 240))
            textSize = 11.5f
            typeface = Typeface.DEFAULT_BOLD
            setPadding(dp(6), 0, dp(6), 0)
        }
        volumeValueText = valTv
        topRow.addView(valTv)
        topRow.addView(TextView(serviceContext).apply {
            text = "+"
            setTextColor(Color.WHITE)
            textSize = 14f
            gravity = Gravity.CENTER
            setPadding(dp(8), dp(2), dp(8), dp(2))
            setOnClickListener { adjustMediaVolume(+1) }
        })

        val track = LinearLayout(serviceContext).apply {
            orientation = LinearLayout.HORIZONTAL
            background = GradientDrawable().apply {
                setColor(Color.argb(38, 255, 255, 255))
                cornerRadius = 999f
            }
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                dp(6)
            ).apply {
                topMargin = dp(7)
            }
        }
        val fill = View(serviceContext).apply {
            background = GradientDrawable().apply {
                setColor(accentColor)
                cornerRadius = 999f
            }
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 50f)
        }
        volumeFillView = fill
        track.addView(fill)
        track.addView(View(serviceContext).apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 50f)
        })

        box.addView(topRow)
        box.addView(track)

        items.add(FocusableItem(RowId.VOLUME, box))
        return box
    }

    private fun makeSystemActionsRow(dp: (Int) -> Int): View {
        val row = LinearLayout(serviceContext).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = dp(4)
                bottomMargin = dp(4)
            }
        }

        val specs = listOf(
            "Back" to { dismiss(); callbacks.onSystemBack() },
            "Home" to { dismiss(); callbacks.onSystemHome() },
            "Sleep" to { dismiss(); callbacks.onSystemSleep() }
        )

        val btns = mutableListOf<TextView>()
        specs.forEachIndexed { idx, (label, action) ->
            val btn = TextView(serviceContext).apply {
                text = label
                textSize = 11.5f
                typeface = Typeface.DEFAULT_BOLD
                gravity = Gravity.CENTER
                setPadding(dp(8), dp(9), dp(8), dp(9))
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    if (idx > 0) leftMargin = dp(6)
                }
                setOnClickListener { action() }
            }
            btns.add(btn)
            row.addView(btn)
        }
        systemButtons = btns
        items.add(FocusableItem(RowId.SYSTEM_ACTIONS, row))
        return row
    }

    private fun buildClockBatteryString(): String {
        val timeStr = SimpleDateFormat("HH:mm", Locale.getDefault()).format(Date())
        return try {
            val intent = serviceContext.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
            val level = intent?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
            val scale = intent?.getIntExtra(BatteryManager.EXTRA_SCALE, 100) ?: 100
            if (level >= 0 && scale > 0) {
                val pct = (level * 100) / scale
                "$timeStr · $pct%"
            } else {
                timeStr
            }
        } catch (_: Throwable) {
            timeStr
        }
    }

    private fun withAlpha(color: Int, alpha: Int): Int {
        return Color.argb(alpha.coerceIn(0, 255), Color.red(color), Color.green(color), Color.blue(color))
    }

    private inner class DrawerRootView(context: Context) : FrameLayout(context) {
        override fun dispatchKeyEvent(event: KeyEvent): Boolean {
            return if (handleKeyEvent(event)) true else super.dispatchKeyEvent(event)
        }

        override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean {
            return if (handleGenericMotionEvent(event)) true else super.dispatchGenericMotionEvent(event)
        }
    }
}
