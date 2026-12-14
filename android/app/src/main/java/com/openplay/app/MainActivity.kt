package com.openplay.app

import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.Color
import android.hardware.display.DisplayManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.storage.StorageManager
import android.provider.Settings
import android.util.Log
import android.view.Display
import android.view.InputDevice
import android.view.KeyEvent
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.MimeTypeMap
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.browser.customtabs.CustomTabsIntent
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.webkit.WebViewAssetLoader
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.File
import java.io.FileInputStream
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLDecoder
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap

class MainActivity : AppCompatActivity() {
    companion object {
        private const val TAG = "OpenPlayActivity"
        private const val ASSET_HOST = "appassets.androidplatform.net"
        private const val LOCAL_FILE_PREFIX = "/local-file/"
    }

    private data class ActiveGameSession(
        val gameId: String,
        val packageName: String,
        val startedAtMs: Long
    )

    private lateinit var webView: WebView
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var removeCoreEventListener: (() -> Unit)? = null
    private var isImmersiveFullscreen = false
    @Volatile
    private var activeSession: ActiveGameSession? = null
    private var secondaryDisplayController: SecondaryDisplayController? = null
    private var foregroundDockManager: DockedDisplayManager? = null
    private var displayManager: DisplayManager? = null
    private var lastKnownDocked: Boolean = false
    @Volatile
    private var pendingEnterConsoleMode: Boolean = false

    private val dockStateReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action != OverlayConfig.ACTION_DOCK_STATE_CHANGED) return
            val docked = intent.getBooleanExtra(OverlayConfig.EXTRA_DOCKED, false)
            handleDockStateUpdate(docked, fromOverlayService = true)
        }
    }

    private val foregroundDisplayListener = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(displayId: Int) = checkForegroundDockChange()
        override fun onDisplayRemoved(displayId: Int) = checkForegroundDockChange()
        override fun onDisplayChanged(displayId: Int) = Unit
    }

    private fun checkForegroundDockChange() {
        val dm = foregroundDockManager ?: return
        val dockedNow = dm.isDockedToExternalDisplay()
        if (dockedNow != lastKnownDocked) {
            handleDockStateUpdate(dockedNow, fromOverlayService = false)
        }
    }

    private fun handleDockStateUpdate(docked: Boolean, fromOverlayService: Boolean) {
        lastKnownDocked = docked
        val cfg = OverlayConfig.load(applicationContext)
        // If the :overlay AccessibilityService isn't enabled yet, dim handheld screens cleanly without any blackout
        if (!fromOverlayService && !OverlayConfig.isAccessibilityServiceEnabled(applicationContext)) {
            if (docked && cfg.dockDimTopScreen) {
                foregroundDockManager?.setHandheldDimmed(true)
            } else if (!docked) {
                foregroundDockManager?.setHandheldDimmed(false)
            }
        }
        dispatchCoreEventToJs(
            JSONObject().apply {
                put("event", "android-dock-changed")
                put("payload", JSONObject().apply {
                    put("docked", docked)
                    put("autoLaunchOnDock", cfg.autoLaunchOnDock)
                })
            }.toString()
        )
    }

    private fun handleConsoleLaunchIntent(intent: Intent?) {
        if (intent?.getBooleanExtra(OverlayConfig.EXTRA_ENTER_CONSOLE_MODE, false) == true) {
            intent.removeExtra(OverlayConfig.EXTRA_ENTER_CONSOLE_MODE)
            pendingEnterConsoleMode = true
            dispatchCoreEventToJs(
                JSONObject().apply {
                    put("event", "android-dock-changed")
                    put("payload", JSONObject().apply {
                        put("docked", true)
                        put("autoLaunchOnDock", true)
                        put("enterConsoleMode", true)
                    })
                }.toString()
            )
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            setTurnScreenOn(true)
        }

        secondaryDisplayController = SecondaryDisplayController(this)
        foregroundDockManager = DockedDisplayManager(this, useAccessibilityOverlayType = false)
        displayManager = getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
        lastKnownDocked = foregroundDockManager?.isDockedToExternalDisplay() == true
        displayManager?.registerDisplayListener(foregroundDisplayListener, null)

        val dockFilter = IntentFilter(OverlayConfig.ACTION_DOCK_STATE_CHANGED)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(dockStateReceiver, dockFilter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            @Suppress("DEPRECATION")
            registerReceiver(dockStateReceiver, dockFilter)
        }

        WindowCompat.setDecorFitsSystemWindows(window, true)
        window.decorView.setBackgroundColor(Color.parseColor("#0A0A0F"))
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            window.decorView.defaultFocusHighlightEnabled = false
        }

        val initRes = OpenPlayCore.ensureInitialized(applicationContext)
        if (initRes != "OK") {
            Log.e(TAG, "Core initialization returned: $initRes")
        } else {
            syncAndroidStorageRootsToCore()
        }

        WebView.setWebContentsDebuggingEnabled(BuildConfig.DEBUG)

        webView = WebView(this).apply {
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
            setBackgroundColor(Color.parseColor("#0A0A0F"))
            isFocusable = true
            isFocusableInTouchMode = true
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                defaultFocusHighlightEnabled = false
            }
        }
        setContentView(webView)

        configureWebView(webView)
        installBackHandler()

        removeCoreEventListener = OpenPlayCore.addEventListener { eventJson ->
            dispatchCoreEventToJs(eventJson)
        }

        scope.launch {
            val targetUrl = resolveInitialUrl()
            Log.i(TAG, "Loading OpenPlay UI from: $targetUrl")
            webView.loadUrl(targetUrl)
        }

        handleOAuthRedirectIntent(intent)
        handleConsoleLaunchIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleOAuthRedirectIntent(intent)
        handleConsoleLaunchIntent(intent)
    }

    override fun onResume() {
        super.onResume()
        if (::webView.isInitialized) {
            webView.onResume()
            webView.evaluateJavascript(
                "window.__openplaySetAppBackgrounded && window.__openplaySetAppBackgrounded(false);",
                null
            )
        }
        secondaryDisplayController?.onActivityResume()
        // Notify WebView so permission indicators (Usage Access, All Files, Overlay, Accessibility) refresh immediately on return from Android Settings
        val allFilesOk = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            true
        }
        dispatchCoreEventToJs(
            JSONObject().apply {
                put("event", "android-activity-resumed")
                put("payload", JSONObject().apply {
                    put("hasUsageAccess", AndroidUsageTracker.hasUsageAccess(applicationContext))
                    put("hasAllFilesAccess", allFilesOk)
                    put("hasOverlayPermission", OverlayConfig.hasOverlayPermission(applicationContext))
                    put("isAccessibilityEnabled", OverlayConfig.isAccessibilityServiceEnabled(applicationContext))
                    put("hasWriteSettings", OverlayConfig.hasWriteSettingsPermission(applicationContext))
                    put("isDocked", foregroundDockManager?.isDockedToExternalDisplay() == true)
                })
            }.toString()
        )
        // Re-check Android Steam runner libraries (e.g. DroidDeck) in case games were installed/uninstalled
        syncAndroidStorageRootsToCore()
        val session = activeSession ?: loadPersistedSession() ?: return
        val nowMs = System.currentTimeMillis()
        // Ignore transient resume < 1.5s while the target app is still starting
        if (nowMs - session.startedAtMs < 1500L) return
        activeSession = null
        clearPersistedSession()

        scope.launch(Dispatchers.IO) {
            val elapsedSec = AndroidUsageTracker.measureForegroundSeconds(
                applicationContext,
                session.packageName,
                session.startedAtMs,
                nowMs
            )
            Log.i(TAG, "Android game session ended: game=${session.gameId} pkg=${session.packageName} elapsed=${elapsedSec}s")
            val sdf = java.text.SimpleDateFormat("yyyy-MM-dd HH:mm", java.util.Locale.US)
            val endStr = sdf.format(java.util.Date(nowMs))
            val req = JSONObject().apply {
                put("id", JSONObject.NULL)
                put("method", "record_android_playtime_session")
                put("params", JSONObject().apply {
                    put("gameId", session.gameId)
                    put("elapsedSeconds", elapsedSec)
                    put("lastPlayed", endStr)
                    put("launchOnly", false)
                })
            }.toString()
            OpenPlayCore.invokeSync(req)
        }
    }

    private fun startActiveSession(gameId: String, packageName: String) {
        val nowMs = System.currentTimeMillis()
        val session = ActiveGameSession(gameId, packageName, nowMs)
        activeSession = session
        try {
            val f = File(applicationContext.filesDir, "active_session.json")
            f.writeText(
                JSONObject().apply {
                    put("gameId", gameId)
                    put("packageName", packageName)
                    put("startedAtMs", nowMs)
                }.toString()
            )
        } catch (_: Throwable) {}

        // Persist last_played immediately to SQLite so even if Android LMK evicts OpenPlay during
        // heavy Switch/PC emulation, the game's Last Played timestamp is already saved!
        scope.launch(Dispatchers.IO) {
            try {
                val sdf = java.text.SimpleDateFormat("yyyy-MM-dd HH:mm", java.util.Locale.US)
                val nowStr = sdf.format(java.util.Date(nowMs))
                val req = JSONObject().apply {
                    put("id", JSONObject.NULL)
                    put("method", "record_android_playtime_session")
                    put("params", JSONObject().apply {
                        put("gameId", gameId)
                        put("elapsedSeconds", 0)
                        put("lastPlayed", nowStr)
                        put("launchOnly", true)
                    })
                }.toString()
                OpenPlayCore.invokeSync(req)
            } catch (t: Throwable) {
                Log.w(TAG, "Failed recording initial last_played on launch", t)
            }
        }
    }

    private fun loadPersistedSession(): ActiveGameSession? {
        return try {
            val f = File(applicationContext.filesDir, "active_session.json")
            if (!f.isFile) return null
            val obj = JSONObject(f.readText())
            val gid = obj.optString("gameId", "").trim()
            val pkg = obj.optString("packageName", "").trim()
            val started = obj.optLong("startedAtMs", 0L)
            if (gid.isEmpty() || pkg.isEmpty() || started <= 0L) return null
            // Discard stale sessions older than 24h
            if (System.currentTimeMillis() - started > 24L * 60L * 60L * 1000L) {
                clearPersistedSession()
                return null
            }
            ActiveGameSession(gid, pkg, started)
        } catch (_: Throwable) {
            null
        }
    }

    private fun clearPersistedSession() {
        try {
            File(applicationContext.filesDir, "active_session.json").delete()
        } catch (_: Throwable) {}
    }

    private fun handleOAuthRedirectIntent(intent: Intent?) {
        val uri = intent?.data ?: return
        val scheme = uri.scheme ?: return
        if (!scheme.startsWith("com.googleusercontent.apps.")) return

        val error = uri.getQueryParameter("error")
        if (!error.isNullOrBlank()) {
            Log.w(TAG, "Google OAuth cancelled/failed: $error")
            val payload = JSONObject().apply {
                put("event", "gdrive-auth-error")
                put("payload", JSONObject().apply { put("error", error) })
            }.toString()
            dispatchCoreEventToJs(payload)
            return
        }

        val code = uri.getQueryParameter("code") ?: return
        val state = uri.getQueryParameter("state") ?: ""
        Log.i(TAG, "Captured Google OAuth redirect code; completing token exchange...")

        scope.launch(Dispatchers.IO) {
            val req = JSONObject().apply {
                put("id", JSONObject.NULL)
                put("method", "gdrive_complete_android_oauth")
                put("params", JSONObject().apply {
                    put("code", code)
                    put("state", state)
                })
            }.toString()
            val resp = OpenPlayCore.invokeSync(req)
            try {
                val parsed = JSONObject(resp)
                val errStr = parsed.optString("error", "")
                if (errStr.isNotBlank()) {
                    Log.e(TAG, "Google OAuth completion failed: $errStr")
                    val payload = JSONObject().apply {
                        put("event", "gdrive-auth-error")
                        put("payload", JSONObject().apply { put("error", errStr) })
                    }.toString()
                    dispatchCoreEventToJs(payload)
                }
            } catch (t: Throwable) {
                Log.w(TAG, "Failed parsing OAuth completion response", t)
            }
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun configureWebView(wv: WebView) {
        val settings = wv.settings
        settings.javaScriptEnabled = true
        settings.domStorageEnabled = true
        settings.databaseEnabled = true
        settings.mediaPlaybackRequiresUserGesture = false
        settings.allowFileAccess = false
        settings.allowContentAccess = true
        settings.useWideViewPort = true
        settings.loadWithOverviewMode = true
        settings.setSupportZoom(false)
        settings.mixedContentMode = if (BuildConfig.DEBUG) {
            WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
        } else {
            WebSettings.MIXED_CONTENT_NEVER_ALLOW
        }

        val assetLoader = WebViewAssetLoader.Builder()
            .setDomain(ASSET_HOST)
            .addPathHandler("/") { relPath ->
                serveBundledAsset(relPath)
            }
            .build()

        wv.addJavascriptInterface(AndroidBridge(), "__OPENPLAY_ANDROID__")

        if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
            WebViewCompat.addDocumentStartJavaScript(
                wv,
                PRELOAD_BRIDGE_JS,
                setOf("*")
            )
        }

        wv.webChromeClient = object : WebChromeClient() {
            private val transparentPoster: Bitmap by lazy {
                Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888)
            }

            // Eliminates Android WebView's grey placeholder + black Play icon while animated covers buffer
            override fun getDefaultVideoPoster(): Bitmap = transparentPoster

            override fun onConsoleMessage(consoleMessage: android.webkit.ConsoleMessage): Boolean {
                Log.i(
                    TAG,
                    "[WebView ${consoleMessage.messageLevel()}] ${consoleMessage.message()} (${consoleMessage.sourceId()}:${consoleMessage.lineNumber()})"
                )
                return super.onConsoleMessage(consoleMessage)
            }
        }
        wv.webViewClient = object : WebViewClient() {
            override fun onReceivedError(
                view: WebView,
                request: WebResourceRequest,
                error: android.webkit.WebResourceError
            ) {
                Log.e(TAG, "WebView resource error for ${request.url}: ${error.errorCode} ${error.description}")
                super.onReceivedError(view, request, error)
            }
            override fun shouldInterceptRequest(
                view: WebView,
                request: WebResourceRequest
            ): WebResourceResponse? {
                val uri = request.url
                if (uri.host == ASSET_HOST) {
                    val path = uri.path ?: ""
                    if (path.startsWith(LOCAL_FILE_PREFIX)) {
                        return serveLocalFile(uri)
                    }
                    return assetLoader.shouldInterceptRequest(uri)
                }
                // Local flash cache for SteamGridDB animated .webm covers (instant revisit load)
                val host = uri.host ?: ""
                val pathLower = (uri.path ?: "").lowercase()
                if (host == "cdn2.steamgriddb.com" && pathLower.endsWith(".webm")) {
                    serveCachedSteamGridDbMedia(uri.toString(), request.requestHeaders)?.let { return it }
                }
                // Unified Top + Bottom Screen flash cache for heroes & logos (animated .webp / .png / .jpg)
                val isSharedHeroOrLogo =
                    (host == "cdn2.steamgriddb.com" && (pathLower.startsWith("/hero/") || pathLower.startsWith("/logo/"))) ||
                        (host == "shared.akamai.steamstatic.com" && (pathLower.endsWith("library_hero.jpg") || pathLower.endsWith("logo.png")))
                if (isSharedHeroOrLogo) {
                    serveSharedHeroOrLogoImage(uri.toString())?.let { return it }
                }
                return super.shouldInterceptRequest(view, request)
            }

            override fun onPageFinished(view: WebView, url: String) {
                super.onPageFinished(view, url)
                if (!WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
                    view.evaluateJavascript(PRELOAD_BRIDGE_JS, null)
                }
            }
        }
    }

    private fun serveSharedHeroOrLogoImage(urlStr: String): WebResourceResponse? {
        return try {
            var resolvedUrl = urlStr
            var bytes = SecondaryDisplayController.fetchOrReadSharedCache(applicationContext, resolvedUrl)
            // Fallback for SteamGridDB APNG hashes when requested as `.webp`
            if (bytes == null && resolvedUrl.contains("steamgriddb.com", ignoreCase = true) && resolvedUrl.endsWith(".webp", ignoreCase = true)) {
                val pngCandidate = resolvedUrl.dropLast(5) + ".png"
                bytes = SecondaryDisplayController.fetchOrReadSharedCache(applicationContext, pngCandidate)
                if (bytes != null) resolvedUrl = pngCandidate
            }
            if (bytes == null || bytes.isEmpty()) return null

            val cleanLower = resolvedUrl.substringBefore("?").substringBefore("#").lowercase()
            val mime = when {
                cleanLower.endsWith(".webp") -> "image/webp"
                cleanLower.endsWith(".png") -> "image/png"
                cleanLower.endsWith(".jpg") || cleanLower.endsWith(".jpeg") -> "image/jpeg"
                cleanLower.endsWith(".gif") -> "image/gif"
                else -> "application/octet-stream"
            }
            val headers = mapOf(
                "Access-Control-Allow-Origin" to "*",
                "Cache-Control" to "public, max-age=31536000",
                "Content-Length" to bytes.size.toString()
            )
            WebResourceResponse(mime, null, 200, "OK", headers, ByteArrayInputStream(bytes))
        } catch (_: Throwable) {
            null
        }
    }

    private val sgdbDownloadLocks = ConcurrentHashMap<String, Any>()

    private fun serveCachedSteamGridDbMedia(
        urlStr: String,
        requestHeaders: Map<String, String>?
    ): WebResourceResponse? {
        return try {
            val cacheDir = File(applicationContext.cacheDir, "sgdb_media_cache")
            if (!cacheDir.exists()) cacheDir.mkdirs()
            val digest = MessageDigest.getInstance("SHA-256").digest(urlStr.toByteArray())
            val key = digest.joinToString("") { "%02x".format(it) }.take(32)
            val cacheFile = File(cacheDir, "$key.webm")

            if (!cacheFile.isFile || cacheFile.length() == 0L) {
                val lock = sgdbDownloadLocks.computeIfAbsent(key) { Any() }
                synchronized(lock) {
                    if (!cacheFile.isFile || cacheFile.length() == 0L) {
                        val conn = (URL(urlStr).openConnection() as HttpURLConnection).apply {
                            connectTimeout = 5000
                            readTimeout = 10000
                            instanceFollowRedirects = true
                            setRequestProperty(
                                "User-Agent",
                                "Mozilla/5.0 (Linux; Android 13) AppleWebKit/537.36 Chrome/109.0.0.0 Mobile Safari/537.36"
                            )
                        }
                        try {
                            if (conn.responseCode in 200..299) {
                                val bytes = conn.inputStream.use { it.readBytes() }
                                if (bytes.isNotEmpty() && bytes.size <= 16 * 1024 * 1024) {
                                    val tmp = File(cacheDir, "$key.${Thread.currentThread().id}.${System.nanoTime()}.tmp")
                                    tmp.writeBytes(bytes)
                                    if (!tmp.renameTo(cacheFile)) {
                                        cacheFile.writeBytes(bytes)
                                        tmp.delete()
                                    }
                                }
                            }
                        } finally {
                            conn.disconnect()
                        }
                    }
                }
            }

            if (!cacheFile.isFile || cacheFile.length() == 0L) return null
            val totalLen = cacheFile.length()
            val rangeHeader = requestHeaders?.entries
                ?.firstOrNull { it.key.equals("Range", ignoreCase = true) }
                ?.value
                ?.trim()

            val headers = mutableMapOf(
                "Access-Control-Allow-Origin" to "*",
                "Accept-Ranges" to "bytes",
                "Cache-Control" to "public, max-age=31536000"
            )

            if (rangeHeader != null && rangeHeader.startsWith("bytes=")) {
                val spec = rangeHeader.removePrefix("bytes=").substringBefore(",")
                val parts = spec.split("-")
                val start = parts.getOrNull(0)?.toLongOrNull() ?: 0L
                val end = parts.getOrNull(1)?.toLongOrNull()?.coerceAtMost(totalLen - 1) ?: (totalLen - 1)
                if (start in 0..end) {
                    val sliceLen = (end - start + 1).toInt()
                    val buf = ByteArray(sliceLen)
                    FileInputStream(cacheFile).use { fis ->
                        fis.skip(start)
                        var offset = 0
                        while (offset < sliceLen) {
                            val n = fis.read(buf, offset, sliceLen - offset)
                            if (n <= 0) break
                            offset += n
                        }
                    }
                    headers["Content-Range"] = "bytes $start-$end/$totalLen"
                    headers["Content-Length"] = sliceLen.toString()
                    return WebResourceResponse(
                        "video/webm",
                        null,
                        206,
                        "Partial Content",
                        headers,
                        ByteArrayInputStream(buf)
                    )
                }
            }

            headers["Content-Length"] = totalLen.toString()
            WebResourceResponse(
                "video/webm",
                null,
                200,
                "OK",
                headers,
                FileInputStream(cacheFile)
            )
        } catch (_: Throwable) {
            null
        }
    }

    private fun serveBundledAsset(relPath: String): WebResourceResponse? {
        val clean = relPath.trimStart('/').ifEmpty { "index.html" }
        return try {
            val stream = assets.open("www/$clean")
            val ext = clean.substringAfterLast('.', "").lowercase()
            val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext)
                ?: when (ext) {
                    "html" -> "text/html"
                    "js", "mjs" -> "application/javascript"
                    "css" -> "text/css"
                    "svg" -> "image/svg+xml"
                    "webp" -> "image/webp"
                    "webm" -> "video/webm"
                    "mp4" -> "video/mp4"
                    "png" -> "image/png"
                    "jpg", "jpeg" -> "image/jpeg"
                    "json" -> "application/json"
                    "woff2" -> "font/woff2"
                    else -> "application/octet-stream"
                }
            val encoding = if (mime.startsWith("text/") || mime == "application/javascript" || mime == "application/json" || mime == "image/svg+xml") "UTF-8" else null
            WebResourceResponse(mime, encoding, stream)
        } catch (_: Throwable) {
            null
        }
    }

    private fun serveLocalFile(uri: Uri): WebResourceResponse {
        val headers = mapOf(
            "Access-Control-Allow-Origin" to "*",
            "Cache-Control" to "public, max-age=3600"
        )
        return try {
            val encodedPath = (uri.encodedPath ?: "").removePrefix(LOCAL_FILE_PREFIX)
            val decodedPath = URLDecoder.decode(encodedPath, "UTF-8")
            val normalizedPath = if (decodedPath.startsWith("/")) decodedPath else "/$decodedPath"
            val file = File(normalizedPath)
            if (!file.exists() || !file.isFile) {
                WebResourceResponse("text/plain", "UTF-8", 404, "Not Found", headers, null)
            } else {
                val ext = file.extension.lowercase()
                val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext)
                    ?: when (ext) {
                        "webp" -> "image/webp"
                        "webm" -> "video/webm"
                        "mp4" -> "video/mp4"
                        "svg" -> "image/svg+xml"
                        "png" -> "image/png"
                        "jpg", "jpeg" -> "image/jpeg"
                        "gif" -> "image/gif"
                        "css" -> "text/css"
                        "js" -> "application/javascript"
                        else -> "application/octet-stream"
                    }
                WebResourceResponse(mime, null, 200, "OK", headers, FileInputStream(file))
            }
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to serve local file $uri", t)
            WebResourceResponse("text/plain", "UTF-8", 500, "Error", headers, null)
        }
    }

    private suspend fun resolveInitialUrl(): String {
        val devUrl = BuildConfig.DEV_SERVER_URL
        if (devUrl.isNotBlank()) {
            val reachable = withContext(Dispatchers.IO) {
                try {
                    val conn = (URL(devUrl).openConnection() as HttpURLConnection).apply {
                        connectTimeout = 400
                        readTimeout = 400
                        requestMethod = "HEAD"
                    }
                    val code = conn.responseCode
                    conn.disconnect()
                    code in 200..499
                } catch (_: Throwable) {
                    false
                }
            }
            if (reachable) {
                return devUrl
            }
            Log.i(TAG, "Vite dev server at $devUrl not reachable; falling back to bundled dist/")
        }
        return "https://$ASSET_HOST/index.html"
    }

    private fun installBackHandler() {
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (::webView.isInitialized) {
                    webView.evaluateJavascript(
                        "window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true }));",
                        null
                    )
                }
            }
        })
    }

    private fun setImmersiveMode(enabled: Boolean) {
        isImmersiveFullscreen = enabled
        val controller = WindowInsetsControllerCompat(window, window.decorView)
        if (enabled) {
            WindowCompat.setDecorFitsSystemWindows(window, false)
            controller.hide(WindowInsetsCompat.Type.systemBars())
            controller.systemBarsBehavior =
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        } else {
            WindowCompat.setDecorFitsSystemWindows(window, true)
            controller.show(WindowInsetsCompat.Type.systemBars())
        }
    }

    private fun dispatchRpcResultToJs(responseJson: String) {
        val safe = responseJson
            .replace("\u2028", "\\u2028")
            .replace("\u2029", "\\u2029")
        runOnUiThread {
            if (::webView.isInitialized) {
                webView.evaluateJavascript("window.__openplayResolveRpc && window.__openplayResolveRpc($safe);", null)
            }
        }
    }

    private fun dispatchCoreEventToJs(eventJson: String) {
        val safe = eventJson
            .replace("\u2028", "\\u2028")
            .replace("\u2029", "\\u2029")
        runOnUiThread {
            if (::webView.isInitialized) {
                webView.evaluateJavascript("window.__openplayDispatchEvent && window.__openplayDispatchEvent($safe);", null)
            }
        }
    }

    inner class AndroidBridge {
        @JavascriptInterface
        fun invokeAsync(requestJson: String) {
            scope.launch(Dispatchers.IO) {
                val responseJson = try {
                    OpenPlayCore.invokeSync(requestJson)
                } catch (t: Throwable) {
                    Log.e(TAG, "JNI invoke failed", t)
                    val id = try {
                        JSONObject(requestJson).opt("id")
                    } catch (_: Throwable) {
                        JSONObject.NULL
                    }
                    JSONObject().apply {
                        put("id", id)
                        put("error", t.message ?: "Native invocation failed")
                    }.toString()
                }
                dispatchRpcResultToJs(responseJson)
            }
        }

        @JavascriptInterface
        fun setFullscreen(enabled: Boolean): Boolean {
            runOnUiThread { setImmersiveMode(enabled) }
            return enabled
        }

        @JavascriptInterface
        fun isFullscreen(): Boolean = isImmersiveFullscreen

        @JavascriptInterface
        fun getDisplaysJson(): String {
            val dm = getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
            val arr = JSONArray()
            for (d in dm.displays) {
                val mode = d.mode
                arr.put(JSONObject().apply {
                    put("id", d.displayId.toString())
                    put("label", d.name ?: "Display ${d.displayId}")
                    put("width", mode.physicalWidth)
                    put("height", mode.physicalHeight)
                    put("x", 0)
                    put("y", 0)
                    put("isPrimary", d.displayId == Display.DEFAULT_DISPLAY)
                })
            }
            return arr.toString()
        }

        @JavascriptInterface
        fun openExternalOAuth(url: String) {
            runOnUiThread {
                try {
                    val customTabsIntent = CustomTabsIntent.Builder()
                        .setShowTitle(true)
                        .build()
                    customTabsIntent.launchUrl(this@MainActivity, Uri.parse(url))
                } catch (t: Throwable) {
                    Log.w(TAG, "CustomTabs failed, falling back to browser Intent", t)
                    try {
                        val fallback = Intent(Intent.ACTION_VIEW, Uri.parse(url))
                        startActivity(fallback)
                    } catch (e: Throwable) {
                        Log.e(TAG, "Failed to open external browser for OAuth", e)
                    }
                }
            }
        }

        @JavascriptInterface
        fun closeApp() {
            runOnUiThread { moveTaskToBack(true) }
        }

        @JavascriptInterface
        fun listInstalledAppsJson(includeNonGames: Boolean): String {
            return AndroidAppScanner.listInstalledAppsJson(applicationContext, includeNonGames)
        }

        @JavascriptInterface
        fun listInstalledEmulatorsJson(): String {
            return AndroidAppScanner.listInstalledEmulatorsJson(applicationContext)
        }

        @JavascriptInterface
        fun listInstalledSteamRunnersJson(): String {
            return AndroidAppScanner.listInstalledSteamRunnersJson(applicationContext)
        }

        @JavascriptInterface
        fun launchNativeApp(gameId: String, packageName: String): String {
            val res = AndroidLauncher.launchNativePackage(applicationContext, packageName)
            return res.fold(
                onSuccess = { launchedPkg ->
                    startActiveSession(gameId, launchedPkg)
                    JSONObject().apply {
                        put("ok", true)
                        put("packageName", launchedPkg)
                    }.toString()
                },
                onFailure = { err ->
                    JSONObject().apply {
                        put("ok", false)
                        put("error", err.message ?: "Failed to launch Android app")
                    }.toString()
                }
            )
        }

        @JavascriptInterface
        fun launchEmulatorRom(gameId: String, emulatorPackage: String, romPath: String, coreName: String): String {
            val res = AndroidLauncher.launchEmulatorRom(
                applicationContext,
                emulatorPackage,
                romPath,
                coreName.takeIf { it.isNotBlank() }
            )
            return res.fold(
                onSuccess = { launchedPkg ->
                    startActiveSession(gameId, launchedPkg)
                    JSONObject().apply {
                        put("ok", true)
                        put("packageName", launchedPkg)
                    }.toString()
                },
                onFailure = { err ->
                    JSONObject().apply {
                        put("ok", false)
                        put("error", err.message ?: "Failed to launch emulator ROM")
                    }.toString()
                }
            )
        }

        @JavascriptInterface
        fun launchSteamRunner(
            gameId: String,
            runnerPackage: String,
            steamAppId: String,
            gameTitle: String,
            store: String,
            launchArgs: String
        ): String {
            val res = AndroidLauncher.launchSteamViaRunner(
                applicationContext,
                runnerPackage,
                steamAppId.takeIf { it.isNotBlank() },
                gameTitle.takeIf { it.isNotBlank() },
                store.takeIf { it.isNotBlank() },
                launchArgs.takeIf { it.isNotBlank() }
            )
            return res.fold(
                onSuccess = { launchedPkg ->
                    startActiveSession(gameId, launchedPkg)
                    JSONObject().apply {
                        put("ok", true)
                        put("packageName", launchedPkg)
                    }.toString()
                },
                onFailure = { err ->
                    JSONObject().apply {
                        put("ok", false)
                        put("error", err.message ?: "Failed to launch PC runner")
                    }.toString()
                }
            )
        }

        @JavascriptInterface
        fun hasUsageAccess(): Boolean = AndroidUsageTracker.hasUsageAccess(applicationContext)

        @JavascriptInterface
        fun openUsageAccessSettings() {
            runOnUiThread { AndroidUsageTracker.openUsageAccessSettings(this@MainActivity) }
        }

        @JavascriptInterface
        fun hasAllFilesAccess(): Boolean {
            return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                Environment.isExternalStorageManager()
            } else {
                true
            }
        }

        @JavascriptInterface
        fun openAllFilesAccessSettings() {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                runOnUiThread {
                    try {
                        val intent = Intent(
                            Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                            Uri.parse("package:$packageName")
                        )
                        startActivity(intent)
                    } catch (_: Throwable) {
                        try {
                            startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
                        } catch (_: Throwable) {}
                    }
                }
            }
        }

        @JavascriptInterface
        fun listStorageVolumesJson(): String {
            val arr = JSONArray()
            val seen = mutableSetOf<String>()

            fun addRoot(name: String, path: String, kind: String) {
                val clean = path.trimEnd('/').ifEmpty { "/" }
                if (seen.add(clean)) {
                    arr.put(JSONObject().apply {
                        put("name", name)
                        put("path", clean)
                        put("kind", kind)
                    })
                }
            }

            try {
                val sm = getSystemService(Context.STORAGE_SERVICE) as? StorageManager
                if (sm != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    for (vol in sm.storageVolumes) {
                        val dir = vol.directory ?: continue
                        if (!dir.exists()) continue
                        val rawDesc = vol.getDescription(applicationContext)?.trim().orEmpty()
                        val label = when {
                            vol.isPrimary -> "Internal Storage"
                            rawDesc.isNotBlank() && !rawDesc.equals("SD card", ignoreCase = true) ->
                                "$rawDesc (${dir.name})"
                            vol.isRemovable -> "SD Card (${dir.name})"
                            else -> rawDesc.ifBlank { dir.name }
                        }
                        addRoot(label, dir.absolutePath, if (vol.isPrimary) "home" else "drive")
                    }
                }
            } catch (t: Throwable) {
                Log.w(TAG, "StorageManager volume query failed", t)
            }

            // Fallback via getExternalFilesDirs(null) which works across all Android versions
            try {
                for (extDir in applicationContext.getExternalFilesDirs(null).orEmpty()) {
                    val abs = extDir?.absolutePath ?: continue
                    val idx = abs.indexOf("/Android/")
                    val rootPath = if (idx > 0) abs.substring(0, idx) else continue
                    val rootFile = File(rootPath)
                    if (!rootFile.exists()) continue
                    val isInternal = rootPath == "/storage/emulated/0" || rootPath == Environment.getExternalStorageDirectory().absolutePath
                    val label = if (isInternal) "Internal Storage" else "SD Card (${rootFile.name})"
                    addRoot(label, rootPath, if (isInternal) "home" else "drive")
                }
            } catch (_: Throwable) {}

            // Guarantee Internal Storage is present
            val primary = Environment.getExternalStorageDirectory()
            if (primary != null && primary.exists()) {
                addRoot("Internal Storage", primary.absolutePath, "home")
            }

            return arr.toString()
        }

        @JavascriptInterface
        fun updateSecondaryDisplayJson(payloadJson: String) {
            runOnUiThread {
                try {
                    val obj = JSONObject(payloadJson)
                    val isDockedNow = foregroundDockManager?.isDockedToExternalDisplay() == true
                    val cfg = OverlayConfig.load(applicationContext)
                    val dimSecondaryForDock = isDockedNow && cfg.dockDimTopScreen
                    val state = SecondaryDisplayState(
                        title = obj.optString("title", ""),
                        backgroundUrl = obj.optString("backgroundUrl", ""),
                        logoUrl = obj.optString("logoUrl", ""),
                        coverUrl = obj.optString("coverUrl", ""),
                        isConsoleMode = obj.optBoolean("isConsoleMode", false),
                        consoleStage = obj.optString("consoleStage", "home"),
                        accentColorHex = obj.optString("accentColorHex", cfg.accentColorHex),
                        enabled = obj.optBoolean("enabled", true),
                        oledOff = dimSecondaryForDock
                    )
                    secondaryDisplayController?.updateState(state)
                } catch (t: Throwable) {
                    Log.w(TAG, "Failed updating secondary display", t)
                }
            }
        }

        @JavascriptInterface
        fun getOverlayStatusJson(): String {
            val cfg = OverlayConfig.load(applicationContext)
            val pending = pendingEnterConsoleMode
            pendingEnterConsoleMode = false
            return JSONObject().apply {
                put("hasOverlayPermission", OverlayConfig.hasOverlayPermission(applicationContext))
                put("isAccessibilityEnabled", OverlayConfig.isAccessibilityServiceEnabled(applicationContext))
                put("hasWriteSettings", OverlayConfig.hasWriteSettingsPermission(applicationContext))
                put("isDocked", foregroundDockManager?.isDockedToExternalDisplay() == true)
                put("hasSecondaryDisplay", foregroundDockManager?.hasBuiltInSecondaryDisplay() == true)
                put("pendingEnterConsoleMode", pending)
                put("config", cfg.toJson())
            }.toString()
        }

        @JavascriptInterface
        fun saveOverlayConfigJson(partialJson: String): String {
            val cur = OverlayConfig.load(applicationContext)
            val next = try {
                val obj = JSONObject(partialJson)
                OverlayConfig(
                    autoLaunchOnDock = if (obj.has("autoLaunchOnDock")) obj.optBoolean("autoLaunchOnDock", cur.autoLaunchOnDock) else cur.autoLaunchOnDock,
                    dockDimTopScreen = if (obj.has("dockDimTopScreen")) obj.optBoolean("dockDimTopScreen", cur.dockDimTopScreen) else cur.dockDimTopScreen,
                    dockOledOffBottomScreen = if (obj.has("dockOledOffBottomScreen")) obj.optBoolean("dockOledOffBottomScreen", cur.dockOledOffBottomScreen) else cur.dockOledOffBottomScreen,
                    hotkeyCombo = if (obj.has("hotkeyCombo")) obj.optString("hotkeyCombo", cur.hotkeyCombo) else cur.hotkeyCombo,
                    accentColorHex = if (obj.has("accentColorHex")) obj.optString("accentColorHex", cur.accentColorHex) else cur.accentColorHex
                )
            } catch (_: Throwable) {
                cur
            }
            OverlayConfig.save(applicationContext, next)
            return next.toJson().toString()
        }

        @JavascriptInterface
        fun openOverlayPermissionSettings() {
            runOnUiThread {
                try {
                    val intent = Intent(
                        Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                        Uri.parse("package:$packageName")
                    ).apply { addFlags(Intent.FLAG_ACTIVITY_NEW_TASK) }
                    startActivity(intent)
                } catch (_: Throwable) {
                    try {
                        startActivity(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION))
                    } catch (_: Throwable) {}
                }
            }
        }

        @JavascriptInterface
        fun openAccessibilitySettings() {
            runOnUiThread {
                try {
                    val intent = Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS).apply {
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    }
                    startActivity(intent)
                } catch (_: Throwable) {}
            }
        }

        @JavascriptInterface
        fun openWriteSettings() {
            runOnUiThread {
                try {
                    val intent = Intent(
                        Settings.ACTION_MANAGE_WRITE_SETTINGS,
                        Uri.parse("package:$packageName")
                    ).apply { addFlags(Intent.FLAG_ACTIVITY_NEW_TASK) }
                    startActivity(intent)
                } catch (_: Throwable) {
                    try {
                        startActivity(Intent(Settings.ACTION_MANAGE_WRITE_SETTINGS))
                    } catch (_: Throwable) {}
                }
            }
        }

        @JavascriptInterface
        fun toggleGlobalOverlay() {
            try {
                val intent = Intent(OverlayConfig.ACTION_TOGGLE_OVERLAY).apply {
                    setPackage(packageName)
                }
                sendBroadcast(intent)
            } catch (_: Throwable) {}
        }
    }

    private fun collectStorageRootPaths(): List<String> {
        val seen = linkedSetOf<String>()
        try {
            val sm = getSystemService(Context.STORAGE_SERVICE) as? StorageManager
            if (sm != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                for (vol in sm.storageVolumes) {
                    val dir = vol.directory ?: continue
                    if (dir.exists()) {
                        seen.add(dir.absolutePath.trimEnd('/'))
                    }
                }
            }
        } catch (_: Throwable) {}

        try {
            for (extDir in applicationContext.getExternalFilesDirs(null).orEmpty()) {
                val abs = extDir?.absolutePath ?: continue
                val idx = abs.indexOf("/Android/")
                if (idx > 0) {
                    val rootPath = abs.substring(0, idx).trimEnd('/')
                    if (File(rootPath).exists()) {
                        seen.add(rootPath)
                    }
                }
            }
        } catch (_: Throwable) {}

        val primary = Environment.getExternalStorageDirectory()
        if (primary != null && primary.exists()) {
            seen.add(primary.absolutePath.trimEnd('/'))
        }
        return seen.toList()
    }

    private fun syncAndroidStorageRootsToCore() {
        scope.launch(Dispatchers.IO) {
            try {
                val roots = collectStorageRootPaths()
                val rootsArr = JSONArray()
                for (r in roots) rootsArr.put(r)
                val req = JSONObject().apply {
                    put("id", JSONObject.NULL)
                    put("method", "set_android_storage_roots")
                    put("params", JSONObject().apply {
                        put("roots", rootsArr)
                    })
                }.toString()
                val res = OpenPlayCore.invokeSync(req)
                Log.i(TAG, "Synced Android storage roots ($roots) to core: $res")
            } catch (t: Throwable) {
                Log.w(TAG, "Failed syncing Android storage roots to core", t)
            }
        }
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val code = event.keyCode
        val scan = event.scanCode
        val isGamepad = (event.source and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD ||
            (event.source and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK
        val isGuide = code == KeyEvent.KEYCODE_BUTTON_MODE ||
            scan == 316 ||
            (isGamepad && code == KeyEvent.KEYCODE_BUTTON_16)
        if (isGuide && OverlayConfig.load(applicationContext).hotkeyCombo == "guide") {
            if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0) {
                Log.i(TAG, "MainActivity caught Guide key (code=$code, scan=$scan, dev=${event.device?.name})")
                try {
                    val intent = Intent(OverlayConfig.ACTION_TOGGLE_OVERLAY).apply {
                        setPackage(packageName)
                    }
                    sendBroadcast(intent)
                } catch (_: Throwable) {}
            }
            return true
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onPause() {
        if (::webView.isInitialized) {
            webView.evaluateJavascript(
                "window.__openplaySetAppBackgrounded && window.__openplaySetAppBackgrounded(true);",
                null
            )
            webView.onPause()
        }
        secondaryDisplayController?.onActivityPause()
        super.onPause()
    }

    override fun onStop() {
        if (::webView.isInitialized) {
            webView.evaluateJavascript(
                "window.__openplaySetAppBackgrounded && window.__openplaySetAppBackgrounded(true);",
                null
            )
            webView.onPause()
        }
        super.onStop()
    }

    override fun onDestroy() {
        try {
            unregisterReceiver(dockStateReceiver)
        } catch (_: Throwable) {}
        try {
            displayManager?.unregisterDisplayListener(foregroundDisplayListener)
        } catch (_: Throwable) {}
        foregroundDockManager?.releaseAll()
        foregroundDockManager = null
        secondaryDisplayController?.destroy()
        secondaryDisplayController = null
        removeCoreEventListener?.invoke()
        scope.cancel()
        if (::webView.isInitialized) {
            try {
                webView.evaluateJavascript(
                    "window.__openplaySetAppBackgrounded && window.__openplaySetAppBackgrounded(true);",
                    null
                )
                webView.onPause()
                webView.loadUrl("about:blank")
            } catch (_: Throwable) {}
            webView.destroy()
        }
        super.onDestroy()
    }
}

private const val PRELOAD_BRIDGE_JS = """
(function() {
  if (window.openplayAPI) return;
  let nextReqId = 1;
  const pending = new Map();
  const listeners = new Map();

  window.__openplayResolveRpc = function(msg) {
    if (!msg || msg.id === undefined || msg.id === null) return;
    const entry = pending.get(msg.id);
    if (!entry) return;
    pending.delete(msg.id);
    if (msg.error !== undefined && msg.error !== null) {
      entry.reject(new Error(String(msg.error)));
    } else {
      entry.resolve(msg.result);
    }
  };

  window.__openplayDispatchEvent = function(data) {
    if (!data || !data.event) return;
    const set = listeners.get(data.event);
    if (!set) return;
    set.forEach(function(cb) {
      try { cb({ payload: data.payload }); } catch (e) { console.error(e); }
    });
  };

  window.openplayAPI = {
    platform: "android",
    invoke: function(command, args) {
      return new Promise(function(resolve, reject) {
        const id = nextReqId++;
        pending.set(id, { resolve: resolve, reject: reject });
        try {
          window.__OPENPLAY_ANDROID__.invokeAsync(JSON.stringify({
            id: id,
            method: command,
            params: args || {}
          }));
        } catch (err) {
          pending.delete(id);
          reject(err);
        }
      });
    },
    listen: function(event, callback) {
      let set = listeners.get(event);
      if (!set) {
        set = new Set();
        listeners.set(event, set);
      }
      set.add(callback);
      return function() {
        const s = listeners.get(event);
        if (s) s.delete(callback);
      };
    },
    convertFileSrc: function(filePath) {
      if (!filePath) return "";
      if (
        filePath.startsWith("http://") ||
        filePath.startsWith("https://") ||
        filePath.startsWith("data:") ||
        filePath.startsWith("blob:") ||
        filePath.startsWith("asset:") ||
        filePath.startsWith("openplay://")
      ) {
        return filePath;
      }
      const normalized = filePath.replace(/\\/g, "/").replace(/^\/+/, "");
      return "https://appassets.androidplatform.net/local-file/" + encodeURI(normalized);
    },
    minimize: async function() {},
    restore: async function() {},
    maximize: async function() { return true; },
    close: async function() {
      try { window.__OPENPLAY_ANDROID__.closeApp(); } catch (e) {}
    },
    isMaximized: async function() { return true; },
    setFullscreen: async function(enabled) {
      try { return Boolean(window.__OPENPLAY_ANDROID__.setFullscreen(Boolean(enabled))); } catch (e) { return Boolean(enabled); }
    },
    isFullscreen: async function() {
      try { return Boolean(window.__OPENPLAY_ANDROID__.isFullscreen()); } catch (e) { return false; }
    },
    getDisplays: async function() {
      try { return JSON.parse(window.__OPENPLAY_ANDROID__.getDisplaysJson() || "[]"); } catch (e) { return []; }
    },
    getAudioOutputs: async function() { return []; },
    setAudioOutput: async function() { return false; },
    restoreAudioOutput: async function() {},
    openExternalOAuth: async function(url) {
      window.__OPENPLAY_ANDROID__.openExternalOAuth(String(url));
    },
    android: {
      listInstalledApps: async function(includeNonGames) {
        return JSON.parse(window.__OPENPLAY_ANDROID__.listInstalledAppsJson(Boolean(includeNonGames)) || "[]");
      },
      listInstalledEmulators: async function() {
        return JSON.parse(window.__OPENPLAY_ANDROID__.listInstalledEmulatorsJson() || "[]");
      },
      listInstalledSteamRunners: async function() {
        return JSON.parse(window.__OPENPLAY_ANDROID__.listInstalledSteamRunnersJson() || "[]");
      },
      launchNativeApp: async function(gameId, packageName) {
        return JSON.parse(window.__OPENPLAY_ANDROID__.launchNativeApp(String(gameId || ""), String(packageName || "")) || "{}");
      },
      launchEmulatorRom: async function(gameId, emulatorPackage, romPath, coreName) {
        return JSON.parse(window.__OPENPLAY_ANDROID__.launchEmulatorRom(String(gameId || ""), String(emulatorPackage || ""), String(romPath || ""), String(coreName || "")) || "{}");
      },
      launchSteamRunner: async function(gameId, runnerPackage, steamAppId, gameTitle, store, launchArgs) {
        return JSON.parse(window.__OPENPLAY_ANDROID__.launchSteamRunner(String(gameId || ""), String(runnerPackage || ""), String(steamAppId || ""), String(gameTitle || ""), String(store || ""), String(launchArgs || "")) || "{}");
      },
      hasUsageAccess: async function() {
        return Boolean(window.__OPENPLAY_ANDROID__.hasUsageAccess());
      },
      openUsageAccessSettings: async function() {
        window.__OPENPLAY_ANDROID__.openUsageAccessSettings();
      },
      hasAllFilesAccess: async function() {
        return Boolean(window.__OPENPLAY_ANDROID__.hasAllFilesAccess());
      },
      openAllFilesAccessSettings: async function() {
        window.__OPENPLAY_ANDROID__.openAllFilesAccessSettings();
      },
      listStorageVolumes: async function() {
        return JSON.parse(window.__OPENPLAY_ANDROID__.listStorageVolumesJson() || "[]");
      },
      updateSecondaryDisplay: async function(payload) {
        window.__OPENPLAY_ANDROID__.updateSecondaryDisplayJson(JSON.stringify(payload || {}));
      },
      getOverlayStatus: async function() {
        return JSON.parse(window.__OPENPLAY_ANDROID__.getOverlayStatusJson() || "{}");
      },
      saveOverlayConfig: async function(partial) {
        return JSON.parse(window.__OPENPLAY_ANDROID__.saveOverlayConfigJson(JSON.stringify(partial || {})) || "{}");
      },
      openOverlayPermissionSettings: async function() {
        window.__OPENPLAY_ANDROID__.openOverlayPermissionSettings();
      },
      openAccessibilitySettings: async function() {
        window.__OPENPLAY_ANDROID__.openAccessibilitySettings();
      },
      openWriteSettings: async function() {
        window.__OPENPLAY_ANDROID__.openWriteSettings();
      },
      toggleGlobalOverlay: async function() {
        window.__OPENPLAY_ANDROID__.toggleGlobalOverlay();
      }
    }
  };
})();
"""
