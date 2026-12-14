package com.openplay.app

import android.app.AppOpsManager
import android.app.usage.UsageEvents
import android.app.usage.UsageStatsManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Process
import android.provider.Settings
import android.util.Log

object AndroidUsageTracker {
    private const val TAG = "AndroidUsageTracker"

    @Suppress("DEPRECATION")
    fun hasUsageAccess(context: Context): Boolean {
        return try {
            val appOps = context.getSystemService(Context.APP_OPS_SERVICE) as? AppOpsManager
                ?: return false
            val mode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                appOps.unsafeCheckOpNoThrow(
                    AppOpsManager.OPSTR_GET_USAGE_STATS,
                    Process.myUid(),
                    context.packageName
                )
            } else {
                appOps.checkOpNoThrow(
                    AppOpsManager.OPSTR_GET_USAGE_STATS,
                    Process.myUid(),
                    context.packageName
                )
            }
            mode == AppOpsManager.MODE_ALLOWED
        } catch (t: Throwable) {
            Log.w(TAG, "Failed checking usage stats permission", t)
            false
        }
    }

    fun openUsageAccessSettings(context: Context) {
        try {
            val intent = Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            context.startActivity(intent)
        } catch (t: Throwable) {
            Log.e(TAG, "Failed opening Usage Access settings", t)
        }
    }

    /**
     * Computes exact foreground duration (in seconds) for `packageName` between
     * `startTimeMs` and `endTimeMs` using Android's native UsageStatsManager.
     * Falls back cleanly to wall-clock elapsed time when Usage Access isn't granted yet.
     */
    fun measureForegroundSeconds(
        context: Context,
        packageName: String,
        startTimeMs: Long,
        endTimeMs: Long
    ): Long {
        val wallSeconds = ((endTimeMs - startTimeMs) / 1000L).coerceAtLeast(0L)
        if (wallSeconds <= 0L) return 0L
        if (!hasUsageAccess(context)) {
            return wallSeconds
        }

        return try {
            val usm = context.getSystemService(Context.USAGE_STATS_SERVICE) as? UsageStatsManager
                ?: return wallSeconds
            val events = usm.queryEvents((startTimeMs - 3_000L).coerceAtLeast(0L), endTimeMs + 1_000L)
            val event = UsageEvents.Event()

            var totalMs = 0L
            var activeStart: Long? = null

            while (events.hasNextEvent()) {
                events.getNextEvent(event)
                if (event.packageName != packageName) continue
                val ts = event.timeStamp.coerceIn(startTimeMs, endTimeMs)

                when (event.eventType) {
                    UsageEvents.Event.ACTIVITY_RESUMED,
                    UsageEvents.Event.MOVE_TO_FOREGROUND -> {
                        if (activeStart == null) {
                            activeStart = ts
                        }
                    }
                    UsageEvents.Event.ACTIVITY_PAUSED,
                    UsageEvents.Event.MOVE_TO_BACKGROUND -> {
                        val s = activeStart
                        if (s != null && ts >= s) {
                            totalMs += (ts - s)
                            activeStart = null
                        }
                    }
                }
            }

            // If still resumed at endTimeMs, close the interval
            val openStart = activeStart
            if (openStart != null && endTimeMs >= openStart) {
                totalMs += (endTimeMs - openStart)
            }

            val measuredSec = totalMs / 1000L
            // If UsageStats returned 0 (e.g. runner handed off to a helper process), keep wall-clock fallback
            if (measuredSec > 0L) measuredSec else wallSeconds
        } catch (t: Throwable) {
            Log.w(TAG, "UsageStats query failed for $packageName; using wall-clock fallback", t)
            wallSeconds
        }
    }
}
