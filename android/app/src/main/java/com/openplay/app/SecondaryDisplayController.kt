package com.openplay.app

import android.animation.AnimatorSet
import android.animation.ObjectAnimator
import android.animation.ValueAnimator
import android.app.Presentation
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ImageDecoder
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.Shader
import android.graphics.Typeface
import android.graphics.drawable.Animatable
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.hardware.display.DisplayManager
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.util.LruCache
import android.view.Display
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.animation.AccelerateDecelerateInterpolator
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.nio.ByteBuffer
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap

data class SecondaryDisplayState(
    val title: String = "",
    val backgroundUrl: String = "",
    val logoUrl: String = "",
    val coverUrl: String = "",
    val isConsoleMode: Boolean = false,
    val consoleStage: String = "home", // "splash" | "profile" | "home" | "details" | "desktop"
    val accentColorHex: String = "#8B5CF6",
    val enabled: Boolean = true,
    val oledOff: Boolean = false
)

/**
 * Lightweight native Presentation controller for dual-screen handhelds (AYN Thor Screen-2).
 * Renders a vibrant, vignette-framed game background (including animated WebP/GIF & WebM frame fallback),
 * OpenPlay accent-matched ambient frame & Console Mode diagonal stripes, a sleek OpenPlay branding
 * screen during Console boot/login, and a slowly drifting + gently tilting title clear logo.
 */
class SecondaryDisplayController(private val activityContext: Context) {

    companion object {
        private const val TAG = "OpenPlaySecondaryDisp"
        private const val SHOWCASE_BRIGHTNESS = 0.62f
        private const val BG_TARGET_ALPHA = 0.94f

        private val sharedDownloadLocks = ConcurrentHashMap<String, Any>()

        fun sharedCacheFileFor(context: Context, url: String): File {
            val dir = File(context.applicationContext.cacheDir, "secondary_art")
            if (!dir.exists()) dir.mkdirs()
            val digest = MessageDigest.getInstance("SHA-256").digest(url.toByteArray())
            val hex = digest.joinToString("") { "%02x".format(it) }.take(32)
            return File(dir, hex)
        }

        /**
         * Shared flash-backed artwork cache used by BOTH Top Screen WebView and Bottom Screen Presentation.
         * Downloads each URL at most once (synchronized per URL) so both screens stay in instant sync.
         */
        fun fetchOrReadSharedCache(context: Context, startUrl: String): ByteArray? {
            val cacheFile = try { sharedCacheFileFor(context, startUrl) } catch (_: Throwable) { null }
            if (cacheFile != null && cacheFile.isFile && cacheFile.length() > 0L) {
                try {
                    return cacheFile.readBytes()
                } catch (_: Throwable) {}
            }

            val lockKey = cacheFile?.name ?: startUrl
            val lock = sharedDownloadLocks.computeIfAbsent(lockKey) { Any() }
            synchronized(lock) {
                if (cacheFile != null && cacheFile.isFile && cacheFile.length() > 0L) {
                    try {
                        return cacheFile.readBytes()
                    } catch (_: Throwable) {}
                }

                var current = startUrl
                repeat(6) {
                    val conn = (URL(current).openConnection() as HttpURLConnection).apply {
                        connectTimeout = 5000
                        readTimeout = 8000
                        instanceFollowRedirects = false
                        setRequestProperty(
                            "User-Agent",
                            "Mozilla/5.0 (Linux; Android 13) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/109.0.0.0 Mobile Safari/537.36"
                        )
                        setRequestProperty("Accept", "image/avif,image/webp,image/png,image/jpeg,image/*,*/*;q=0.8")
                    }
                    try {
                        val code = conn.responseCode
                        if (code in 200..299) {
                            val bytes = conn.inputStream.use { it.readBytes() }
                            if (bytes.isNotEmpty() && bytes.size <= 24 * 1024 * 1024 && cacheFile != null) {
                                try {
                                    val tmp = File(cacheFile.parentFile, "${cacheFile.name}.${Thread.currentThread().id}.${System.nanoTime()}.tmp")
                                    tmp.writeBytes(bytes)
                                    if (!tmp.renameTo(cacheFile)) {
                                        cacheFile.writeBytes(bytes)
                                        tmp.delete()
                                    }
                                } catch (_: Throwable) {}
                            }
                            return bytes
                        }
                        if (code == 301 || code == 302 || code == 303 || code == 307 || code == 308) {
                            val location = conn.getHeaderField("Location")?.trim()
                            if (location.isNullOrEmpty()) return null
                            current = URL(URL(current), location).toString()
                        } else {
                            Log.w(TAG, "Artwork HTTP $code for $current")
                            return null
                        }
                    } finally {
                        conn.disconnect()
                    }
                }
                Log.w(TAG, "Artwork redirect limit exceeded for $startUrl")
                return null
            }
        }
    }

    private val displayManager =
        activityContext.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private var presentation: CompanionPresentation? = null
    private var currentState: SecondaryDisplayState = SecondaryDisplayState()
    private var isActivityForeground: Boolean = false
    private var loadJob: Job? = null

    // Lightweight artwork cache (~24 MB cap) so rapid D-pad scrolling stays instant
    private val drawableCache = object : LruCache<String, Drawable>(24 * 1024) {
        override fun sizeOf(key: String, value: Drawable): Int {
            return when (value) {
                is BitmapDrawable -> ((value.bitmap?.byteCount ?: 4096) / 1024).coerceAtLeast(1)
                else -> 1536 // AnimatedImageDrawable estimate (~1.5 MB)
            }
        }
    }

    private val displayListener = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(displayId: Int) = syncPresentation()
        override fun onDisplayRemoved(displayId: Int) = syncPresentation()
        override fun onDisplayChanged(displayId: Int) = Unit
    }

    init {
        displayManager.registerDisplayListener(displayListener, null)
    }

    fun onActivityResume() {
        isActivityForeground = true
        syncPresentation()
    }

    fun onActivityPause() {
        isActivityForeground = false
        // Always release Screen-2 when OpenPlay leaves foreground (e.g. launching melonDS / Azahar / Cemu)
        dismissPresentation()
    }

    fun updateState(next: SecondaryDisplayState) {
        currentState = next
        syncPresentation()
    }

    fun destroy() {
        try {
            displayManager.unregisterDisplayListener(displayListener)
        } catch (_: Throwable) {}
        dismissPresentation()
        scope.cancel()
        drawableCache.evictAll()
    }

    private fun findBuiltInSecondaryDisplay(): Display? {
        // Strictly match internal handheld bottom screen (e.g. AYN Thor "Screen-2") so an
        // external HDMI/DisplayPort TV can NEVER be misidentified as the secondary showcase screen.
        return displayManager.displays.firstOrNull { d ->
            DockedDisplayManager.isInternalSecondaryDisplay(d)
        }
    }

    private fun syncPresentation() {
        if (!isActivityForeground) {
            dismissPresentation()
            return
        }
        if (!currentState.enabled) {
            dismissPresentation()
            return
        }

        val targetDisplay = findBuiltInSecondaryDisplay()
        if (targetDisplay == null) {
            dismissPresentation()
            return
        }

        val existing = presentation
        if (existing == null || !existing.isShowing || existing.display.displayId != targetDisplay.displayId) {
            dismissPresentation()
            try {
                val p = CompanionPresentation(activityContext, targetDisplay)
                p.show()
                presentation = p
            } catch (t: Throwable) {
                Log.w(TAG, "Failed showing Presentation on display ${targetDisplay.displayId}", t)
                return
            }
        }

        val p = presentation ?: return
        val accentInt = try {
            Color.parseColor(currentState.accentColorHex.ifBlank { "#8B5CF6" })
        } catch (_: Throwable) {
            Color.parseColor("#8B5CF6")
        }
        val isBootOrProfile = currentState.isConsoleMode &&
            (currentState.consoleStage == "splash" || currentState.consoleStage == "profile")
        p.applyMode(
            isConsoleMode = currentState.isConsoleMode,
            dimmed = currentState.oledOff,
            accentColor = accentInt,
            bootOrProfileStage = if (isBootOrProfile) currentState.consoleStage else null
        )

        if (isBootOrProfile) {
            loadJob?.cancel()
            return
        }

        val bgPrimary = currentState.backgroundUrl.trim()
        val bgFallback = currentState.coverUrl.trim()
        val logoTarget = currentState.logoUrl.trim()
        val titleText = currentState.title

        p.setFallbackTitle(titleText, showNow = logoTarget.isBlank())

        loadJob?.cancel()
        loadJob = scope.launch {
            var bgDrawable = if (bgPrimary.isNotBlank()) loadDrawable(bgPrimary, maxWidth = 1080) else null
            if (bgDrawable == null && bgFallback.isNotBlank() && bgFallback != bgPrimary) {
                bgDrawable = loadDrawable(bgFallback, maxWidth = 1080)
            }
            val logoDrawable = if (logoTarget.isNotBlank()) loadDrawable(logoTarget, maxWidth = 800) else null
            if (presentation === p && p.isShowing) {
                p.applyArtwork(bgDrawable, logoDrawable, titleText)
            }
        }
    }

    private fun dismissPresentation() {
        loadJob?.cancel()
        loadJob = null
        try {
            presentation?.stopAnimations()
            presentation?.dismiss()
        } catch (_: Throwable) {}
        presentation = null
    }

    private fun fetchUrlBytesFollowingRedirects(startUrl: String): ByteArray? {
        return fetchOrReadSharedCache(activityContext, startUrl)
    }

    private fun decodeBytesToDrawable(bytes: ByteArray, maxWidth: Int): Drawable? {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            try {
                val source = ImageDecoder.createSource(ByteBuffer.wrap(bytes))
                val drawable = ImageDecoder.decodeDrawable(source) { decoder, info, _ ->
                    decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                    val w = info.size.width
                    val h = info.size.height
                    if (w > maxWidth && maxWidth > 0 && h > 0) {
                        val targetH = ((h.toLong() * maxWidth) / w).toInt().coerceAtLeast(1)
                        decoder.setTargetSize(maxWidth, targetH)
                    }
                }
                if (drawable is AnimatedImageDrawable) {
                    drawable.repeatCount = AnimatedImageDrawable.REPEAT_INFINITE
                }
                return drawable
            } catch (t: Throwable) {
                Log.d(TAG, "ImageDecoder fallback to BitmapFactory: ${t.message}")
            }
        }

        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        var sample = 1
        while (bounds.outWidth > maxWidth * 2 && sample < 8) {
            sample *= 2
        }
        val opts = BitmapFactory.Options().apply {
            inSampleSize = sample
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        val bmp = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts) ?: return null
        return BitmapDrawable(activityContext.resources, bmp)
    }

    /**
     * Converts SteamGridDB `.webm` video thumbnail URLs back to their original animated WebP/PNG
     * assets (which preserve full alpha transparency & smooth animation via AnimatedImageDrawable).
     */
    private fun steamGridDbAnimatedCandidates(url: String): List<String> {
        if (!url.contains("steamgriddb.com", ignoreCase = true)) return emptyList()
        val clean = url.substringBefore("?").substringBefore("#")
        val file = clean.substringAfterLast("/")
        val dotIdx = file.lastIndexOf(".")
        if (dotIdx <= 0) return emptyList()
        val hash = file.substring(0, dotIdx)
        val ext = file.substring(dotIdx + 1).lowercase()
        if (ext != "webm" && ext != "mp4") return emptyList()

        return when {
            clean.contains("/hero_thumb/") || clean.contains("/hero/") -> listOf(
                "https://cdn2.steamgriddb.com/hero/$hash.webp",
                "https://cdn2.steamgriddb.com/hero/$hash.png"
            )
            clean.contains("/logo_thumb/") || clean.contains("/logo/") -> listOf(
                "https://cdn2.steamgriddb.com/logo/$hash.webp",
                "https://cdn2.steamgriddb.com/logo/$hash.png"
            )
            clean.contains("/thumb/") || clean.contains("/grid/") -> listOf(
                "https://cdn2.steamgriddb.com/grid/$hash.webp",
                "https://cdn2.steamgriddb.com/grid/$hash.png"
            )
            else -> emptyList()
        }
    }

    private fun extractVideoFrameDrawable(videoSource: String, maxWidth: Int): Drawable? {
        val retriever = MediaMetadataRetriever()
        return try {
            val localPrefix = "https://appassets.androidplatform.net/local-file/"
            if (videoSource.startsWith(localPrefix) || videoSource.startsWith("file://") || videoSource.startsWith("/")) {
                val rawPath = videoSource
                    .substringBefore("?")
                    .substringBefore("#")
                    .removePrefix(localPrefix)
                    .removePrefix("file://")
                val decodedPath = try { Uri.decode(rawPath) } catch (_: Throwable) { rawPath }
                val path = if (decodedPath.startsWith("/")) decodedPath else "/$decodedPath"
                if (!File(path).exists()) return null
                retriever.setDataSource(path)
            } else {
                retriever.setDataSource(
                    videoSource,
                    mapOf("User-Agent" to "Mozilla/5.0 (Linux; Android 13) AppleWebKit/537.36 Chrome/109.0.0.0 Mobile Safari/537.36")
                )
            }
            val frame = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
                retriever.getScaledFrameAtTime(
                    0L,
                    MediaMetadataRetriever.OPTION_CLOSEST_SYNC,
                    maxWidth,
                    maxWidth
                )
            } else {
                retriever.getFrameAtTime(0L, MediaMetadataRetriever.OPTION_CLOSEST_SYNC)
            }
            frame?.let { BitmapDrawable(activityContext.resources, it) }
        } catch (t: Throwable) {
            Log.w(TAG, "Video frame extraction failed for $videoSource: ${t.message}")
            null
        } finally {
            try { retriever.release() } catch (_: Throwable) {}
        }
    }

    private fun readLocalBytes(clean: String): ByteArray? {
        val localPrefix = "https://appassets.androidplatform.net/local-file/"
        val rawPath = clean
            .substringBefore("?")
            .substringBefore("#")
            .removePrefix(localPrefix)
            .removePrefix("file://")
        val decodedPath = try {
            Uri.decode(rawPath)
        } catch (_: Throwable) {
            rawPath
        }
        val path = if (decodedPath.startsWith("/")) decodedPath else "/$decodedPath"
        val f = File(path)
        return if (f.exists() && f.isFile) {
            f.readBytes()
        } else {
            Log.w(TAG, "Local artwork not found: $path")
            null
        }
    }

    private suspend fun loadDrawable(source: String, maxWidth: Int): Drawable? {
        val clean = source.trim()
        if (clean.isEmpty()) return null

        val cacheKey = "$maxWidth|$clean"
        drawableCache.get(cacheKey)?.let { cached ->
            if (cached !is BitmapDrawable || (cached.bitmap != null && !cached.bitmap.isRecycled)) {
                return cached
            }
        }

        val lowerPath = clean.substringBefore("?").substringBefore("#").lowercase()
        val isVideo = lowerPath.endsWith(".webm") || lowerPath.endsWith(".mp4") || lowerPath.endsWith(".m4v")

        val decoded: Drawable? = withContext(Dispatchers.IO) {
            try {
                if (isVideo) {
                    // 1. For SteamGridDB `.webm`, try the original animated `.webp`/`.png` first
                    // (preserves transparency on animated logos AND animates natively via AnimatedImageDrawable!)
                    for (cand in steamGridDbAnimatedCandidates(clean)) {
                        val bytes = fetchUrlBytesFollowingRedirects(cand)
                        if (bytes != null && bytes.isNotEmpty()) {
                            val d = decodeBytesToDrawable(bytes, maxWidth)
                            if (d != null) return@withContext d
                        }
                    }
                    // 2. Generic `.webm`/`.mp4` fallback: extract crisp frame 0 via MediaMetadataRetriever
                    return@withContext extractVideoFrameDrawable(clean, maxWidth)
                }

                val localPrefix = "https://appassets.androidplatform.net/local-file/"
                val bytes: ByteArray? = when {
                    clean.startsWith(localPrefix) || clean.startsWith("file://") || clean.startsWith("/") -> {
                        readLocalBytes(clean)
                    }
                    clean.startsWith("http://") || clean.startsWith("https://") -> {
                        fetchUrlBytesFollowingRedirects(clean)
                    }
                    else -> {
                        readLocalBytes(clean)
                    }
                }

                if (bytes == null || bytes.isEmpty()) return@withContext null
                val d = decodeBytesToDrawable(bytes, maxWidth)
                if (d == null) {
                    Log.w(TAG, "Failed to decode artwork bytes (${bytes.size}B) for $clean")
                }
                d
            } catch (t: Throwable) {
                Log.w(TAG, "Artwork load failed for $clean: ${t.message}")
                null
            }
        }

        if (decoded != null) {
            drawableCache.put(cacheKey, decoded)
        }
        return decoded
    }

    private class CompanionPresentation(
        outerContext: Context,
        display: Display
    ) : Presentation(outerContext, display) {

        private lateinit var rootFrame: FrameLayout
        private lateinit var contentContainer: FrameLayout
        private lateinit var gameLayer: FrameLayout
        private lateinit var bgImageView: ImageView
        private lateinit var vignetteView: VignetteScrimView
        private lateinit var stripesView: DiagonalStripesView
        private lateinit var accentFrameView: OpenPlayThemeFrameView
        private lateinit var logoContainer: FrameLayout
        private lateinit var logoImageView: ImageView
        private lateinit var titleTextView: TextView
        private lateinit var brandingLayer: FrameLayout
        private lateinit var brandingGlowView: BrandingGlowView
        private lateinit var brandingTitleView: TextView
        private lateinit var brandingSubPill: TextView
        private lateinit var oledBlackoutView: View

        private var floatAnimator: AnimatorSet? = null
        private var lastBgRef: Drawable? = null
        private var lastLogoRef: Drawable? = null

        override fun onCreate(savedInstanceState: Bundle?) {
            super.onCreate(savedInstanceState)

            window?.apply {
                addFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE)
                addFlags(WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE)
                addFlags(WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN)
                setBackgroundDrawableResource(android.R.color.black)
                attributes = attributes.apply {
                    screenBrightness = SHOWCASE_BRIGHTNESS
                }
            }

            val density = context.resources.displayMetrics.density
            val dp = { v: Int -> (v * density).toInt() }

            rootFrame = FrameLayout(context).apply {
                setBackgroundColor(Color.parseColor("#06080F"))
                layoutParams = ViewGroup.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            }

            contentContainer = FrameLayout(context).apply {
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            }

            gameLayer = FrameLayout(context).apply {
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            }

            bgImageView = ImageView(context).apply {
                scaleType = ImageView.ScaleType.CENTER_CROP
                alpha = BG_TARGET_ALPHA
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            }

            vignetteView = VignetteScrimView(context).apply {
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            }

            stripesView = DiagonalStripesView(context).apply {
                alpha = 0f
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            }

            accentFrameView = OpenPlayThemeFrameView(context).apply {
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            }

            logoContainer = FrameLayout(context).apply {
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            }

            val logoPadH = dp(64)
            val logoPadV = dp(56)

            logoImageView = ImageView(context).apply {
                scaleType = ImageView.ScaleType.FIT_CENTER
                setPadding(logoPadH, logoPadV, logoPadH, logoPadV)
                alpha = 0.96f
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    Gravity.CENTER
                )
            }

            titleTextView = TextView(context).apply {
                setTextColor(Color.argb(245, 248, 250, 252))
                textSize = 30f
                typeface = Typeface.create("sans-serif-black", Typeface.BOLD)
                letterSpacing = 0.08f
                gravity = Gravity.CENTER
                maxLines = 3
                setPadding(logoPadH, logoPadV, logoPadH, logoPadV)
                setShadowLayer(22f, 0f, 6f, Color.argb(235, 0, 0, 0))
                visibility = View.GONE
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                    Gravity.CENTER
                )
            }

            // Dedicated OpenPlay branding screen shown during Console Mode boot & profile login
            brandingLayer = FrameLayout(context).apply {
                setBackgroundColor(Color.parseColor("#06080F"))
                visibility = View.GONE
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            }
            brandingGlowView = BrandingGlowView(context).apply {
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            }
            val brandCenter = LinearLayout(context).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                    Gravity.CENTER
                )
            }
            brandingTitleView = TextView(context).apply {
                text = "OPENPLAY"
                setTextColor(Color.WHITE)
                textSize = 34f
                typeface = Typeface.create("sans-serif-black", Typeface.BOLD)
                letterSpacing = 0.22f
                gravity = Gravity.CENTER
                setShadowLayer(26f, 0f, 0f, Color.argb(180, 139, 92, 246))
            }
            brandingSubPill = TextView(context).apply {
                text = "CONSOLE MODE"
                setTextColor(Color.argb(220, 226, 232, 240))
                textSize = 11f
                typeface = Typeface.DEFAULT_BOLD
                letterSpacing = 0.16f
                gravity = Gravity.CENTER
                setPadding(dp(16), dp(6), dp(16), dp(6))
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT
                ).apply {
                    topMargin = dp(14)
                }
            }
            brandCenter.addView(brandingTitleView)
            brandCenter.addView(brandingSubPill)
            brandingLayer.addView(brandingGlowView)
            brandingLayer.addView(brandCenter)

            oledBlackoutView = View(context).apply {
                setBackgroundColor(Color.BLACK)
                visibility = View.GONE
                layoutParams = FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            }

            logoContainer.addView(logoImageView)
            logoContainer.addView(titleTextView)

            gameLayer.addView(bgImageView)
            gameLayer.addView(vignetteView)
            gameLayer.addView(logoContainer)

            contentContainer.addView(gameLayer)
            contentContainer.addView(brandingLayer)
            contentContainer.addView(stripesView)
            contentContainer.addView(accentFrameView)

            rootFrame.addView(contentContainer)
            rootFrame.addView(oledBlackoutView)
            setContentView(rootFrame)

            startSlowFloatAnimation()
        }

        private fun startSlowFloatAnimation() {
            stopAnimations()
            val density = context.resources.displayMetrics.density
            val driftY = 7f * density
            val driftX = 4f * density

            val animY = ObjectAnimator.ofFloat(logoContainer, View.TRANSLATION_Y, -driftY, driftY).apply {
                duration = 6200L
                repeatCount = ValueAnimator.INFINITE
                repeatMode = ValueAnimator.REVERSE
                interpolator = AccelerateDecelerateInterpolator()
            }
            val animX = ObjectAnimator.ofFloat(logoContainer, View.TRANSLATION_X, -driftX, driftX).apply {
                duration = 8800L
                repeatCount = ValueAnimator.INFINITE
                repeatMode = ValueAnimator.REVERSE
                interpolator = AccelerateDecelerateInterpolator()
            }
            val scaleX = ObjectAnimator.ofFloat(logoContainer, View.SCALE_X, 0.985f, 1.015f).apply {
                duration = 7400L
                repeatCount = ValueAnimator.INFINITE
                repeatMode = ValueAnimator.REVERSE
                interpolator = AccelerateDecelerateInterpolator()
            }
            val scaleY = ObjectAnimator.ofFloat(logoContainer, View.SCALE_Y, 0.985f, 1.015f).apply {
                duration = 7400L
                repeatCount = ValueAnimator.INFINITE
                repeatMode = ValueAnimator.REVERSE
                interpolator = AccelerateDecelerateInterpolator()
            }
            val rot = ObjectAnimator.ofFloat(logoContainer, View.ROTATION, -1.5f, 1.5f).apply {
                duration = 9600L
                repeatCount = ValueAnimator.INFINITE
                repeatMode = ValueAnimator.REVERSE
                interpolator = AccelerateDecelerateInterpolator()
            }

            floatAnimator = AnimatorSet().apply {
                playTogether(animY, animX, scaleX, scaleY, rot)
                start()
            }
        }

        fun stopAnimations() {
            floatAnimator?.cancel()
            floatAnimator = null
            (lastBgRef as? Animatable)?.stop()
            (lastLogoRef as? Animatable)?.stop()
        }

        fun applyMode(
            isConsoleMode: Boolean,
            dimmed: Boolean,
            accentColor: Int,
            bootOrProfileStage: String?
        ) {
            if (!::oledBlackoutView.isInitialized) return
            oledBlackoutView.visibility = View.GONE
            contentContainer.visibility = View.VISIBLE
            window?.attributes = window?.attributes?.apply {
                screenBrightness = if (dimmed) 0.02f else SHOWCASE_BRIGHTNESS
            }

            accentFrameView.setAccent(accentColor)
            stripesView.setAccent(accentColor)
            brandingGlowView.setAccent(accentColor)
            brandingTitleView.setShadowLayer(
                28f,
                0f,
                0f,
                Color.argb(190, Color.red(accentColor), Color.green(accentColor), Color.blue(accentColor))
            )
            brandingSubPill.background = GradientDrawable().apply {
                cornerRadius = 999f
                setColor(Color.argb(38, Color.red(accentColor), Color.green(accentColor), Color.blue(accentColor)))
                setStroke(
                    (1 * context.resources.displayMetrics.density).toInt().coerceAtLeast(1),
                    Color.argb(110, Color.red(accentColor), Color.green(accentColor), Color.blue(accentColor))
                )
            }

            val showBranding = bootOrProfileStage != null
            if (showBranding) {
                brandingSubPill.text = if (bootOrProfileStage == "profile") "SELECT PROFILE" else "CONSOLE MODE"
                brandingLayer.visibility = View.VISIBLE
                gameLayer.visibility = View.INVISIBLE
            } else {
                brandingLayer.visibility = View.GONE
                gameLayer.visibility = View.VISIBLE
            }

            val targetStripeAlpha = if (isConsoleMode) 1f else 0f
            if (stripesView.alpha != targetStripeAlpha) {
                stripesView.animate().alpha(targetStripeAlpha).setDuration(260L).start()
            }
        }

        fun setFallbackTitle(title: String, showNow: Boolean) {
            if (!::titleTextView.isInitialized) return
            titleTextView.text = title.uppercase()
            if (showNow) {
                (lastLogoRef as? Animatable)?.stop()
                lastLogoRef = null
                logoImageView.visibility = View.GONE
                titleTextView.visibility = if (title.isNotBlank()) View.VISIBLE else View.GONE
            }
        }

        fun applyArtwork(bg: Drawable?, logo: Drawable?, title: String) {
            if (!::bgImageView.isInitialized) return

            if (bg !== lastBgRef) {
                (lastBgRef as? Animatable)?.stop()
                lastBgRef = bg
                bgImageView.animate().cancel()
                if (bg != null) {
                    bgImageView.alpha = 0.35f
                    bgImageView.setImageDrawable(bg)
                    (bg as? Animatable)?.start()
                    bgImageView.animate().alpha(BG_TARGET_ALPHA).setDuration(260L).start()
                } else {
                    bgImageView.setImageDrawable(null)
                }
            }

            if (logo != null) {
                if (logo !== lastLogoRef || logoImageView.visibility != View.VISIBLE) {
                    (lastLogoRef as? Animatable)?.stop()
                    lastLogoRef = logo
                    titleTextView.visibility = View.GONE
                    logoImageView.visibility = View.VISIBLE
                    logoImageView.animate().cancel()
                    logoImageView.alpha = 0.2f
                    logoImageView.setImageDrawable(logo)
                    (logo as? Animatable)?.start()
                    logoImageView.animate().alpha(0.96f).setDuration(240L).start()
                }
            } else {
                (lastLogoRef as? Animatable)?.stop()
                lastLogoRef = null
                logoImageView.visibility = View.GONE
                titleTextView.text = title.uppercase()
                titleTextView.visibility = if (title.isNotBlank()) View.VISIBLE else View.GONE
            }
        }
    }

    /**
     * Aspect-matched elliptical radial OLED vignette: keeps center artwork bright & vivid
     * while framing edges and corners smoothly into OpenPlay's deep dark canvas.
     */
    private class VignetteScrimView(context: Context) : View(context) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        private var cachedW = 0
        private var cachedH = 0

        override fun onDraw(canvas: Canvas) {
            if (width <= 0 || height <= 0) return
            if (width != cachedW || height != cachedH) {
                cachedW = width
                cachedH = height
                val grad = RadialGradient(
                    0f,
                    0f,
                    1f,
                    intArrayOf(
                        Color.argb(14, 6, 8, 15),    // Bright, clear center (~5%)
                        Color.argb(56, 6, 8, 15),    // Smooth mid falloff (~22%)
                        Color.argb(172, 4, 6, 12),   // Distinct vignette ring (~67%)
                        Color.argb(238, 2, 3, 7)     // Deep OLED vignette edges (~93%)
                    ),
                    floatArrayOf(0f, 0.50f, 0.80f, 1f),
                    Shader.TileMode.CLAMP
                )
                val matrix = Matrix().apply {
                    setScale(width * 0.64f, height * 0.64f)
                    postTranslate(width / 2f, height / 2f)
                }
                grad.setLocalMatrix(matrix)
                paint.shader = grad
            }
            canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), paint)
        }
    }

    /**
     * Subtle OpenPlay accent ambient rim & delicate glass inset border unifying Screen-2 with the main UI.
     */
    private class OpenPlayThemeFrameView(context: Context) : View(context) {
        private var accent = Color.parseColor("#8B5CF6")
        private val glowPaint = Paint(Paint.ANTI_ALIAS_FLAG)
        private val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = 1.5f * context.resources.displayMetrics.density
            color = Color.argb(36, 255, 255, 255)
        }
        private var cachedW = 0
        private var cachedH = 0
        private var dirty = true

        fun setAccent(color: Int) {
            if (accent != color) {
                accent = color
                dirty = true
                invalidate()
            }
        }

        override fun onDraw(canvas: Canvas) {
            if (width <= 0 || height <= 0) return
            if (dirty || width != cachedW || height != cachedH) {
                cachedW = width
                cachedH = height
                dirty = false
                val r = Color.red(accent)
                val g = Color.green(accent)
                val b = Color.blue(accent)
                glowPaint.shader = RadialGradient(
                    width / 2f,
                    height.toFloat(),
                    maxOf(width, height) * 0.72f,
                    intArrayOf(
                        Color.argb(46, r, g, b),
                        Color.argb(14, r, g, b),
                        Color.TRANSPARENT
                    ),
                    floatArrayOf(0f, 0.45f, 1f),
                    Shader.TileMode.CLAMP
                )
                borderPaint.color = Color.argb(48, r, g, b)
            }
            canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), glowPaint)
            val inset = 10f * resources.displayMetrics.density
            val rad = 18f * resources.displayMetrics.density
            canvas.drawRoundRect(inset, inset, width - inset, height - inset, rad, rad, borderPaint)
        }
    }

    /**
     * Soft centered accent halo behind the OPENPLAY wordmark during Console boot & profile login.
     */
    private class BrandingGlowView(context: Context) : View(context) {
        private var accent = Color.parseColor("#8B5CF6")
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        private var cachedW = 0
        private var cachedH = 0
        private var dirty = true

        fun setAccent(color: Int) {
            if (accent != color) {
                accent = color
                dirty = true
                invalidate()
            }
        }

        override fun onDraw(canvas: Canvas) {
            if (width <= 0 || height <= 0) return
            if (dirty || width != cachedW || height != cachedH) {
                cachedW = width
                cachedH = height
                dirty = false
                val r = Color.red(accent)
                val g = Color.green(accent)
                val b = Color.blue(accent)
                paint.shader = RadialGradient(
                    width / 2f,
                    height / 2f,
                    minOf(width, height) * 0.62f,
                    intArrayOf(
                        Color.argb(64, r, g, b),
                        Color.argb(22, r, g, b),
                        Color.TRANSPARENT
                    ),
                    floatArrayOf(0f, 0.48f, 1f),
                    Shader.TileMode.CLAMP
                )
            }
            canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), paint)
        }
    }

    /**
     * Subtle 45-degree repeating diagonal lines matching OpenPlay's Console Mode backdrop theme.
     */
    private class DiagonalStripesView(context: Context) : View(context) {
        private val linePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.argb(22, 255, 255, 255)
            strokeWidth = 2f * context.resources.displayMetrics.density
            style = Paint.Style.STROKE
        }
        private val stepPx = 18f * context.resources.displayMetrics.density

        fun setAccent(color: Int) {
            // Blend white + subtle OpenPlay accent so diagonal stripes feel cohesive with theme
            val r = (255 * 0.72f + Color.red(color) * 0.28f).toInt()
            val g = (255 * 0.72f + Color.green(color) * 0.28f).toInt()
            val b = (255 * 0.72f + Color.blue(color) * 0.28f).toInt()
            linePaint.color = Color.argb(24, r, g, b)
            invalidate()
        }

        override fun onDraw(canvas: Canvas) {
            if (width <= 0 || height <= 0) return
            val w = width.toFloat()
            val h = height.toFloat()
            var startX = -h
            while (startX < w + h) {
                canvas.drawLine(startX, h, startX + h, 0f, linePaint)
                startX += stepPx
            }
        }
    }
}
