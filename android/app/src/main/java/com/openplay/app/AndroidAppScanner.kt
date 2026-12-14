package com.openplay.app

import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Drawable
import android.os.Build
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream

object AndroidAppScanner {
    private const val TAG = "AndroidAppScanner"

    data class KnownEmulatorSpec(
        val id: String,
        val name: String,
        val packages: List<String>,
        val emulatorType: String, // "retroarch" | "standalone"
        val platforms: List<String>
    )

    data class KnownSteamRunnerSpec(
        val id: String,
        val name: String,
        val packages: List<String>,
        val description: String
    )

    val KNOWN_EMULATORS: List<KnownEmulatorSpec> = listOf(
        KnownEmulatorSpec(
            id = "retroarch",
            name = "RetroArch",
            packages = listOf("com.retroarch", "com.retroarch.aarch64", "com.retroarch.ra32"),
            emulatorType = "retroarch",
            platforms = listOf(
                "Super Nintendo", "Nintendo Entertainment System", "Game Boy Advance",
                "Game Boy Color", "Game Boy", "Nintendo 64", "Sega Genesis",
                "Sony PlayStation", "Nintendo DS", "Arcade", "Sega Dreamcast"
            )
        ),
        KnownEmulatorSpec(
            id = "dolphin",
            name = "Dolphin Emulator",
            packages = listOf("org.dolphinemu.dolphinemu", "org.dolphinemu.mmjr", "org.dolphinemu.mmjr2"),
            emulatorType = "standalone",
            platforms = listOf("Nintendo GameCube", "Nintendo Wii")
        ),
        KnownEmulatorSpec(
            id = "melonds",
            name = "melonDS",
            packages = listOf("me.magnum.melonds", "me.magnum.melonds.nightly"),
            emulatorType = "standalone",
            platforms = listOf("Nintendo DS")
        ),
        KnownEmulatorSpec(
            id = "cemu",
            name = "Cemu",
            packages = listOf("info.cemu.cemu"),
            emulatorType = "standalone",
            platforms = listOf("Nintendo Wii U")
        ),
        KnownEmulatorSpec(
            id = "pcsx2",
            name = "ARMSX2 / NetherSX2",
            packages = listOf("come.nanodata.armsx2", "xyz.aethersx2.android"),
            emulatorType = "standalone",
            platforms = listOf("Sony PlayStation 2")
        ),
        KnownEmulatorSpec(
            id = "yuzu",
            name = "Yuzu / Eden / Citron",
            packages = listOf(
                "com.theemulat.yuzuemulator",
                "dev.eden.eden_emulator",
                "org.citron.citron_emu",
                "org.yuzu.yuzu_emu",
                "org.sudachi.sudachi_emu"
            ),
            emulatorType = "standalone",
            platforms = listOf("Nintendo Switch")
        ),
        KnownEmulatorSpec(
            id = "peanuts_native",
            name = "Peanuts Native",
            packages = listOf("dev.nxnative.android.peanuts"),
            emulatorType = "standalone",
            platforms = listOf("Nintendo Switch")
        ),
        KnownEmulatorSpec(
            id = "bananative",
            name = "BananaNative (Experimental)",
            packages = listOf("dev.bananative.android"),
            emulatorType = "standalone",
            platforms = listOf("Nintendo Switch 2")
        ),
        KnownEmulatorSpec(
            id = "switch2_emu",
            name = "Hokkaido / Eden NX2 (Experimental)",
            packages = listOf(
                "org.hokkaido.emu",
                "org.hokkaido.hokkaido_emu",
                "dev.eden.nx2",
                "dev.eden.eden_nx2"
            ),
            emulatorType = "standalone",
            platforms = listOf("Nintendo Switch 2")
        ),
        KnownEmulatorSpec(
            id = "duckstation",
            name = "DuckStation",
            packages = listOf("com.github.stenzek.duckstation"),
            emulatorType = "standalone",
            platforms = listOf("Sony PlayStation")
        ),
        KnownEmulatorSpec(
            id = "ppsspp",
            name = "PPSSPP",
            packages = listOf("org.ppsspp.ppsspp", "org.ppsspp.ppssppgold"),
            emulatorType = "standalone",
            platforms = listOf("Sony PlayStation Portable")
        ),
        KnownEmulatorSpec(
            id = "citra",
            name = "Azahar / Lime3DS / Citra",
            packages = listOf(
                "org.azahar_emu.azahar",
                "io.github.lime3ds.android",
                "org.citra.citra_emu",
                "org.citra.emu"
            ),
            emulatorType = "standalone",
            platforms = listOf("Nintendo 3DS")
        ),
        KnownEmulatorSpec(
            id = "drastic",
            name = "DraStic",
            packages = listOf("com.dsemu.drastic"),
            emulatorType = "standalone",
            platforms = listOf("Nintendo DS")
        ),
        KnownEmulatorSpec(
            id = "wiids",
            name = "WiiDS",
            packages = listOf("io.github.maddex712.wiids"),
            emulatorType = "standalone",
            platforms = listOf("Nintendo Wii", "Nintendo DS")
        ),
        KnownEmulatorSpec(
            id = "vita3k",
            name = "Vita3K",
            packages = listOf("org.vita3k.emulator"),
            emulatorType = "standalone",
            platforms = listOf("PlayStation Vita")
        )
    )

    val KNOWN_STEAM_RUNNERS: List<KnownSteamRunnerSpec> = listOf(
        KnownSteamRunnerSpec(
            id = "droiddeck",
            name = "DroidDeck",
            packages = listOf("com.droiddeck.launcher"),
            description = "Steam & PC game launcher for Android (droiddeck://)"
        ),
        KnownSteamRunnerSpec(
            id = "bananative",
            name = "BanaNative / GameNative",
            packages = listOf("dev.bananative.android", "app.gamenative", "dev.gamenative.android"),
            description = "Native Steam/Proton runner for Android handhelds"
        ),
        KnownSteamRunnerSpec(
            id = "gamehub",
            name = "GameHub / GameFusion",
            packages = listOf("com.xj.landscape.launcher", "com.xiaoji.egggame"),
            description = "PC & Steam compatibility runner"
        ),
        KnownSteamRunnerSpec(
            id = "winlator",
            name = "Winlator",
            packages = listOf(
                "com.winlator",
                "com.winlator.cmod",
                "com.winlator.glibc",
                "com.winlator.frost"
            ),
            description = "Wine / Box64 Windows container runner"
        )
    )

    private val emulatorPackagesSet: Set<String> by lazy {
        KNOWN_EMULATORS.flatMap { it.packages }.toSet()
    }

    private val steamRunnerPackagesSet: Set<String> by lazy {
        KNOWN_STEAM_RUNNERS.flatMap { it.packages }.toSet()
    }

    private fun cacheIconToDisk(context: Context, packageName: String, drawable: Drawable?): String? {
        if (drawable == null) return null
        return try {
            val iconDir = File(context.filesDir, "OpenPlay/android_icons").apply { mkdirs() }
            val safeName = packageName.replace(Regex("[^a-zA-Z0-9._-]"), "_")
            val outFile = File(iconDir, "$safeName.png")
            if (outFile.exists() && outFile.length() > 128) {
                return outFile.absolutePath
            }
            val size = 128
            val bmp = if (drawable is BitmapDrawable && drawable.bitmap != null) {
                Bitmap.createScaledBitmap(drawable.bitmap, size, size, true)
            } else {
                Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888).also { bitmap ->
                    val canvas = Canvas(bitmap)
                    drawable.setBounds(0, 0, canvas.width, canvas.height)
                    drawable.draw(canvas)
                }
            }
            FileOutputStream(outFile).use { fos ->
                bmp.compress(Bitmap.CompressFormat.PNG, 92, fos)
            }
            outFile.absolutePath
        } catch (t: Throwable) {
            Log.w(TAG, "Failed caching icon for $packageName", t)
            null
        }
    }

    private val NATIVE_GAME_ENGINE_LIBS = listOf(
        "libunity.so",
        "libil2cpp.so",
        "libue4.so",
        "libunreal.so",
        "libgodot_android.so",
        "libgodot.so",
        "libyoyo.so",
        "liblove.so",
        "libsdl2.so",
        "libsdl3.so",
        "libgdx.so",
        "libcocos2d",
        "libmonogame",
        "libfmod.so",
        "libfmodstudio.so",
        "librenpy"
    )

    @Suppress("DEPRECATION")
    private fun isLikelyGame(appInfo: ApplicationInfo, pkg: String): Boolean {
        if (pkg in emulatorPackagesSet || pkg in steamRunnerPackagesSet) return false
        if (pkg == "com.openplay.app" || pkg == "com.iisulauncher") return false

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && appInfo.category == ApplicationInfo.CATEGORY_GAME) {
            return true
        }
        if ((appInfo.flags and ApplicationInfo.FLAG_IS_GAME) != 0) {
            return true
        }

        // Universal heuristic for indie games & ports that omit android:appCategory="game":
        // check whether the APK bundles a known game engine native library (Unity, Godot, Love2D, Unreal, SDL2, GameMaker, etc.)
        val libDir = appInfo.nativeLibraryDir
        if (!libDir.isNullOrBlank()) {
            try {
                val libs = File(libDir).list()?.map { it.lowercase() }.orEmpty()
                if (libs.any { lib -> NATIVE_GAME_ENGINE_LIBS.any { marker -> lib.startsWith(marker) } }) {
                    return true
                }
            } catch (_: Throwable) {}
        }

        // Also check APK zip entries for embedded engine libs (for APKs with extractNativeLibs=false)
        val sourceApk = appInfo.publicSourceDir ?: appInfo.sourceDir
        if (!sourceApk.isNullOrBlank()) {
            try {
                java.util.zip.ZipFile(sourceApk).use { zip ->
                    val entries = zip.entries()
                    while (entries.hasMoreElements()) {
                        val name = entries.nextElement().name.lowercase()
                        if (name.startsWith("lib/") && name.endsWith(".so")) {
                            val fileName = name.substringAfterLast('/')
                            if (NATIVE_GAME_ENGINE_LIBS.any { marker -> fileName.startsWith(marker) }) {
                                return true
                            }
                        }
                    }
                }
            } catch (_: Throwable) {}
        }

        return false
    }

    @Suppress("DEPRECATION")
    fun listInstalledAppsJson(context: Context, includeNonGames: Boolean): String {
        val pm = context.packageManager
        val mainIntent = Intent(Intent.ACTION_MAIN, null).apply {
            addCategory(Intent.CATEGORY_LAUNCHER)
        }
        val activities = try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                pm.queryIntentActivities(mainIntent, PackageManager.ResolveInfoFlags.of(0))
            } else {
                pm.queryIntentActivities(mainIntent, 0)
            }
        } catch (t: Throwable) {
            Log.e(TAG, "queryIntentActivities failed", t)
            emptyList()
        }

        val seen = HashSet<String>()
        val items = mutableListOf<JSONObject>()

        for (ri in activities) {
            val ai = ri.activityInfo?.applicationInfo ?: continue
            val pkg = ai.packageName ?: continue
            if (pkg == context.packageName || !seen.add(pkg)) continue

            val isSystem = (ai.flags and ApplicationInfo.FLAG_SYSTEM) != 0 &&
                (ai.flags and ApplicationInfo.FLAG_UPDATED_SYSTEM_APP) == 0
            val isGame = isLikelyGame(ai, pkg)
            val isEmu = pkg in emulatorPackagesSet
            val isRunner = pkg in steamRunnerPackagesSet

            // Always exclude pure system utilities unless flagged as games
            if (isSystem && !isGame) continue
            if (!includeNonGames && !isGame) continue

            val label = ri.loadLabel(pm)?.toString()?.trim().takeUnless { it.isNullOrEmpty() }
                ?: ai.loadLabel(pm)?.toString()?.trim()
                ?: pkg
            val iconPath = cacheIconToDisk(context, pkg, try { ri.loadIcon(pm) } catch (_: Throwable) { null })
            val versionName = try {
                pm.getPackageInfo(pkg, 0).versionName ?: ""
            } catch (_: Throwable) {
                ""
            }

            items.add(JSONObject().apply {
                put("packageName", pkg)
                put("label", label)
                put("isGame", isGame)
                put("isEmulator", isEmu)
                put("isSteamRunner", isRunner)
                put("iconPath", iconPath ?: JSONObject.NULL)
                put("versionName", versionName)
            })
        }

        items.sortWith(compareByDescending<JSONObject> { it.optBoolean("isGame", false) }
            .thenBy { it.optString("label", "").lowercase() })

        val arr = JSONArray()
        for (obj in items) arr.put(obj)
        return arr.toString()
    }

    @Suppress("DEPRECATION")
    fun listInstalledEmulatorsJson(context: Context): String {
        val pm = context.packageManager
        val arr = JSONArray()

        for (spec in KNOWN_EMULATORS) {
            for (pkg in spec.packages) {
                val ai = try {
                    pm.getApplicationInfo(pkg, 0)
                } catch (_: Throwable) {
                    null
                } ?: continue

                val label = ai.loadLabel(pm)?.toString()?.trim().takeUnless { it.isNullOrEmpty() }
                    ?: spec.name
                val iconPath = cacheIconToDisk(context, pkg, try { ai.loadIcon(pm) } catch (_: Throwable) { null })

                arr.put(JSONObject().apply {
                    put("id", spec.id)
                    put("name", label)
                    put("packageName", pkg)
                    put("executablePath", "android://$pkg")
                    put("emulatorType", spec.emulatorType)
                    put("platforms", JSONArray(spec.platforms))
                    put("iconPath", iconPath ?: JSONObject.NULL)
                })
            }
        }
        return arr.toString()
    }

    @Suppress("DEPRECATION")
    fun listInstalledSteamRunnersJson(context: Context): String {
        val pm = context.packageManager
        val arr = JSONArray()

        for (spec in KNOWN_STEAM_RUNNERS) {
            for (pkg in spec.packages) {
                val ai = try {
                    pm.getApplicationInfo(pkg, 0)
                } catch (_: Throwable) {
                    null
                } ?: continue

                val label = ai.loadLabel(pm)?.toString()?.trim().takeUnless { it.isNullOrEmpty() }
                    ?: spec.name
                val iconPath = cacheIconToDisk(context, pkg, try { ai.loadIcon(pm) } catch (_: Throwable) { null })

                arr.put(JSONObject().apply {
                    put("id", spec.id)
                    put("name", label)
                    put("packageName", pkg)
                    put("description", spec.description)
                    put("iconPath", iconPath ?: JSONObject.NULL)
                })
            }
        }
        return arr.toString()
    }
}
