package dev.deskkite.preview

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.TextButton
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import org.json.JSONArray
import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Switch
import androidx.compose.ui.unit.dp
import androidx.annotation.RequiresApi
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.media.projection.MediaProjectionManager
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.Process
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import org.json.JSONObject
import android.os.RemoteException

private const val ATTACHED = 1
private const val AUTHORIZE = 2
private const val STARTED = 3
private const val STOP_SHARE = 4
private const val ENDED = 5
private const val VIEWERS = 6
private const val AUDIO_STATE = 7
private const val SET_AUDIO = 8
private const val DISCONNECT_VIEWER = 9
private const val STALE_VIEWER = 10
private const val AUDIO_UNAVAILABLE = 0
private const val AUDIO_SHARING = 1
private const val AUDIO_PAUSED = 2

internal fun shareViewerStatus(count: Int?, registered: Boolean): String = when {
    count == null -> "正在开启屏幕共享"
    count == 0 && !registered -> "正在连接设备注册服务器"
    count == 0 -> "等待同账号设备观看"
    else -> "正在观看的连接数：$count"
}

internal data class ShareViewer(val route: Int, val deviceId: String)

private fun viewerList(raw: String): List<ShareViewer> {
    val rows = JSONArray(raw)
    return List(rows.length()) { index ->
        val row = rows.getJSONObject(index)
        ShareViewer(row.getInt("route"), row.getString("id"))
    }
}

internal object AccountShare {
    private enum class Phase { IDLE, STARTING, ACTIVE, STOPPING }
    private class Grant(var authorization: Message?) {
        var remote: Messenger? = null
        var input: IPhoneInput? = null
        var death: IBinder.DeathRecipient? = null
        var reason = "共享已结束"
    }
    private val main = Handler(Looper.getMainLooper())
    private var grant: Grant? = null
    private var phase by mutableStateOf(Phase.IDLE)
    val active get() = phase == Phase.ACTIVE
    var registered by mutableStateOf(false)
        private set
    val discoverable get() = active && registered
    val pending get() = phase == Phase.STARTING || phase == Phase.STOPPING
    var playbackState by mutableStateOf<Int?>(null)
        private set
    var canChangePlayback by mutableStateOf(false)
        private set
    var playbackChangePending by mutableStateOf(false)
        private set
    var controlPackage by mutableStateOf<String?>(null)
        private set
    var selectedViewer by mutableStateOf<String?>(null)
        private set
    var viewers by mutableStateOf(emptyList<ShareViewer>())
        private set
    var disconnecting by mutableStateOf(emptySet<ShareViewer>())
        private set
    var note by mutableStateOf("")
        private set

    private fun ended(g: Grant) {
        if (grant !== g) return
        g.death?.let { runCatching { g.remote?.binder?.unlinkToDeath(it, 0) } }
        g.authorization = null
        grant = null
        selectedViewer = null
        controlPackage = null
        viewers = emptyList()
        disconnecting = emptySet()
        playbackState = null
        canChangePlayback = false
        playbackChangePending = false
        registered = false
        phase = Phase.IDLE
        note = g.reason
    }

    private fun stopping(g: Grant, reason: String) {
        g.authorization = null
        g.reason = reason
        g.input = null
        phase = Phase.STOPPING
        note = "正在结束共享"
    }

    fun stop() {
        val g = grant ?: return
        if (phase == Phase.STOPPING) return
        stopping(g, "已停止共享")
        try {
            g.remote?.send(Message.obtain(null, STOP_SHARE))
        } catch (_: RemoteException) { ended(g) }
    }

    fun disconnect(viewer: ShareViewer) {
        val g = grant ?: return
        val remote = g.remote ?: return
        if (!active || viewer !in viewers || viewer in disconnecting) return
        disconnecting = disconnecting + viewer
        try {
            remote.send(Message.obtain(null, DISCONNECT_VIEWER, viewer.route, 0).apply {
                data.putString("device", viewer.deviceId)
            })
        } catch (_: RemoteException) { ended(g) }
    }

    fun setPlayback(enabled: Boolean) {
        val remote = grant?.remote ?: return
        if (!active || !canChangePlayback || playbackChangePending) return
        playbackChangePending = true
        try {
            remote.send(Message.obtain(null, SET_AUDIO, if (enabled) 1 else 0, 0))
        } catch (_: RemoteException) {
            grant?.let { ended(it) }
        }
    }

    private fun receiveInput(g: Grant) {
        val target = controlPackage ?: return
        val source = g.input ?: return
        if (!active || grant !== g) return
        val service = PhoneInputService.instance
        if (service == null) { stop(); return }
        try {
            // The authenticated route and current capture are rechecked in the projection process.
            for (i in 0 until 8) {
                val packet = source.take() ?: break
                val action = JSONObject(packet)
                if (disconnecting.none { it.route == action.getInt("route") })
                    service.applyInput(target, action)
            }
        } catch (_: RemoteException) { stop(); return }
          catch (_: RuntimeException) { stop(); return }
        main.postDelayed({ receiveInput(g) }, 32)
    }

    fun start(context: Context, data: Intent, token: String, who: JSONObject, playback: Boolean = false,
              viewer: String? = null, target: String? = null) {
        if (grant != null || token.isBlank()) return
        val app = context.applicationContext
        if (target != null && (viewer == null || !PhoneInputService.ready ||
            context.controlApps().none { it.first == target })) {
            note = "控制授权已变更，请重新选择应用"
            return
        }
        controlPackage = target
        selectedViewer = viewer
        val g = Grant(Message.obtain(null, AUTHORIZE).apply {
            this.data.putString("token", token)
            this.data.putString("id", who.getString("id"))
            this.data.putString("audience", if (viewer == null) "account" else "device")
            this.data.putString("viewer", viewer)
            this.data.putBoolean("playback", playback)
            this.data.putBoolean("touch", target != null)
            this.data.putString("device", who.getString("device"))
        })
        grant = g
        phase = Phase.STARTING
        note = "正在开启共享"
        val callback = Messenger(Handler(Looper.getMainLooper()) { message ->
            if (grant !== g) return@Handler true
            try {
                when (message.what) {
                    ATTACHED -> {
                        val remote = message.replyTo ?: return@Handler true
                        if (g.remote != null) return@Handler true
                        g.remote = remote
                        if (target != null) g.input = IPhoneInput.Stub.asInterface(message.data.getBinder("input"))
                        g.death = IBinder.DeathRecipient { main.post { ended(g) } }
                        remote.binder.linkToDeath(g.death!!, 0)
                        remote.send(g.authorization ?: Message.obtain(null, STOP_SHARE))
                        g.authorization = null
                    }
                    STARTED -> if (phase == Phase.STARTING && g.remote != null) {
                        phase = Phase.ACTIVE
                        if (target != null) receiveInput(g)
                        note = shareViewerStatus(0, false)
                    }
                    AUDIO_STATE -> {
                        playbackState = message.arg1
                        canChangePlayback = message.arg2 == 1
                        playbackChangePending = false
                    }
                    VIEWERS -> if (phase == Phase.ACTIVE && message.arg1 >= 0) {
                        viewers = viewerList(message.data.getString("connections") ?: "[]")
                        disconnecting = disconnecting.intersect(viewers.toSet())
                        registered = message.arg2 != 0
                        note = shareViewerStatus(viewers.size, registered)
                    }
                    STALE_VIEWER -> if (active) {
                        disconnecting = disconnecting - ShareViewer(message.arg1, message.data.getString("device").orEmpty())
                    }
                    ENDED -> {
                        if (phase != Phase.STOPPING) stopping(g, message.data.getString("reason") ?: "共享已结束")
                        // A new grant must have a fresh native server, even after a quick restart.
                        if (g.remote == null) ended(g)
                    }
                }
            } catch (_: RemoteException) { ended(g) }
            true
        })
        try {
            app.startForegroundService(Intent(app, AccountViewService::class.java)
                .putExtra("projection-consent", data).putExtra("callback", callback))
            main.postDelayed({
                if (grant === g && pending) {
                    stopping(g, "共享服务启动或停止超时，请重试")
                    app.stopService(Intent(app, AccountViewService::class.java))
                    if (g.remote == null) ended(g)
                }
            }, 12000)
        } catch (_: RuntimeException) {
            g.reason = "系统未能启动共享服务"
            ended(g)
        }
    }
}

@Composable
internal fun AccountShareButton(token: String, verified: Boolean, who: JSONObject, peers: List<JSONObject>) {
    val context = LocalContext.current
    var includeAudio by remember(token) { mutableStateOf(false) }
    var permissionNote by remember(token) { mutableStateOf("") }
    val audioPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        includeAudio = granted
        permissionNote = if (granted) "" else "未授予音频权限，可继续共享画面"
    }
    var viewer by remember(token) { mutableStateOf<String?>(null) }
    var target by remember(token,viewer,PhoneInputService.ready) { mutableStateOf<String?>(null) }
    var choosingViewer by remember(token) { mutableStateOf(false) }
    val devices = peers.filter { it.optString("id").isNotBlank() && it.optString("id") != who.optString("id") }
        .distinctBy { it.optString("id") }
    fun viewerLabel(id: String?): String {
        if (id == null) return "所有同账号设备"
        val peer = devices.firstOrNull { it.optString("id") == id }
        val name = deviceLabel(peer?.optString("name"))
        return if (name.isBlank() || name == id) id else "$name · $id"
    }
    var requestedToken by remember { mutableStateOf("") }
    var requestedTarget by remember { mutableStateOf<String?>(null) }
    var requestedViewer by remember { mutableStateOf<String?>(null) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        val data = r.data
        if (data != null && r.resultCode == Activity.RESULT_OK && verified && token == requestedToken)
            AccountShare.start(context, data, token, who, includeAudio, requestedViewer, requestedTarget)
        includeAudio = false
        target = null
        requestedTarget = null
        requestedViewer = null
        requestedToken = ""
    }
    if (AccountShare.note.isNotEmpty()) Text(AccountShare.note)
    if (verified && token.isNotBlank() || AccountShare.active || AccountShare.pending) {
        if (!AccountShare.active && !AccountShare.pending) {
            TextButton(enabled = requestedToken.isEmpty() && !localShareBusy, onClick = { choosingViewer = true }) {
                Text("允许观看：" + viewerLabel(viewer))
            }
            if (viewer != null) PhoneControlPicker(context, target,
                requestedToken.isEmpty() && !localShareBusy) { target = it }
            if (choosingViewer) {
                var query by remember { mutableStateOf("") }
                val matching = devices.filter { viewerLabel(it.getString("id")).contains(query.trim(), ignoreCase = true) }
                    .sortedByDescending { it.optBoolean("online") }
                androidx.compose.material3.AlertDialog(
                    onDismissRequest = { choosingViewer = false },
                    title = { Text("选择共享对象") },
                    text = {
                        Column {
                            if (devices.size > 8) androidx.compose.material3.OutlinedTextField(query, { query = it },
                                label = { Text("搜索名称或设备 ID") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                            androidx.compose.foundation.lazy.LazyColumn(Modifier.fillMaxWidth().heightIn(max = 320.dp)) {
                                if (query.isBlank()) item {
                                    TextButton(onClick = { viewer = null; choosingViewer = false }) { Text("所有同账号设备") }
                                }
                                items(matching.size, key = { matching[it].getString("id") }) { i ->
                                    val id = matching[i].getString("id")
                                    TextButton(onClick = { viewer = id; choosingViewer = false }) { Text(viewerLabel(id)) }
                                }
                                if (matching.isEmpty() && query.isNotBlank()) item { Text("未找到匹配设备") }
                            }
                        }
                    },
                    confirmButton = { TextButton(onClick = { choosingViewer = false }) { Text("取消") } }
                )
            }
        } else if (AccountShare.active) {
            Text("允许观看：" + viewerLabel(AccountShare.selectedViewer))
            AccountShare.controlPackage?.let { name ->
                val label = remember(name) { context.controlApps().firstOrNull { it.first == name }?.second ?: name }
                Text("本次允许点击和输入：$label")
            }
        }
        if (!AccountShare.active && !AccountShare.pending && Build.VERSION.SDK_INT >= 29) {
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.toggleable(
                value = includeAudio, enabled = requestedToken.isEmpty() && !localShareBusy, role = Role.Checkbox,
                onValueChange = { enabled ->
                    permissionNote = ""
                    if (enabled && context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED)
                        audioPermission.launch(Manifest.permission.RECORD_AUDIO)
                    else includeAudio = enabled
                }
            )) {
                Checkbox(checked = includeAudio, onCheckedChange = null)
                Text("同时共享此设备的媒体声音")
            }
            if (permissionNote.isNotEmpty()) Text(permissionNote)
        }
        if (AccountShare.active) {
            for (viewer in AccountShare.viewers) {
                val device = peers.firstOrNull { it.optString("id") == viewer.deviceId }
                val name = deviceLabel(device?.optString("name")).ifEmpty { viewer.deviceId }
                val closing = viewer in AccountShare.disconnecting
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Column(Modifier.weight(1f)) {
                        Text(name, style = MaterialTheme.typography.bodyLarge)
                        Text(if (name == viewer.deviceId) "连接 #${viewer.route}" else "${viewer.deviceId} · 连接 #${viewer.route}",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    TextButton(enabled = !closing, onClick = { AccountShare.disconnect(viewer) },
                        modifier = Modifier.semantics { contentDescription = "断开 ${viewer.deviceId} 的连接 #${viewer.route}" }) {
                        Text(if (closing) "断开中" else "断开")
                    }
                }
            }
            val state = AccountShare.playbackState
            if (state == AUDIO_UNAVAILABLE) Text("媒体声音不可用，继续共享画面")
            if (AccountShare.canChangePlayback) {
                val sharing = state == AUDIO_SHARING
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically, modifier = Modifier.heightIn(min = 48.dp).toggleable(
                    value = sharing, enabled = !AccountShare.playbackChangePending, role = Role.Switch,
                    onValueChange = AccountShare::setPlayback,
                )) {
                    Switch(checked = sharing, onCheckedChange = null, enabled = !AccountShare.playbackChangePending)
                    Text("共享设备媒体声音")
                }
            }
        }
        OutlinedButton(enabled = !AccountShare.pending && requestedToken.isEmpty() && !localShareBusy, onClick = {
            if (AccountShare.active) AccountShare.stop()
            else {
                requestedToken = token
                requestedTarget = target
                requestedViewer = viewer
                val manager = context.getSystemService(MediaProjectionManager::class.java)
                val intent = if (target != null && Build.VERSION.SDK_INT >= 34)
                    manager.createScreenCaptureIntent(android.media.projection.MediaProjectionConfig.createConfigForDefaultDisplay())
                else manager.createScreenCaptureIntent()
                picker.launch(intent)
            }
        }) { Text(if (AccountShare.active) "停止共享" else if (target != null) "开始共享并允许控制" else "允许同账号设备观看") }
    }
}

/** This non-exported process exists for exactly one system projection grant. */
class AccountViewService : ScreenShareService() {
    private var parent: Messenger? = null
    private val handler = Handler(Looper.getMainLooper())
    private var playback: PlaybackCapture? = null
    // This capability is negotiated once, after the local user opts into media audio.
    private var playbackNegotiated = false
    private var awaitingAuthorization = false
    private var viewerSnapshot: String? = null
    private var registered = false
    private val refreshViewers = object : Runnable {
        override fun run() {
            val snapshot = Remote.accountViewers()
            val online = Remote.accountHostRegistered()
            if (snapshot != viewerSnapshot || online != registered) {
                val count = JSONArray(snapshot).length()
                registered = online
                viewerSnapshot = snapshot
                reportShareState(count, online)
                try {
                    parent?.send(Message.obtain(null, VIEWERS, count, if (online) 1 else 0).apply {
                        data.putString("connections", snapshot)
                    })
                } catch (_: RemoteException) {
                    finishCheck("主程序已退出")
                    return
                }
            }
            handler.postDelayed(this, 500)
        }
    }
    private val commands = Messenger(Handler(Looper.getMainLooper()) { message ->
        when (message.what) {
            STOP_SHARE -> finishCheck("已停止共享")
            DISCONNECT_VIEWER -> if (projection != null) {
                val device = message.data.getString("device").orEmpty()
                val request = JSONObject().put("route", message.arg1).put("device", device)
                if (!Remote.send("disconnect_account_viewer", extra = request)) {
                    try {
                        parent?.send(Message.obtain(null, STALE_VIEWER, message.arg1, 0).apply {
                            data.putString("device", device)
                        })
                    } catch (_: RemoteException) { finishCheck("主程序已退出") }
                }
            }
            SET_AUDIO -> if (playbackNegotiated && projection != null && Build.VERSION.SDK_INT >= 29) {
                if (message.arg1 == 1) {
                    if (playback == null) playback = openPlayback()
                    reportPlayback(if (playback != null) AUDIO_SHARING else AUDIO_UNAVAILABLE)
                } else {
                    playback?.close()
                    playback = null
                    reportPlayback(AUDIO_PAUSED)
                }
            }
            AUTHORIZE -> if (awaitingAuthorization) {
                awaitingAuthorization = false
                try {
                    val root = java.io.File(filesDir, "account-view")
                    check(root.isDirectory || root.mkdirs())
                    val id = requireNotNull(message.data.getString("id"))
                    val device = requireNotNull(message.data.getString("device"))
                    val token = requireNotNull(message.data.getString("token"))
                    check(Remote.send("init", id, JSONObject().put("root", root.absolutePath)))
                    check(Remote.send("auth", extra = JSONObject().put("device", device).put("token", token)))
                    if (message.data.getBoolean("playback") && Build.VERSION.SDK_INT >= 29) {
                        playback = openPlayback()
                        playbackNegotiated = playback != null
                        if (!reportPlayback(if (playbackNegotiated) AUDIO_SHARING else AUDIO_UNAVAILABLE)) return@Handler true
                    }
                    val scope = requireNotNull(message.data.getString("audience"))
                    val options = JSONObject().put("playback", sharingPlayback).put("audience", scope)
                    if (scope == "device") options.put("viewer", requireNotNull(message.data.getString("viewer")))
                    options.put("touch", message.data.getBoolean("touch"))
                    check(Remote.send("start_account_view", extra = options))
                    parent?.send(Message.obtain(null, STARTED))
                    handler.post(refreshViewers)
                } catch (_: Exception) { finishCheck("共享授权已失效，请重新开启") }
            }
        }
        true
    })
    @RequiresApi(29)
    private fun openPlayback(): PlaybackCapture? = try {
        PlaybackCapture.open(requireNotNull(projection)) {
            playback = null
            reportPlayback(AUDIO_UNAVAILABLE)
        }
    } catch (_: RuntimeException) { null }

    private fun reportPlayback(state: Int): Boolean {
        setPlaybackStatus(state == AUDIO_SHARING)
        return try {
            parent?.send(Message.obtain(null, AUDIO_STATE, state, if (playbackNegotiated) 1 else 0))
            true
        } catch (_: RemoteException) {
            finishCheck("主程序已退出")
            false
        }
    }

    private val parentDeath = IBinder.DeathRecipient { handler.post { finishCheck("主程序已退出") } }
    override val accountView = true

    @Suppress("DEPRECATION")
    override fun captureReady(intent: Intent) {
        check(android.app.Application.getProcessName() == packageName + ":account_view")
        val callback = requireNotNull(intent.getParcelableExtra<Messenger>("callback"))
        parent = callback
        callback.binder.linkToDeath(parentDeath, 0)
        awaitingAuthorization = true
        callback.send(Message.obtain(null, ATTACHED).apply {
            replyTo = commands
            data.putBinder("input", object : IPhoneInput.Stub() {
                override fun take(): String? = if (Remote.available) PhoneActions.take() else null
            })
        })
    }

    override fun captureEnded(reason: String) {
        handler.removeCallbacks(refreshViewers)
        playbackNegotiated = false
        awaitingAuthorization = false
        if (Remote.available) Remote.send("end_account_view")
        if (Build.VERSION.SDK_INT >= 29) playback?.close()
        playback = null
        parent?.let {
            runCatching { it.binder.unlinkToDeath(parentDeath, 0) }
            runCatching { it.send(Message.obtain(null, ENDED).apply { data.putString("reason", reason) }) }
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        // The Rust server owns network workers. End only this private, per-grant process.
        if (android.app.Application.getProcessName() == packageName + ":account_view")
            Process.killProcess(Process.myPid())
    }
}
