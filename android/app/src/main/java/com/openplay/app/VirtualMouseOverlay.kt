package com.openplay.app

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.DisplayMetrics
import android.util.Log
import android.view.Gravity
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.TextView
import kotlin.math.abs

/**
 * Native Virtual Mouse cursor driven by Left Analog Stick, Hat D-Pad, or D-Pad keys.
 * Uses a 1x1 transparent focusable input-capture window so joystick & button events never
 * leak into the app underneath, briefly yielding focus only during the 80ms tap gesture.
 */
class VirtualMouseOverlay(
    private val service: AccessibilityService
) {
    companion object {
        private const val TAG = "OpenPlayVMouse"
        private const val STICK_DEADZONE = 0.18f
    }

    private val windowManager = service.getSystemService(Context.WINDOW_SERVICE) as WindowManager
    private val handler = Handler(Looper.getMainLooper())

    private var cursorView: CursorPointerView? = null
    private var cursorParams: WindowManager.LayoutParams? = null
    private var captureView: MouseInputCaptureView? = null
    private var captureParams: WindowManager.LayoutParams? = null
    private var hintPill: TextView? = null

    private var screenW = 1920
    private var screenH = 1080
    private var cursorX = 960f
    private var cursorY = 540f

    private var accentColor: Int = Color.parseColor("#8B5CF6")

    private var upHeld = false
    private var downHeld = false
    private var leftHeld = false
    private var rightHeld = false
    private var stickX = 0f
    private var stickY = 0f
    private var moveStartMs = 0L
    private var lastTickMs = 0L

    var isActive: Boolean = false
        private set

    private val tickRunnable = object : Runnable {
        override fun run() {
            if (!isActive) return
            val dpadX = (if (rightHeld) 1f else 0f) - (if (leftHeld) 1f else 0f)
            val dpadY = (if (downHeld) 1f else 0f) - (if (upHeld) 1f else 0f)
            val dx = if (abs(stickX) > STICK_DEADZONE) stickX else dpadX
            val dy = if (abs(stickY) > STICK_DEADZONE) stickY else dpadY

            if (dx != 0f || dy != 0f) {
                val now = SystemClock.uptimeMillis()
                if (moveStartMs == 0L) moveStartMs = now
                val dt = ((now - lastTickMs).coerceIn(8L, 48L)) / 1000f
                lastTickMs = now

                val speedPxPerSec = if (abs(stickX) > STICK_DEADZONE || abs(stickY) > STICK_DEADZONE) {
                    // Proportional smooth analog speed (up to 1150 px/s at full deflection)
                    1150f
                } else {
                    val heldSec = ((now - moveStartMs) / 1000f).coerceIn(0f, 0.65f)
                    380f + (heldSec / 0.65f) * 860f
                }

                val norm = if (dpadX != 0f && dpadY != 0f && abs(stickX) <= STICK_DEADZONE && abs(stickY) <= STICK_DEADZONE) {
                    0.7071f
                } else {
                    1f
                }
                cursorX = (cursorX + dx * norm * speedPxPerSec * dt).coerceIn(8f, (screenW - 8).toFloat())
                cursorY = (cursorY + dy * norm * speedPxPerSec * dt).coerceIn(8f, (screenH - 8).toFloat())
                updateCursorPosition()
                handler.postDelayed(this, 16L)
            } else {
                moveStartMs = 0L
            }
        }
    }

    fun setAccentColor(color: Int) {
        accentColor = color
        cursorView?.setAccent(color)
    }

    fun start(): Boolean {
        if (isActive) return true
        refreshDisplayBounds()
        cursorX = screenW / 2f
        cursorY = screenH / 2f

        val density = service.resources.displayMetrics.density
        val sizePx = (36 * density).toInt()
        val overlayType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY
        } else {
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
        }

        val view = CursorPointerView(service).apply {
            setAccent(accentColor)
        }
        val params = WindowManager.LayoutParams(
            sizePx,
            sizePx,
            overlayType,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
                WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = (cursorX - sizePx / 2f).toInt()
            y = (cursorY - sizePx / 2f).toInt()
        }

        // Focusable 1x1 transparent input-capture window so Left Stick, Hat D-Pad, A & B
        // are captured exclusively by Virtual Mouse without leaking to the game behind it
        val capture = MouseInputCaptureView(service).apply {
            isFocusable = true
            isFocusableInTouchMode = true
        }
        val capParams = WindowManager.LayoutParams(
            1,
            1,
            overlayType,
            WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
        }

        return try {
            windowManager.addView(view, params)
            windowManager.addView(capture, capParams)
            capture.requestFocus()
            cursorView = view
            cursorParams = params
            captureView = capture
            captureParams = capParams
            showHintPill(overlayType, density)
            isActive = true
            Log.i(TAG, "Virtual Mouse started at (${cursorX.toInt()}, ${cursorY.toInt()})")
            true
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to start Virtual Mouse: ${t.message}")
            stop()
            false
        }
    }

    fun stop() {
        isActive = false
        upHeld = false
        downHeld = false
        leftHeld = false
        rightHeld = false
        stickX = 0f
        stickY = 0f
        moveStartMs = 0L
        handler.removeCallbacks(tickRunnable)
        captureView?.let { v ->
            try { windowManager.removeViewImmediate(v) } catch (_: Throwable) {}
        }
        captureView = null
        captureParams = null
        cursorView?.let { v ->
            try { windowManager.removeViewImmediate(v) } catch (_: Throwable) {}
        }
        cursorView = null
        cursorParams = null
        hintPill?.let { v ->
            try { windowManager.removeViewImmediate(v) } catch (_: Throwable) {}
        }
        hintPill = null
    }

    fun handleKeyEvent(event: KeyEvent): Boolean {
        if (!isActive) return false
        val code = event.keyCode
        val isDown = event.action == KeyEvent.ACTION_DOWN
        val isUp = event.action == KeyEvent.ACTION_UP

        when (code) {
            KeyEvent.KEYCODE_DPAD_UP -> {
                if (isDown) { upHeld = true; startTickIfNeeded() } else if (isUp) { upHeld = false }
                return true
            }
            KeyEvent.KEYCODE_DPAD_DOWN -> {
                if (isDown) { downHeld = true; startTickIfNeeded() } else if (isUp) { downHeld = false }
                return true
            }
            KeyEvent.KEYCODE_DPAD_LEFT -> {
                if (isDown) { leftHeld = true; startTickIfNeeded() } else if (isUp) { leftHeld = false }
                return true
            }
            KeyEvent.KEYCODE_DPAD_RIGHT -> {
                if (isDown) { rightHeld = true; startTickIfNeeded() } else if (isUp) { rightHeld = false }
                return true
            }
            KeyEvent.KEYCODE_BUTTON_A, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER -> {
                if (isDown && event.repeatCount == 0) {
                    dispatchClickAtCursor()
                }
                return true
            }
            KeyEvent.KEYCODE_BUTTON_B, KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_ESCAPE -> {
                if (isDown && event.repeatCount == 0) {
                    stop()
                }
                return true
            }
        }
        // Swallow other gamepad keys while Virtual Mouse is active so they don't leak underneath
        val isGamepad = (event.source and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD ||
            (event.source and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK
        return isGamepad
    }

    fun handleGenericMotionEvent(event: MotionEvent): Boolean {
        if (!isActive) return false
        val isJoystick = (event.source and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK ||
            (event.source and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD ||
            (event.source and InputDevice.SOURCE_DPAD) == InputDevice.SOURCE_DPAD
        if (!isJoystick) return false

        val lx = event.getAxisValue(MotionEvent.AXIS_X)
        val ly = event.getAxisValue(MotionEvent.AXIS_Y)
        val hx = event.getAxisValue(MotionEvent.AXIS_HAT_X)
        val hy = event.getAxisValue(MotionEvent.AXIS_HAT_Y)

        stickX = if (abs(lx) > STICK_DEADZONE) lx else 0f
        stickY = if (abs(ly) > STICK_DEADZONE) ly else 0f

        leftHeld = hx < -0.5f
        rightHeld = hx > 0.5f
        upHeld = hy < -0.5f
        downHeld = hy > 0.5f

        if (stickX != 0f || stickY != 0f || leftHeld || rightHeld || upHeld || downHeld) {
            startTickIfNeeded()
        }
        return true
    }

    private fun startTickIfNeeded() {
        lastTickMs = SystemClock.uptimeMillis()
        handler.removeCallbacks(tickRunnable)
        handler.post(tickRunnable)
    }

    private fun updateCursorPosition() {
        val v = cursorView ?: return
        val p = cursorParams ?: return
        p.x = (cursorX - p.width / 2f).toInt()
        p.y = (cursorY - p.height / 2f).toInt()
        try {
            windowManager.updateViewLayout(v, p)
        } catch (_: Throwable) {}
    }

    private fun setCaptureFocusable(focusable: Boolean) {
        val cap = captureView ?: return
        val params = captureParams ?: return
        params.flags = if (focusable) {
            WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL
        } else {
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL
        }
        try {
            windowManager.updateViewLayout(cap, params)
            if (focusable) cap.requestFocus()
        } catch (_: Throwable) {}
    }

    private fun dispatchClickAtCursor() {
        cursorView?.triggerClickPulse()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
            // Briefly yield focus while dispatching the tap so the target app accepts focus/click cleanly
            setCaptureFocusable(false)
            handler.postDelayed({
                try {
                    val path = Path().apply {
                        moveTo(cursorX, cursorY)
                        lineTo(cursorX + 0.5f, cursorY + 0.5f)
                    }
                    val stroke = GestureDescription.StrokeDescription(path, 0L, 45L)
                    val gesture = GestureDescription.Builder().addStroke(stroke).build()
                    service.dispatchGesture(gesture, null, null)
                } catch (t: Throwable) {
                    Log.w(TAG, "Gesture tap failed: ${t.message}")
                }
                handler.postDelayed({
                    if (isActive) setCaptureFocusable(true)
                }, 90L)
            }, 15L)
        }
    }

    private fun refreshDisplayBounds() {
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val bounds = windowManager.currentWindowMetrics.bounds
                if (bounds.width() > 0 && bounds.height() > 0) {
                    screenW = bounds.width()
                    screenH = bounds.height()
                    return
                }
            }
            val dm = DisplayMetrics()
            @Suppress("DEPRECATION")
            windowManager.defaultDisplay?.getRealMetrics(dm)
            if (dm.widthPixels > 0 && dm.heightPixels > 0) {
                screenW = dm.widthPixels
                screenH = dm.heightPixels
            }
        } catch (_: Throwable) {}
    }

    private fun showHintPill(overlayType: Int, density: Float) {
        val pill = TextView(service).apply {
            text = "VIRTUAL MOUSE  ·  STICK / D-PAD MOVE  ·  A CLICK  ·  B EXIT"
            setTextColor(Color.argb(235, 241, 245, 249))
            textSize = 10.5f
            letterSpacing = 0.06f
            setPadding((14 * density).toInt(), (6 * density).toInt(), (14 * density).toInt(), (6 * density).toInt())
            background = GradientDrawable().apply {
                setColor(Color.argb(220, 11, 14, 23))
                cornerRadius = 999f
                setStroke((1 * density).toInt(), Color.argb(120, 255, 255, 255))
            }
        }
        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            overlayType,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL
            y = (22 * density).toInt()
        }
        try {
            windowManager.addView(pill, params)
            hintPill = pill
        } catch (_: Throwable) {}
    }

    private inner class MouseInputCaptureView(context: Context) : View(context) {
        override fun dispatchKeyEvent(event: KeyEvent): Boolean {
            return if (handleKeyEvent(event)) true else super.dispatchKeyEvent(event)
        }

        override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean {
            return if (handleGenericMotionEvent(event)) true else super.dispatchGenericMotionEvent(event)
        }
    }

    private class CursorPointerView(context: Context) : View(context) {
        private var accent = Color.parseColor("#8B5CF6")
        private var pulseProgress = 0f

        private val ringPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = 3f * context.resources.displayMetrics.density
            color = accent
        }
        private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.FILL
            color = Color.WHITE
            setShadowLayer(8f, 0f, 2f, Color.argb(210, 0, 0, 0))
        }
        private val pulsePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = 2.5f * context.resources.displayMetrics.density
            color = Color.WHITE
        }

        fun setAccent(color: Int) {
            accent = color
            ringPaint.color = color
            invalidate()
        }

        fun triggerClickPulse() {
            pulseProgress = 1f
            invalidate()
            postDelayed({
                pulseProgress = 0.5f
                invalidate()
            }, 60L)
            postDelayed({
                pulseProgress = 0f
                invalidate()
            }, 130L)
        }

        override fun onDraw(canvas: Canvas) {
            val cx = width / 2f
            val cy = height / 2f
            val density = resources.displayMetrics.density
            if (pulseProgress > 0f) {
                pulsePaint.alpha = (pulseProgress * 220).toInt()
                canvas.drawCircle(cx, cy, (10f + (1f - pulseProgress) * 7f) * density, pulsePaint)
            }
            canvas.drawCircle(cx, cy, 8.5f * density, ringPaint)
            canvas.drawCircle(cx, cy, 4.5f * density, fillPaint)
        }
    }
}
