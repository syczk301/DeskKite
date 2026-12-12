package dev.deskkite.preview

import android.app.Service
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.IBinder
import android.os.Process
import android.os.RemoteException
import android.util.Base64
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.delay
import java.io.File
import java.nio.ByteBuffer
import org.json.JSONObject

/** The bound process owns one explicit receive grant. All file writes occur in the UI process. */
class FileInboxService : Service() {
    private var started = false
    private val api = object : IFileInbox.Stub() {
        @Synchronized override fun start(id: String, device: String, token: String): Boolean {
            if (started || token.isBlank() || device.isBlank() || !Remote.available) return false
            val root = File(filesDir, "account-inbox")
            if (!root.isDirectory && !root.mkdirs()) return false
            started = Remote.send("init", id, JSONObject().put("root", root.absolutePath)) &&
                Remote.send("auth", extra = JSONObject().put("device", device).put("token", token)) &&
                Remote.send("start_inbox")
            return started
        }

        override fun registered() = Remote.available && Remote.accountHostRegistered()
        override fun peer() = if (Remote.available) Remote.inboxPeer() else ""
        override fun take(): ByteArray? = if (Remote.available) Remote.read(4) else null
        override fun reply(route: Int, packet: ByteArray): Boolean =
            route > 0 && packet.size in 21..53 && Remote.send("file", Base64.encodeToString(packet, Base64.NO_WRAP),
                JSONObject().put("route", route))
        override fun stop() { if (Remote.available) Remote.send("stop_inbox") }
    }

    override fun onBind(intent: Intent): IBinder = api
    override fun onDestroy() {
        api.stop()
        super.onDestroy()
        if (android.app.Application.getProcessName() == "${packageName}:inbox") Process.killProcess(Process.myPid())
    }
}

internal object MobileInbox {
    var discoverable by mutableStateOf(false)
        private set
    var api by mutableStateOf<IFileInbox?>(null)
        private set
    var active by mutableStateOf(false)
        private set
    var note by mutableStateOf("")
        private set
    private var binding: ServiceConnection? = null
    private var app: Context? = null

    fun open(context: Context, who: JSONObject, token: String) {
        if (active || token.isBlank() || AccountShare.pending || AccountShare.active || localShareBusy) return
        val owner = context.applicationContext
        val connection = object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName, binder: IBinder) {
                if (binding !== this) return
                val service = IFileInbox.Stub.asInterface(binder)
                if (try { service.start(who.getString("id"), who.getString("device"), token) } catch (_: RemoteException) { false }) {
                    api = service
                } else close("文件接收启动失败，请重试")
            }
            override fun onServiceDisconnected(name: ComponentName) {
                if (binding === this) close("文件接收已断开")
            }
            override fun onBindingDied(name: ComponentName) = onServiceDisconnected(name)
        }
        note = "正在连接设备注册服务器"
        active = true
        binding = connection
        app = owner
        if (!owner.bindService(Intent(owner, FileInboxService::class.java), connection, Context.BIND_AUTO_CREATE))
            close("无法开启文件接收")
    }

    fun registration(online: Boolean) {
        discoverable = online
        note = if (online) "等待同账号设备发送文件" else "正在连接设备注册服务器"
    }

    fun close(reason: String = "已停止接收文件") {
        val connection = binding
        binding = null
        try { api?.stop() } catch (_: RemoteException) {}
        if (connection != null) runCatching { app?.unbindService(connection) }
        api = null
        app = null
        discoverable = false
        active = false
        note = reason
    }
}

@Composable
internal fun MobileInboxControls(who: JSONObject, token: String) {
    val context = LocalContext.current
    val api = MobileInbox.api
    var peer by remember(api) { mutableStateOf<Pair<Int,String>?>(null) }
    var transferNotice by remember(api) { mutableStateOf<String?>(null) }
    DisposableEffect(token) { onDispose { if (MobileInbox.active) MobileInbox.close() } }
    LaunchedEffect(api) {
        peer = null
        if (api != null) try {
            while (true) {
                MobileInbox.registration(api.registered())
                peer = api.peer()?.takeIf { it.isNotEmpty() }?.let {
                    val json = JSONObject(it)
                    json.getInt("route") to json.getString("id")
                }
                delay(200)
            }
        } catch (_: RemoteException) { MobileInbox.close("文件接收已断开") }
    }
    Column {
        if (MobileInbox.note.isNotEmpty()) Text(MobileInbox.note)
        transferNotice?.let { Text(it) }
        OutlinedButton(onClick = {
            if (MobileInbox.active) MobileInbox.close() else MobileInbox.open(context, who, token)
        }) { Text(if (MobileInbox.active) "停止接收文件" else "接收同账号设备发来的文件") }
    }
    peer?.let { (route, id) -> if (api != null) key(api, route) {
        val panel = remember {
            FilePanel(context.applicationContext,
                writePacket = { p -> try { api.reply(route, p) } catch (_: RemoteException) { false } },
                readPacket = {
                    val row = try { api.take() } catch (_: RemoteException) { null }
                    row?.takeIf { it.size >= 25 && ByteBuffer.wrap(it).int == route }
                        ?.also { it.fill(0, 0, 4) }
                }).apply { ready = true }
        }
        DisposableEffect(panel) {
            onDispose {
                if (MobileInbox.api === api) transferNotice = panel.interruptionNote
                panel.close()
            }
        }
        LaunchedEffect(panel) { panel.listen() }
        LaunchedEffect(panel.offer) {
            if (panel.offer != null) transferNotice = null
        }
        if (panel.visible) FilesDialog(panel, id, receiverOnly = true)
    } }
}
