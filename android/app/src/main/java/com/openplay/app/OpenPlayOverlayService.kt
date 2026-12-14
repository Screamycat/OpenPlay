package com.openplay.app

import android.accessibilityservice.AccessibilityService
import android.app.ActivityManager
import android.app.usage.UsageStatsManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.display.DisplayManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import android.view.InputDevice
import android.view.KeyEvent
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo

/**
 * Isolated `:overlay` AccessibilityService (~15-25 MB RAM, zero WebView):
 *  - Global Guide button (primary) + configurable fallback chord listener for the right-side
 *    Console Side Menu across any running game or emulator.
 *  - Automatic HDMI / TV dock detection (even when OpenPlay is closed): auto-launches OpenPlay
 *    into Console Mode, blacks out Screen-2 OLED, dims internal Top Screen, and cleanly restores
 *    everything on undock.
 *  - Controller-native Recent Apps switcher & closer (replaces Android's touch-only Recents),
 *    Global Virtual Mouse cursor, and system controls (Back / Home / Sleep).
 */
class OpenPlayOverlayService : AccessibilityService() {

    companion object {
        private const val TAG = "OpenPlayOverlaySvc"
        private const val TOGGLE_DEBOUNCE_MS = 420L
        private const val STALE_KEY_MS = 3000L
        private const val LINUX_BTN_MODE = 316       // 0x13c: Xbox / 8BitDo / Thor Guide button
        private const val LINUX_KEY_HOMEPAGE = 172   // 0xac: Gamepad Home key
    }

    private lateinit var displayManager: DisplayManager
    private lateinit var dockedDisplay: DockedDisplayManager
    private lateinit var virtualMouse: VirtualMouseOverlay
    private lateinit var drawer: ConsoleOverlayDrawer

    private val mainHandler = Handler(Looper.getMainLooper())
    private var config: OverlayConfig = OverlayConfig()
    private var wasDocked: Boolean = false

    private val heldKeys = HashMap<Int, Long>()
    private var lastToggleAtMs: Long = 0L

    // Live MRU stack of foreground app packages (supplements UsageStatsManager)
    private val mruPackages = ArrayDeque<String>()
    private val closedPackages = HashMap<String, Long>()
    private var currentForegroundPkg: String? = null

    // Automated 1-click Force Stop state machine via Android's App Info screen
    private var pendingForceStopPkg: String? = null
    private var forceStopReturnPkg: String? = null
    private var forceStopClickedFirstButton: Boolean = false
    private var pendingForceStopUntilMs: Long = 0L

    private val displayListener = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(displayId: Int) {
            mainHandler.post { handleDisplayTopologyChanged("added:$displayId") }
        }

        override fun onDisplayRemoved(displayId: Int) {
            mainHandler.post { handleDisplayTopologyChanged("removed:$displayId") }
        }

        override fun onDisplayChanged(displayId: Int) = Unit
    }

    private val controlReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            when (intent?.action) {
                OverlayConfig.ACTION_CONFIG_UPDATED -> {
                    config = OverlayConfig.load(this@OpenPlayOverlayService)
                    virtualMouse.setAccentColor(config.accentColorInt())
                    Log.i(TAG, "Reloaded overlay config: combo=${config.hotkeyCombo}, autoDock=${config.autoLaunchOnDock}")
                }
                OverlayConfig.ACTION_TOGGLE_OVERLAY -> {
                    mainHandler.post { toggleDrawer() }
                }
            }
        }
    }

    override fun onServiceConnected() {
        super.onServiceConnected()
        config = OverlayConfig.load(this)
        displayManager = getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
        dockedDisplay = DockedDisplayManager(this, useAccessibilityOverlayType = true)
        virtualMouse = VirtualMouseOverlay(this).apply {
            setAccentColor(config.accentColorInt())
        }
        drawer = ConsoleOverlayDrawer(this, drawerCallbacks)

        displayManager.registerDisplayListener(displayListener, mainHandler)

        val filter = IntentFilter().apply {
            addAction(OverlayConfig.ACTION_CONFIG_UPDATED)
            addAction(OverlayConfig.ACTION_TOGGLE_OVERLAY)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(controlReceiver, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            @Suppress("DEPRECATION")
            registerReceiver(controlReceiver, filter)
        }

        wasDocked = dockedDisplay.isDockedToExternalDisplay()
        if (wasDocked) {
            applyDockedHardwareState()
        }
        Log.i(TAG, "OpenPlayOverlayService connected (docked=$wasDocked, combo=${config.hotkeyCombo})")
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        if (event == null) return
        val pkg = event.packageName?.toString()?.trim().orEmpty()
        if (event.eventType == AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED) {
            if (pkg.isNotEmpty() && !isIgnoredSystemPackage(pkg)) {
                currentForegroundPkg = pkg
                if (pkg != packageName) {
                    closedPackages.remove(pkg)
                    mruPackages.remove(pkg)
                    mruPackages.addFirst(pkg)
                    while (mruPackages.size > 12) {
                        mruPackages.removeLast()
                    }
                }
            }
        }

        if (pendingForceStopPkg != null && (pkg == "com.android.settings" || pkg.contains("settings"))) {
            if (event.eventType == AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED ||
                event.eventType == AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED
            ) {
                handlePendingForceStop()
            }
        }
    }

    private fun findClickableAncestor(node: AccessibilityNodeInfo): AccessibilityNodeInfo? {
        var cur: AccessibilityNodeInfo? = node
        repeat(4) {
            val n = cur ?: return null
            if (n.isClickable) return n
            cur = n.parent
        }
        return null
    }

    private fun clickNodeOrClickableParent(node: AccessibilityNodeInfo): Boolean {
        val target = findClickableAncestor(node) ?: return false
        if (!target.isEnabled) return false
        return target.performAction(AccessibilityNodeInfo.ACTION_CLICK)
    }

    private fun handlePendingForceStop() {
        val targetPkg = pendingForceStopPkg ?: return
        val now = SystemClock.uptimeMillis()
        if (now > pendingForceStopUntilMs) {
            val returnPkg = forceStopReturnPkg
            pendingForceStopPkg = null
            forceStopReturnPkg = null
            forceStopClickedFirstButton = false
            finishForceStopReturn(returnPkg)
            return
        }
        val root = rootInActiveWindow ?: return

        if (!forceStopClickedFirstButton) {
            val candidates = mutableListOf<AccessibilityNodeInfo>()
            for (text in listOf("Force stop", "Force close")) {
                candidates.addAll(root.findAccessibilityNodeInfosByText(text).orEmpty())
            }
            for (viewId in listOf(
                "com.android.settings:id/button3",
                "com.android.settings:id/right_button",
                "com.android.settings:id/force_stop_button"
            )) {
                candidates.addAll(root.findAccessibilityNodeInfosByViewId(viewId).orEmpty())
            }

            val match = candidates.firstOrNull { node ->
                val txt = node.text?.toString()?.lowercase().orEmpty()
                txt.contains("force") || node.viewIdResourceName?.contains("button3") == true
            } ?: return

            val clickable = findClickableAncestor(match)
            val isActionable = match.isEnabled && (clickable?.isEnabled ?: false)

            // If Force Stop is disabled (app is already stopped or protected), immediately back out
            // so the user is NEVER left stranded on Android's App Info screen.
            if (!isActionable) {
                Log.i(TAG, "Force Stop disabled for $targetPkg (already stopped); dismissing App Info")
                val returnPkg = forceStopReturnPkg
                pendingForceStopPkg = null
                forceStopReturnPkg = null
                forceStopClickedFirstButton = false
                mainHandler.postDelayed({ finishForceStopReturn(returnPkg) }, 120L)
                return
            }

            if (clickNodeOrClickableParent(match)) {
                forceStopClickedFirstButton = true
                Log.i(TAG, "Clicked Force Stop button for $targetPkg")
            } else {
                Log.i(TAG, "Force Stop click rejected for $targetPkg; dismissing App Info")
                val returnPkg = forceStopReturnPkg
                pendingForceStopPkg = null
                forceStopReturnPkg = null
                forceStopClickedFirstButton = false
                mainHandler.postDelayed({ finishForceStopReturn(returnPkg) }, 120L)
            }
        } else {
            // Confirm Force Stop dialog (OK / Force stop)
            val confirmCandidates = mutableListOf<AccessibilityNodeInfo>()
            confirmCandidates.addAll(root.findAccessibilityNodeInfosByViewId("android:id/button1").orEmpty())
            for (text in listOf("OK", "Force stop")) {
                confirmCandidates.addAll(root.findAccessibilityNodeInfosByText(text).orEmpty())
            }
            val confirmBtn = confirmCandidates.firstOrNull { node ->
                node.viewIdResourceName == "android:id/button1" ||
                    node.text?.toString().equals("OK", ignoreCase = true)
            } ?: return

            if (clickNodeOrClickableParent(confirmBtn)) {
                Log.i(TAG, "Confirmed Force Stop for $targetPkg; dismissing App Info without forcing OpenPlay")
                val returnPkg = forceStopReturnPkg
                pendingForceStopPkg = null
                forceStopReturnPkg = null
                forceStopClickedFirstButton = false
                mainHandler.postDelayed({ finishForceStopReturn(returnPkg) }, 220L)
            }
        }
    }

    /**
     * Dismisses Android's App Info screen cleanly so the user stays right in whichever app they
     * were using (or drops naturally to whatever was behind the closed app) instead of yanking
     * them into OpenPlay Console Mode.
     */
    private fun finishForceStopReturn(returnPkg: String?) {
        try {
            performGlobalAction(GLOBAL_ACTION_BACK)
        } catch (_: Throwable) {}

        // If Settings is still in the foreground 260ms later (e.g. multi-pane Settings),
        // back out once more or restore the exact app the user was in.
        mainHandler.postDelayed({
            val fg = currentForegroundPkg.orEmpty()
            if (fg == "com.android.settings" || fg.contains("settings")) {
                if (!returnPkg.isNullOrBlank()) {
                    try {
                        packageManager.getLaunchIntentForPackage(returnPkg)?.let { launch ->
                            launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)
                            startActivity(launch)
                            return@postDelayed
                        }
                    } catch (_: Throwable) {}
                }
                try {
                    performGlobalAction(GLOBAL_ACTION_BACK)
                } catch (_: Throwable) {}
            }
        }, 260L)
    }

    override fun onInterrupt() = Unit

    override fun onKeyEvent(event: KeyEvent?): Boolean {
        if (event == null) return false
        val code = event.keyCode
        val scan = event.scanCode
        val now = SystemClock.uptimeMillis()

        heldKeys.entries.removeIf { (_, ts) -> now - ts > STALE_KEY_MS }

        if (event.action == KeyEvent.ACTION_DOWN) {
            heldKeys[code] = now
        } else if (event.action == KeyEvent.ACTION_UP) {
            heldKeys.remove(code)
        }

        // Diagnostic trace for Guide / special gamepad buttons so OEM mappings are always visible
        if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0 && isGuideOrSpecialKey(event)) {
            Log.i(TAG, "Gamepad special key: keyCode=$code scanCode=$scan source=${event.source} dev=${event.device?.name}")
        }

        // 1. Primary Guide button OR configured fallback chord
        if (event.action == KeyEvent.ACTION_DOWN && isHotkeyTriggered(event)) {
            if (now - lastToggleAtMs >= TOGGLE_DEBOUNCE_MS) {
                lastToggleAtMs = now
                mainHandler.post { toggleDrawer() }
            }
            return true
        }
        // Also swallow ACTION_UP for Guide button when Guide is the active trigger
        if (event.action == KeyEvent.ACTION_UP && config.hotkeyCombo == "guide" && isGuideButtonEvent(event)) {
            return true
        }

        // 2. If Console Side Menu drawer is open, route keys directly to it
        if (::drawer.isInitialized && drawer.isShowing) {
            if (drawer.handleKeyEvent(event)) {
                return true
            }
        }

        // 3. If Virtual Mouse is active, route keys directly to it
        if (::virtualMouse.isInitialized && virtualMouse.isActive) {
            if (virtualMouse.handleKeyEvent(event)) {
                return true
            }
        }

        return super.onKeyEvent(event)
    }

    private fun isGamepadDeviceEvent(event: KeyEvent): Boolean {
        val src = event.source
        return (src and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD ||
            (src and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK ||
            (event.device?.sources?.let {
                (it and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD ||
                    (it and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK
            } == true)
    }

    private fun isGuideButtonEvent(event: KeyEvent): Boolean {
        val code = event.keyCode
        val scan = event.scanCode
        if (code == KeyEvent.KEYCODE_BUTTON_MODE) return true
        if (scan == LINUX_BTN_MODE) return true
        if (isGamepadDeviceEvent(event)) {
            if (code == KeyEvent.KEYCODE_BUTTON_16) return true
            if (code == KeyEvent.KEYCODE_HOME && (scan == LINUX_BTN_MODE || scan == LINUX_KEY_HOMEPAGE)) return true
            if (code == KeyEvent.KEYCODE_ASSIST && scan == LINUX_BTN_MODE) return true
        }
        return false
    }

    private fun isGuideOrSpecialKey(event: KeyEvent): Boolean {
        val code = event.keyCode
        return isGuideButtonEvent(event) ||
            code == KeyEvent.KEYCODE_BUTTON_START ||
            code == KeyEvent.KEYCODE_BUTTON_SELECT ||
            (isGamepadDeviceEvent(event) && (code == KeyEvent.KEYCODE_HOME || code == KeyEvent.KEYCODE_MENU || code == KeyEvent.KEYCODE_ASSIST))
    }

    private fun isHotkeyTriggered(event: KeyEvent): Boolean {
        if (event.repeatCount > 0) return false
        val pressedKey = event.keyCode
        return when (config.hotkeyCombo) {
            "guide", "guide_only" -> isGuideButtonEvent(event)
            "l1_r1_start" -> {
                val chord = setOf(
                    KeyEvent.KEYCODE_BUTTON_L1,
                    KeyEvent.KEYCODE_BUTTON_R1,
                    KeyEvent.KEYCODE_BUTTON_START
                )
                pressedKey in chord && chord.all { heldKeys.containsKey(it) }
            }
            "l3_r3" -> {
                val chord = setOf(
                    KeyEvent.KEYCODE_BUTTON_THUMBL,
                    KeyEvent.KEYCODE_BUTTON_THUMBR
                )
                pressedKey in chord && chord.all { heldKeys.containsKey(it) }
            }
            else -> {
                // Select + Start
                val chord = setOf(
                    KeyEvent.KEYCODE_BUTTON_SELECT,
                    KeyEvent.KEYCODE_BUTTON_START
                )
                pressedKey in chord && chord.all { heldKeys.containsKey(it) }
            }
        }
    }

    private fun toggleDrawer() {
        if (!::drawer.isInitialized) return
        if (drawer.isShowing) {
            drawer.dismiss()
        } else {
            if (::virtualMouse.isInitialized && virtualMouse.isActive) {
                virtualMouse.stop()
            }
            config = OverlayConfig.load(this)
            virtualMouse.setAccentColor(config.accentColorInt())
            drawer.show(config)
        }
    }

    private fun isIgnoredSystemPackage(pkg: String): Boolean {
        if (pkg.isBlank()) return true
        return pkg == "android" ||
            pkg == "com.android.systemui" ||
            pkg == "com.android.launcher3" ||
            pkg == "com.odin.odinlauncher" ||
            pkg == "com.iisulauncher" ||
            pkg == "com.android.settings" ||
            pkg == "com.google.android.inputmethod.latin" ||
            pkg.contains("inputmethod") ||
            pkg.startsWith("com.android.permissioncontroller")
    }

    private fun collectRecentApps(limit: Int = 3): List<RecentAppEntry> {
        val now = System.currentTimeMillis()
        val orderedPkgs = LinkedHashSet<String>()

        // 1. Instant in-memory MRU stack from Accessibility window events
        for (pkg in mruPackages) {
            val closedAt = closedPackages[pkg]
            if (closedAt != null && now - closedAt < 30 * 60 * 1000L) continue
            orderedPkgs.add(pkg)
        }

        // 2. Supplement with UsageStatsManager (covers apps opened before service connected)
        try {
            val usm = getSystemService(Context.USAGE_STATS_SERVICE) as? UsageStatsManager
            val stats = usm?.queryUsageStats(
                UsageStatsManager.INTERVAL_DAILY,
                now - 6L * 60L * 60L * 1000L,
                now
            ).orEmpty()
            stats.filter { it.lastTimeUsed > 0L }
                .sortedByDescending { it.lastTimeUsed }
                .forEach { st ->
                    val pkg = st.packageName ?: return@forEach
                    if (pkg == packageName || isIgnoredSystemPackage(pkg)) return@forEach
                    val closedAt = closedPackages[pkg]
                    if (closedAt != null && st.lastTimeUsed <= closedAt) return@forEach
                    orderedPkgs.add(pkg)
                }
        } catch (_: Throwable) {}

        val pm = packageManager
        val results = mutableListOf<RecentAppEntry>()
        for (pkg in orderedPkgs) {
            if (results.size >= limit) break
            if (pkg == packageName || isIgnoredSystemPackage(pkg)) continue
            try {
                if (pm.getLaunchIntentForPackage(pkg) == null) continue
                val appInfo = pm.getApplicationInfo(pkg, 0)
                // Skip apps that are already Force Stopped so Recent Apps stays clean
                if ((appInfo.flags and android.content.pm.ApplicationInfo.FLAG_STOPPED) != 0) continue
                val label = pm.getApplicationLabel(appInfo)?.toString()?.trim().orEmpty()
                if (label.isNotEmpty()) {
                    results.add(RecentAppEntry(pkg, label))
                }
            } catch (_: Throwable) {}
        }
        return results
    }

    private fun handleDisplayTopologyChanged(reason: String) {
        if (!::dockedDisplay.isInitialized) return
        config = OverlayConfig.load(this)
        val isDockedNow = dockedDisplay.isDockedToExternalDisplay()
        Log.i(TAG, "Display topology changed ($reason): wasDocked=$wasDocked -> isDockedNow=$isDockedNow")

        if (isDockedNow && !wasDocked) {
            wasDocked = true
            wakeDeviceOnDock()
            applyDockedHardwareState()
            broadcastDockState(docked = true)
            if (config.autoLaunchOnDock) {
                launchOpenPlayConsoleMode()
            }
        } else if (!isDockedNow && wasDocked) {
            wasDocked = false
            dockedDisplay.releaseAll()
            broadcastDockState(docked = false)
        }
    }

    private fun wakeDeviceOnDock() {
        try {
            val pm = getSystemService(Context.POWER_SERVICE) as? PowerManager ?: return
            @Suppress("DEPRECATION")
            val wl = pm.newWakeLock(
                PowerManager.SCREEN_BRIGHT_WAKE_LOCK or PowerManager.ACQUIRE_CAUSES_WAKEUP,
                "openplay:dock_wake"
            )
            wl.acquire(3000L)
        } catch (_: Throwable) {}
    }

    private fun applyDockedHardwareState() {
        if (config.dockDimTopScreen) {
            dockedDisplay.setHandheldDimmed(true)
        }
    }

    private fun broadcastDockState(docked: Boolean) {
        try {
            val intent = Intent(OverlayConfig.ACTION_DOCK_STATE_CHANGED).apply {
                setPackage(packageName)
                putExtra(OverlayConfig.EXTRA_DOCKED, docked)
            }
            sendBroadcast(intent)
        } catch (_: Throwable) {}
    }

    private fun launchOpenPlayConsoleMode() {
        try {
            val intent = Intent(this, MainActivity::class.java).apply {
                addFlags(
                    Intent.FLAG_ACTIVITY_NEW_TASK or
                        Intent.FLAG_ACTIVITY_SINGLE_TOP or
                        Intent.FLAG_ACTIVITY_REORDER_TO_FRONT
                )
                putExtra(OverlayConfig.EXTRA_ENTER_CONSOLE_MODE, true)
            }
            startActivity(intent)
            Log.i(TAG, "Brought OpenPlay Console Mode to foreground")
        } catch (t: Throwable) {
            Log.w(TAG, "Launching OpenPlay Console Mode failed: ${t.message}")
        }
    }

    private val drawerCallbacks = object : ConsoleOverlayDrawer.Callbacks {
        override fun onResumeGame() = Unit

        override fun onSwitchToOpenPlayConsole() {
            launchOpenPlayConsoleMode()
        }

        override fun getRecentApps(): List<RecentAppEntry> = collectRecentApps(limit = 3)

        override fun onSwitchToApp(packageName: String) {
            try {
                packageManager.getLaunchIntentForPackage(packageName)?.let { launch ->
                    launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)
                    startActivity(launch)
                }
            } catch (t: Throwable) {
                Log.w(TAG, "Failed switching to $packageName: ${t.message}")
            }
        }

        override fun onCloseApp(packageName: String) {
            closedPackages[packageName] = System.currentTimeMillis()
            mruPackages.remove(packageName)
            try {
                // Trigger true Android Force Stop via App Info + Accessibility auto-confirm,
                // freeing 100% of game/emulator RAM and returning straight back to whatever app was open.
                pendingForceStopPkg = packageName
                forceStopReturnPkg = currentForegroundPkg?.takeIf {
                    it.isNotBlank() && it != packageName && !it.contains("settings")
                }
                forceStopClickedFirstButton = false
                pendingForceStopUntilMs = SystemClock.uptimeMillis() + 4500L

                val intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
                    data = Uri.parse("package:$packageName")
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION)
                }
                startActivity(intent)
                Log.i(TAG, "Initiated true Force Stop sequence for $packageName")

                // Failsafe watchdog: if App Info couldn't be clicked (already stopped / OEM layout),
                // back out automatically after 1.4s so the user is never stranded on Settings.
                val expectedPkg = packageName
                val expectedReturn = forceStopReturnPkg
                mainHandler.postDelayed({
                    if (pendingForceStopPkg == expectedPkg) {
                        Log.i(TAG, "Force Stop watchdog triggered for $expectedPkg; backing out of App Info")
                        pendingForceStopPkg = null
                        forceStopReturnPkg = null
                        forceStopClickedFirstButton = false
                        finishForceStopReturn(expectedReturn)
                    }
                }, 1400L)
            } catch (t: Throwable) {
                pendingForceStopPkg = null
                Log.w(TAG, "Failed opening App Info for Force Stop ($packageName): ${t.message}")
                try {
                    val am = getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
                    am?.killBackgroundProcesses(packageName)
                } catch (_: Throwable) {}
            }
        }

        override fun isDocked(): Boolean = dockedDisplay.isDockedToExternalDisplay()

        override fun isHandheldDimmed(): Boolean = dockedDisplay.isHandheldDimmed

        override fun onToggleHandheldDimmed(): Boolean {
            val next = !dockedDisplay.isHandheldDimmed
            dockedDisplay.setHandheldDimmed(next)
            return dockedDisplay.isHandheldDimmed
        }

        override fun isVirtualMouseActive(): Boolean = virtualMouse.isActive

        override fun onToggleVirtualMouse(): Boolean {
            if (virtualMouse.isActive) {
                virtualMouse.stop()
            } else {
                virtualMouse.setAccentColor(config.accentColorInt())
                virtualMouse.start()
            }
            return virtualMouse.isActive
        }

        override fun onSystemBack() {
            performGlobalAction(GLOBAL_ACTION_BACK)
        }

        override fun onSystemHome() {
            performGlobalAction(GLOBAL_ACTION_HOME)
        }

        override fun onSystemSleep() {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                performGlobalAction(GLOBAL_ACTION_LOCK_SCREEN)
            }
        }
    }

    override fun onDestroy() {
        try {
            displayManager.unregisterDisplayListener(displayListener)
        } catch (_: Throwable) {}
        try {
            unregisterReceiver(controlReceiver)
        } catch (_: Throwable) {}
        if (::drawer.isInitialized) drawer.dismiss()
        if (::virtualMouse.isInitialized) virtualMouse.stop()
        if (::dockedDisplay.isInitialized) dockedDisplay.releaseAll()
        super.onDestroy()
    }
}
