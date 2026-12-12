package dev.deskkite.preview

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.IntentFilter
import android.content.Context
import android.content.Intent
import android.graphics.PixelFormat
import android.graphics.Point
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.view.WindowManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight

internal const val SHARE_CHANNEL = "screen-sharing"
private const val STOP = "dev.deskkite.preview.STOP_SCREEN_SHARE"
private const val CONSENT = "projection-consent"
private const val NOTICE = 12
private const val CHECK_TIME_MS = 30_000L
private object ShareStatus {
    var message by mutableStateOf("在这台设备上检查屏幕采集，30 秒后自动结束。")
    var starting by mutableStateOf(false)
    var running by mutableStateOf(false)
}

internal val localShareBusy get() = ShareStatus.starting || ShareStatus.running

@Composable
internal fun ShareNotificationAccess() {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val notifications = context.getSystemService(NotificationManager::class.java)
    fun channelBlocked() = notifications.getNotificationChannel(SHARE_CHANNEL)?.importance == NotificationManager.IMPORTANCE_NONE
    fun enabled() = notifications.areNotificationsEnabled() && !channelBlocked()
    var visible by remember { mutableStateOf(enabled()) }
    val permission = android.Manifest.permission.POST_NOTIFICATIONS
    val preferences = remember { context.getSharedPreferences("share-notifications", Context.MODE_PRIVATE) }
    val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        visible = enabled()
    }
    DisposableEffect(context, lifecycle) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) visible = enabled()
        }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer) }
    }
    if (!visible) {
        TextButton(onClick = {
            if (Build.VERSION.SDK_INT >= 33 && context.checkSelfPermission(permission) != android.content.pm.PackageManager.PERMISSION_GRANTED
                && !preferences.getBoolean("requested", false)) {
                preferences.edit().putBoolean("requested", true).apply()
                request.launch(permission)
            } else {
                val channel = notifications.areNotificationsEnabled() && channelBlocked()
                val intent = Intent(if (channel) android.provider.Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS
                    else android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                    .putExtra(android.provider.Settings.EXTRA_APP_PACKAGE, context.packageName)
                if (channel) intent.putExtra(android.provider.Settings.EXTRA_CHANNEL_ID, SHARE_CHANNEL)
                context.startActivity(intent)
            }
        }) { Text("开启共享通知") }
    }
}

@Composable
internal fun StopShareAction() {
    if (!ShareStatus.running) return
    val context = LocalContext.current
    TextButton(onClick = { context.stopService(Intent(context, ScreenShareService::class.java)) }) {
        Text("停止采集")
    }
}

@Composable
internal fun ShareCheck() {
    val context = LocalContext.current
    val manager = context.getSystemService(MediaProjectionManager::class.java)
    val consent = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val data = result.data
        if (result.resultCode == Activity.RESULT_OK && data != null) {
            ShareStatus.starting = true
            try {
                context.startForegroundService(Intent(context, ScreenShareService::class.java).putExtra(CONSENT, data))
            } catch (failure: RuntimeException) {
                ShareStatus.starting = false
                ShareStatus.message = "系统未能启动采集，请重新检查"
            }
        } else {
            ShareStatus.starting = false
            ShareStatus.message = "已取消屏幕共享授权"
        }
    }
    Text("本机屏幕共享", fontWeight = FontWeight.SemiBold)
    Text(ShareStatus.message, style = MaterialTheme.typography.bodySmall)
    OutlinedButton(enabled = !ShareStatus.starting, onClick = {
        if (ShareStatus.running) {
            context.stopService(Intent(context, ScreenShareService::class.java))
        } else {
            ShareStatus.starting = true
            try {
                consent.launch(manager.createScreenCaptureIntent())
            } catch (failure: RuntimeException) {
                ShareStatus.starting = false
                ShareStatus.message = "无法打开系统屏幕共享授权"
            }
        }
    }) { Text(if (ShareStatus.running) "停止采集" else "检查屏幕共享") }
}

open class ScreenShareService : Service() {
    protected open val accountView = false
    protected open fun captureReady(intent: Intent) {}
    protected open fun captureEnded(reason: String) {}
    private val main = Handler(Looper.getMainLooper())
    protected var projection: MediaProjection? = null
        private set
    protected var sharingPlayback = false
        private set

    protected fun setPlaybackStatus(enabled: Boolean) {
        if (ended || sharingPlayback == enabled) return
        sharingPlayback = enabled
        getSystemService(NotificationManager::class.java).notify(noticeId, notification())
    }
    private var display: VirtualDisplay? = null
    private var reader: ImageReader? = null
    private val encoder = java.util.concurrent.Executors.newSingleThreadExecutor()
    private var samplePending = false
    private var confirmed = false
    private var ended = false
    private val timeout = Runnable { finishCheck(if (confirmed) "屏幕采集检查完成" else "授权后未收到画面，请重试") }
    private val callback = object : MediaProjection.Callback() {
        override fun onStop() = finishCheck("系统已结束屏幕采集")
        override fun onCapturedContentResize(width: Int, height: Int) {
            resizeCapture(width, height)
        }
    }

    private fun resizeCapture(width: Int, height: Int) {
        if (ended || display == null || width <= 0 || height <= 0) return
        try {
            attachSurface(width, height)
        } catch (failure: RuntimeException) {
            finishCheck("共享区域已改变，请重新开始共享")
        }
    }

    @Suppress("DEPRECATION")
    private fun screenSize(): Point {
        val wm = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        if (Build.VERSION.SDK_INT >= 30) {
            val bounds = wm.maximumWindowMetrics.bounds
            return Point(bounds.width(), bounds.height())
        }
        return Point().also { wm.defaultDisplay.getRealSize(it) }
    }

    override fun onConfigurationChanged(newConfig: android.content.res.Configuration) {
        super.onConfigurationChanged(newConfig)
        // Earlier releases share the entire display and do not deliver capture resize callbacks.
        if (Build.VERSION.SDK_INT < 34 && !ended && display != null) {
            val size = screenSize()
            resizeCapture(size.x, size.y)
        }
    }

    private val screenOff = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == Intent.ACTION_SCREEN_OFF) finishCheck("设备已熄屏，屏幕采集已结束")
        }
    }

    override fun onCreate() {
        super.onCreate()
        val filter = IntentFilter(Intent.ACTION_SCREEN_OFF)
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(screenOff, filter, RECEIVER_NOT_EXPORTED)
        else registerReceiver(screenOff, filter)
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private val noticeId get() = if (accountView) NOTICE + 1 else NOTICE
    private val stopUri = android.net.Uri.fromParts("deskkite-share", java.util.UUID.randomUUID().toString(), null)
    private var stopAction: PendingIntent? = null

    private var viewerCount: Int? = null

    private var registered = false

    protected fun reportShareState(count: Int, online: Boolean) {
        if (ended || !accountView || (count == viewerCount && online == registered)) return
        registered = online
        viewerCount = count
        getSystemService(NotificationManager::class.java).notify(noticeId, notification())
    }

    private fun notification(): Notification {
        val notifications = getSystemService(NotificationManager::class.java)
        notifications.createNotificationChannel(NotificationChannel(SHARE_CHANNEL, "本机屏幕共享", NotificationManager.IMPORTANCE_LOW))
        val stop = PendingIntent.getService(this, noticeId, Intent(this, javaClass).setAction(STOP).setData(stopUri),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        stopAction = stop
        return Notification.Builder(this, SHARE_CHANNEL)
            .setSmallIcon(android.R.drawable.ic_menu_view)
            .setContentTitle(if (sharingPlayback) "DeskKite 正在共享画面和媒体声音" else if (accountView) "DeskKite 正在共享画面" else "DeskKite 正在检查屏幕采集")
            .setContentText(if (accountView) shareViewerStatus(viewerCount, registered) else "本次画面仅在本机处理")
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .apply {
                if (Build.VERSION.SDK_INT >= 31) setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
            }
            .addAction(Notification.Action.Builder(null, if (accountView) "停止共享" else "停止采集", stop).build())
            .setOngoing(true).build()
    }

    @Suppress("DEPRECATION")
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP || intent == null) {
            if (intent == null || intent.data == stopUri || projection == null) finishCheck("已停止屏幕采集")
            return START_NOT_STICKY
        }
        if (projection != null || ended) return START_NOT_STICKY
        try {
            startForeground(noticeId, notification())
            val data: Intent = requireNotNull(intent.getParcelableExtra(CONSENT))
            projection = requireNotNull(getSystemService(MediaProjectionManager::class.java)
                .getMediaProjection(Activity.RESULT_OK, data))
            projection!!.registerCallback(callback, main)
            val size = screenSize()
            attachSurface(size.x, size.y)
            ShareStatus.message = "已获授权，等待首帧"
            ShareStatus.running = true
            ShareStatus.starting = false
            captureReady(intent)
            if (!accountView) main.postDelayed(timeout, CHECK_TIME_MS)
        } catch (failure: Exception) {
            finishCheck("无法开始采集，请重新授权")
        }
        return START_NOT_STICKY
    }

    private fun attachSurface(width: Int, height: Int) {
        val old = reader
        if (old?.width == width && old.height == height) return
        val next = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 2)
        try {
            val owner = CaptureFrames.open(width, height)
            samplePending = false
            next.setOnImageAvailableListener({ source ->
                if (ended || source !== reader) return@setOnImageAvailableListener
                val accepted = source.acquireLatestImage()?.use { CaptureFrames.publish(owner, it) } ?: false
                if (!accountView && accepted && !confirmed && !samplePending) {
                    samplePending = true
                    encoder.execute {
                        val encoded = CaptureFrames.sample(owner)
                        main.post {
                            if (!ended && source === reader && owner == CaptureFrames.generation) {
                                samplePending = false
                                if (encoded != null && encoded.isNotEmpty()) {
                                    confirmed = true
                                    ShareStatus.message = "已收到画面 · ${width} × ${height} · VP8"
                                }
                            }
                        }
                    }
                }
            }, main)
            val dpi = resources.configuration.densityDpi
            // Older full-display projections can retain the previous mirror transform after
            // resize. Recreate that output under the current system grant on rotation.
            // Android 14+ reuses the granted virtual display for content resize callbacks.
            if (Build.VERSION.SDK_INT < 34) {
                display?.release()
                display = null
            }
            val current = display
            if (current == null) {
                display = requireNotNull(projection!!.createVirtualDisplay("DeskKite Preview", width, height, dpi,
                    DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, next.surface, null, main))
            } else {
                // The display manager reads the consuming surface size when applying a resize.
                current.surface = next.surface
                current.resize(width, height, dpi)
            }
            reader = next
            confirmed = false
        } finally {
            if (reader !== next) next.close() else old?.close()
        }
    }

    protected fun finishCheck(message: String) {
        if (ended) return
        ended = true
        main.removeCallbacks(timeout)
        CaptureFrames.close()
        captureEnded(message)
        stopAction?.cancel()
        stopAction = null
        encoder.shutdownNow()
        ShareStatus.message = message
        ShareStatus.running = false
        ShareStatus.starting = false
        projection?.unregisterCallback(callback)
        display?.release()
        reader?.close()
        projection?.stop()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        finishCheck("已停止屏幕采集")
        unregisterReceiver(screenOff)
        super.onDestroy()
    }
}
