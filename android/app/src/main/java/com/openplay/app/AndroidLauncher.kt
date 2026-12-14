package com.openplay.app

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.storage.StorageManager
import android.util.Log
import androidx.core.content.FileProvider
import org.json.JSONObject
import java.io.File

object AndroidLauncher {
    private const val TAG = "AndroidLauncher"

    private fun buildContentUri(context: Context, filePath: String): Uri? {
        return try {
            val file = File(filePath)
            if (!file.exists()) return null
            FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
        } catch (t: Throwable) {
            Log.w(TAG, "FileProvider URI creation failed for $filePath", t)
            null
        }
    }

    /**
     * Launches a native Android APK directly via PackageManager.
     */
    fun launchNativePackage(context: Context, packageName: String): Result<String> {
        val pkg = packageName.removePrefix("android://").trim()
        if (pkg.isEmpty()) return Result.failure(IllegalArgumentException("Empty package name"))

        val launchIntent = context.packageManager.getLaunchIntentForPackage(pkg)
            ?: return Result.failure(IllegalStateException("App '$pkg' is not installed or has no launcher activity."))

        launchIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            context.startActivity(launchIntent)
            Result.success(pkg)
        } catch (t: Throwable) {
            Result.failure(t)
        }
    }

    /**
     * Launches a ROM file inside the chosen Android emulator using emulator-specific
     * Intent contracts + Android 13-safe FileProvider `content://` URIs.
     */
    fun launchEmulatorRom(
        context: Context,
        emulatorPackageRaw: String,
        romPath: String,
        coreName: String? = null
    ): Result<String> {
        val pkg = emulatorPackageRaw.removePrefix("android://").trim()
        if (pkg.isEmpty()) return Result.failure(IllegalArgumentException("No emulator package configured"))

        val romFile = File(romPath)
        if (!romFile.exists()) {
            return Result.failure(IllegalStateException("ROM file not found on device: $romPath"))
        }

        val contentUri = buildContentUri(context, romPath)
        val intentsToTry = mutableListOf<Intent>()

        when {
            pkg.startsWith("com.retroarch") -> {
                val cfgPath = "/storage/emulated/0/Android/data/$pkg/files/retroarch.cfg"
                val libretroCore = resolveRetroArchAndroidCorePath(pkg, coreName)
                intentsToTry.add(Intent(Intent.ACTION_MAIN).apply {
                    component = ComponentName(pkg, "com.retroarch.browser.retroactivity.RetroActivityFuture")
                    putExtra("ROM", romPath)
                    if (!libretroCore.isNullOrBlank()) {
                        putExtra("LIBRETRO", libretroCore)
                    }
                    putExtra("CONFIGFILE", cfgPath)
                    putExtra("IME", "com.android.inputmethod.latin/.LatinIME")
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                })
            }

            pkg.startsWith("org.dolphinemu") -> {
                intentsToTry.add(Intent(Intent.ACTION_MAIN).apply {
                    component = ComponentName(pkg, "org.dolphinemu.dolphinemu.ui.main.MainActivity")
                    putExtra("AutoStartFile", contentUri?.toString() ?: romPath)
                    if (contentUri != null) {
                        data = contentUri
                        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                    }
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                })
                intentsToTry.add(Intent(Intent.ACTION_VIEW).apply {
                    setPackage(pkg)
                    if (contentUri != null) {
                        setDataAndType(contentUri, "*/*")
                        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                    }
                    putExtra("AutoStartFile", romPath)
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                })
            }

            pkg.startsWith("me.magnum.melonds") -> {
                intentsToTry.add(Intent(Intent.ACTION_MAIN).apply {
                    component = ComponentName(pkg, "me.magnum.melonds.ui.emulator.EmulatorActivity")
                    putExtra("PATH", romPath)
                    if (contentUri != null) {
                        putExtra("URI", contentUri.toString())
                        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                    }
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                })
            }

            pkg == "info.cemu.cemu" -> {
                if (contentUri != null) {
                    intentsToTry.add(Intent(Intent.ACTION_VIEW).apply {
                        setPackage(pkg)
                        setDataAndType(contentUri, "*/*")
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                    })
                }
            }

            pkg == "come.nanodata.armsx2" || pkg == "xyz.aethersx2.android" -> {
                intentsToTry.add(Intent(Intent.ACTION_MAIN).apply {
                    component = ComponentName(pkg, "xyz.aethersx2.android.EmulationActivity")
                    putExtra("bootPath", romPath)
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                })
                if (contentUri != null) {
                    intentsToTry.add(Intent(Intent.ACTION_VIEW).apply {
                        setPackage(pkg)
                        setDataAndType(contentUri, "*/*")
                        putExtra("bootPath", romPath)
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                    })
                }
            }

            pkg == "dev.nxnative.android.peanuts" || pkg == "dev.bananative.android" -> {
                if (contentUri != null) {
                    intentsToTry.add(Intent(Intent.ACTION_VIEW).apply {
                        component = ComponentName(pkg, "$pkg.Open")
                        setDataAndType(contentUri, "*/*")
                        addFlags(
                            Intent.FLAG_ACTIVITY_NEW_TASK or
                                Intent.FLAG_GRANT_READ_URI_PERMISSION or
                                Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                        )
                    })
                    intentsToTry.add(Intent(Intent.ACTION_VIEW).apply {
                        setPackage(pkg)
                        setDataAndType(contentUri, "*/*")
                        addFlags(
                            Intent.FLAG_ACTIVITY_NEW_TASK or
                                Intent.FLAG_GRANT_READ_URI_PERMISSION or
                                Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                        )
                    })
                }
            }

            pkg.contains("yuzu") || pkg.contains("eden") || pkg.contains("citron") || pkg.contains("sudachi") || pkg.contains("hokkaido") -> {
                if (contentUri != null) {
                    intentsToTry.add(Intent(Intent.ACTION_VIEW).apply {
                        setPackage(pkg)
                        setDataAndType(contentUri, "*/*")
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                    })
                }
            }

            pkg == "com.github.stenzek.duckstation" -> {
                intentsToTry.add(Intent(Intent.ACTION_MAIN).apply {
                    component = ComponentName(pkg, "com.github.stenzek.duckstation.EmulationActivity")
                    putExtra("bootPath", romPath)
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                })
            }

            pkg.startsWith("org.ppsspp") -> {
                intentsToTry.add(Intent(Intent.ACTION_VIEW).apply {
                    component = ComponentName(pkg, "org.ppsspp.ppsspp.PpssppActivity")
                    putExtra("org.ppsspp.ppsspp.Shortcuts", romPath)
                    if (contentUri != null) {
                        setDataAndType(contentUri, "*/*")
                        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    }
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                })
            }

            pkg.contains("citra") || pkg.contains("lime3ds") || pkg.contains("azahar") -> {
                if (contentUri != null) {
                    intentsToTry.add(Intent(Intent.ACTION_VIEW).apply {
                        setPackage(pkg)
                        setDataAndType(contentUri, "*/*")
                        putExtra("SelectedGame", romPath)
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    })
                }
            }
        }

        // Generic VIEW fallback with FileProvider URI
        if (contentUri != null) {
            intentsToTry.add(Intent(Intent.ACTION_VIEW).apply {
                setPackage(pkg)
                setDataAndType(contentUri, "*/*")
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            })
        }

        // Final fallback: open emulator directly
        context.packageManager.getLaunchIntentForPackage(pkg)?.let { fallback ->
            fallback.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            intentsToTry.add(fallback)
        }

        var lastErr: Throwable? = null
        for (intent in intentsToTry) {
            try {
                context.startActivity(intent)
                Log.i(TAG, "Launched ROM '$romPath' with $pkg via ${intent.component ?: intent.action}")
                return Result.success(pkg)
            } catch (t: Throwable) {
                lastErr = t
                Log.d(TAG, "Intent attempt failed for $pkg: ${t.message}")
            }
        }

        return Result.failure(lastErr ?: IllegalStateException("Could not launch emulator $pkg"))
    }

    /**
     * Hands off a Steam / PC title to an installed Android PC runner (BanaNative/GameNative,
     * DroidDeck, GameHub, Winlator) with deep-link attempt + graceful launcher handoff.
     */
    private fun normalizeTitleKey(raw: String): String {
        val sb = StringBuilder(raw.length)
        for (ch in raw.lowercase()) {
            if (ch in 'a'..'z' || ch in '0'..'9') sb.append(ch)
        }
        return sb.toString()
    }

    /**
     * Looks up a game's 64-bit Steam Shortcut GameID in DroidDeck's exported `.droiddeck-sync.json`
     * across internal storage and microSD cards so GOG, Epic, Amazon, and Custom `.exe` games
     * launch directly via `droiddeck://game/<64-bit-id>`.
     */
    private fun resolveDroidDeckSyncGameId(context: Context, gameTitle: String?): String? {
        val targetKey = normalizeTitleKey(gameTitle ?: return null)
        if (targetKey.isEmpty()) return null

        val roots = LinkedHashSet<String>()
        roots.add("/storage/emulated/0")
        try {
            val sm = context.getSystemService(Context.STORAGE_SERVICE) as? StorageManager
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && sm != null) {
                for (vol in sm.storageVolumes) {
                    vol.directory?.absolutePath?.let { roots.add(it) }
                }
            }
        } catch (_: Throwable) {}

        val syncFiles = LinkedHashSet<File>()
        for (root in roots) {
            val base = File(root)
            for (rel in listOf(
                "Emulators/Steam/.droiddeck-sync.json",
                "ROMs/Steam/.droiddeck-sync.json",
                "Roms/Steam/.droiddeck-sync.json",
                "Games/Steam/.droiddeck-sync.json",
                "DroidDeck/.droiddeck-sync.json"
            )) {
                val f = File(base, rel)
                if (f.isFile) syncFiles.add(f)
            }
            for (container in listOf("Emulators", "ROMs", "Roms")) {
                File(base, container).listFiles()?.forEach { sub ->
                    if (sub.isDirectory) {
                        val f = File(sub, ".droiddeck-sync.json")
                        if (f.isFile) syncFiles.add(f)
                    }
                }
            }
        }

        for (file in syncFiles) {
            try {
                val json = JSONObject(file.readText())
                val games = json.optJSONObject("games") ?: continue
                val keys = games.keys()
                while (keys.hasNext()) {
                    val fileName = keys.next()
                    val stem = fileName.substringBeforeLast('.')
                    if (normalizeTitleKey(stem) == targetKey) {
                        val idVal = games.optString(fileName, "").trim()
                        if (idVal.isNotEmpty()) {
                            return idVal
                        }
                    }
                }
            } catch (_: Throwable) {}
        }
        return null
    }

    fun launchSteamViaRunner(
        context: Context,
        runnerPackageRaw: String,
        steamAppId: String?,
        gameTitle: String?,
        store: String? = null,
        launchArgs: String? = null
    ): Result<String> {
        val pkg = runnerPackageRaw.removePrefix("android://").trim()
        if (pkg.isEmpty()) {
            return Result.failure(IllegalArgumentException("No Android PC runner configured"))
        }

        val intentsToTry = mutableListOf<Intent>()
        val cleanAppId = steamAppId?.trim().takeUnless { it.isNullOrEmpty() }
        val cleanStore = store?.trim()?.lowercase().orEmpty()
        val cleanLaunchArgs = launchArgs?.trim().takeUnless { it.isNullOrEmpty() }

        // Deep-link attempts for BanaNative / GameNative
        if (cleanAppId != null && (pkg == "dev.bananative.android" || pkg.contains("gamenative"))) {
            intentsToTry.add(Intent(Intent.ACTION_VIEW, Uri.parse("gamenative://launch/$cleanAppId")).apply {
                setPackage(pkg)
                putExtra("app_id", cleanAppId.toIntOrNull() ?: cleanAppId)
                putExtra("steam_appid", cleanAppId)
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            })
            intentsToTry.add(Intent(Intent.ACTION_VIEW, Uri.parse("steam://run/$cleanAppId")).apply {
                setPackage(pkg)
                putExtra("app_id", cleanAppId.toIntOrNull() ?: cleanAppId)
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            })
        }

        // Deep-link for DroidDeck: FrontEndActivity ONLY accepts `droiddeck://game/<id>`
        // (32-bit Steam AppID for Steam titles; 64-bit Steam Shortcut GameID for GOG/Epic/Custom titles)
        if (pkg == "com.droiddeck.launcher") {
            val droidDeckUri: String? = when {
                cleanLaunchArgs != null && cleanLaunchArgs.startsWith("droiddeck://game/", ignoreCase = true) -> {
                    cleanLaunchArgs
                }
                cleanStore == "steam" && cleanAppId != null -> {
                    "droiddeck://game/$cleanAppId"
                }
                else -> {
                    val syncId = resolveDroidDeckSyncGameId(context, gameTitle)
                    when {
                        syncId != null -> "droiddeck://game/$syncId"
                        cleanAppId != null && (cleanAppId.toULongOrNull() ?: 0UL) >= 4294967296UL -> {
                            "droiddeck://game/$cleanAppId"
                        }
                        else -> null
                    }
                }
            }

            if (droidDeckUri != null) {
                val resolvedId = droidDeckUri.substringAfterLast('/')
                intentsToTry.add(Intent(Intent.ACTION_VIEW, Uri.parse(droidDeckUri)).apply {
                    component = ComponentName(pkg, "com.droiddeck.launcher.FrontEndActivity")
                    putExtra("steam_appid", resolvedId)
                    putExtra("game_id", resolvedId)
                    if (!gameTitle.isNullOrBlank()) putExtra("title", gameTitle)
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                })
                intentsToTry.add(Intent(Intent.ACTION_VIEW, Uri.parse(droidDeckUri)).apply {
                    setPackage(pkg)
                    putExtra("steam_appid", resolvedId)
                    putExtra("game_id", resolvedId)
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                })
            }
        }

        // Reliable launcher handoff when no direct deep-link ID is available
        context.packageManager.getLaunchIntentForPackage(pkg)?.let { launchIntent ->
            if (!gameTitle.isNullOrBlank()) {
                launchIntent.putExtra("title", gameTitle)
            }
            launchIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            intentsToTry.add(launchIntent)
        }

        var lastErr: Throwable? = null
        for (intent in intentsToTry) {
            try {
                context.startActivity(intent)
                Log.i(TAG, "Launched PC title (store=$cleanStore, appid=$cleanAppId, uri=${intent.data}) via $pkg")
                return Result.success(pkg)
            } catch (t: Throwable) {
                lastErr = t
            }
        }

        return Result.failure(lastErr ?: IllegalStateException("Android PC runner '$pkg' is not installed."))
    }

    private fun resolveRetroArchAndroidCorePath(pkg: String, coreName: String?): String? {
        val raw = coreName?.trim().takeUnless { it.isNullOrEmpty() } ?: return null
        if (raw.startsWith("/")) return raw
        val normalized = raw
            .removeSuffix(".dll")
            .removeSuffix(".so")
            .let { if (it.endsWith("_android")) "$it.so" else "${it}_android.so" }
        return "/data/data/$pkg/cores/$normalized"
    }
}
