package dev.deskkite.preview
import androidx.lifecycle.lifecycleScope
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics

import android.net.ConnectivityManager
import android.net.Network
import android.os.SystemClock
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.channels.Channel
import android.os.Bundle
import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.activity.compose.setContent
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.foundation.selection.selectable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.first
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.*
import javax.crypto.spec.GCMParameterSpec

object Core {
    init { System.loadLibrary("dk_core") }
    external fun request(body:String): String?
    fun send(body:JSONObject) = JSONObject(checkNotNull(request(body.toString())))
}

fun directoryRequest(who:JSONObject, token:String, tablet:Boolean, deviceName:String):JSONObject =
    JSONObject().put("id",who.getString("id")).put("device",who.getString("device"))
        .put("token",token).put("op","sync")
        .put("caps",if(MobileInbox.discoverable)"control,view,receive_files" else if(AccountShare.discoverable && AccountShare.controlPackage != null)"control,view,host" else if(AccountShare.discoverable)"control,view,host,view_only" else if(Remote.available)"control,view" else "directory")
        .put("kind",if(tablet)"tablet" else "phone").put("name",deviceName+" · Preview")

internal fun JSONObject.hasCapability(name: String): Boolean {
    val caps = optJSONArray("caps") ?: return false
    return (0 until caps.length()).any { caps.optString(it) == name }
}

fun hostUnavailable(peer:JSONObject?):String? {
    if(peer==null)return "设备已退出当前账号，请在远端登录后重试"
    if(!peer.optBoolean("online"))return "设备离线"
    if(!Remote.available)return "当前安装包缺少远控组件"
    val host=peer.hasCapability("host")
    if(!host && (peer.optString("version").isNotEmpty() || peer.optString("os")=="android"))
        return if(peer.optString("os")=="android") "请先在手机上开启屏幕共享" else "对方未开启接收连接"
    return null
}

internal fun fileUnavailable(peer: JSONObject?, androidInbox: Boolean): String? {
    if (!androidInbox) {
        return hostUnavailable(peer) ?: when {
            peer?.optString("os") == "android" -> "请重新选择接收文件的手机"
            peer?.hasCapability("view_only") == true -> "此设备当前仅支持观看"
            else -> null
        }
    }
    return when {
        peer == null -> "设备已退出当前账号，请在远端登录后重试"
        !peer.optBoolean("online") -> "设备离线"
        !Remote.available -> "当前安装包缺少远控组件"
        peer.optString("os") != "android" || !peer.hasCapability("receive_files") -> "请先在对方手机上开启接收文件"
        else -> null
    }
}

class Vault(context:Context){
    internal val coverStore=CoverStore(java.io.File(context.cacheDir,"covers-v1"))
    private val alias="dev.deskkite.preview.directory"
    val prefs=context.getSharedPreferences("preview",Context.MODE_PRIVATE)
    private fun key():SecretKey {
        val store=KeyStore.getInstance("AndroidKeyStore").apply{load(null)}
        (store.getKey(alias,null) as? SecretKey)?.let{return it}
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES,"AndroidKeyStore").apply{
            init(KeyGenParameterSpec.Builder(alias,KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
        }.generateKey()
    }
    // Device identity and presentation preferences belong to the installation.
    // Clear the account and its selected peer together, even on offline sign-out.
    fun forgetAccount(){
        coverStore.clear()
        prefs.edit().remove("login").remove("last").apply()
    }
    fun save(token:String) {
        if(token.isBlank()){forgetAccount();return}
        val c=Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.ENCRYPT_MODE,key())
        prefs.edit().putString("login",Base64.encodeToString(c.iv+c.doFinal(token.toByteArray()),Base64.NO_WRAP)).apply()
    }
    fun load():String=runCatching{
        val b=Base64.decode(prefs.getString("login",null)?:return "",Base64.NO_WRAP)
        val c=Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.DECRYPT_MODE,key(),GCMParameterSpec(128,b,0,12))
        String(c.doFinal(b,12,b.size-12))
    }.getOrDefault("")
    fun identity():JSONObject{
        prefs.getString("identity",null)?.let{return JSONObject(it)}
        val id=Core.send(JSONObject().put("op","identity"))
        check(prefs.edit().putString("identity",id.toString()).commit())
        return id
    }
}

class MainActivity:ComponentActivity(){
    internal var mouseChord: ((android.view.MotionEvent) -> Boolean)? = null

    override fun dispatchGenericMotionEvent(event: android.view.MotionEvent): Boolean {
        if ((event.actionMasked == android.view.MotionEvent.ACTION_BUTTON_PRESS ||
             event.actionMasked == android.view.MotionEvent.ACTION_BUTTON_RELEASE) &&
            event.isFromSource(android.view.InputDevice.SOURCE_MOUSE) && mouseChord?.invoke(event) == true) {
            return true
        }
        return super.dispatchGenericMotionEvent(event)
    }

    override fun dispatchTouchEvent(event: android.view.MotionEvent): Boolean {
        // Compose can coalesce moves at identical coordinates. Observe the button
        // transition first, then let the original touch stream run to completion.
        if (event.actionMasked == android.view.MotionEvent.ACTION_MOVE &&
            event.isFromSource(android.view.InputDevice.SOURCE_MOUSE)) mouseChord?.invoke(event)
        return super.dispatchTouchEvent(event)
    }

    override fun onCreate(state:Bundle?){
        super.onCreate(state)
        lifecycleScope.launch(Dispatchers.IO) { TransferRecovery.prepare(applicationContext) }
        enableEdgeToEdge()
        val vault=Vault(applicationContext)
        setContent { Home(vault) }
    }
}

internal fun assistanceError(id:String,self:String):String?=when{
    id.isEmpty()->"请输入远端设备 ID"
    !id.matches(Regex("[A-Za-z0-9_-]{4,32}"))->"请输入 4–32 位字母、数字、下划线或短横线"
    id==self->"不能连接本机，请输入另一台设备的 ID"
    else->null
}

@Composable private fun Assistance(self:String,peers:List<JSONObject>,syncing:Boolean,connect:(Target)->Unit){
    var draft by remember { mutableStateOf("") }
    val id=draft.trim()
    val peer=peers.firstOrNull{it.optString("id")==id}
    val issue=assistanceError(id,self) ?: when{
        !Remote.available->"当前安装包缺少远控组件"
        peer!=null->hostUnavailable(peer)
        else->null
    }
    fun open(watch:Boolean){
        if(issue!=null || syncing)return
        connect(Target(id,peer?.optString("name")?:id,watch || peer?.hasCapability("view_only")==true,peer?.optString("os").orEmpty(),manual=peer==null))
    }
    Box(Modifier.fillMaxSize(),contentAlignment=Alignment.TopCenter){
        Column(Modifier.widthIn(max=500.dp).fillMaxWidth().verticalScroll(rememberScrollState())
            .imePadding().padding(top=18.dp,bottom=24.dp),verticalArrangement=Arrangement.spacedBy(16.dp)){
            Text("远程协助",style=MaterialTheme.typography.headlineSmall,fontWeight=FontWeight.SemiBold)
            Text("输入对方提供的设备 ID，连接前请确认已获得对方同意。",
                style=MaterialTheme.typography.bodyMedium,color=MaterialTheme.colorScheme.onSurfaceVariant)
            OutlinedTextField(draft,{draft=it},Modifier.fillMaxWidth(),singleLine=true,
                shape=RoundedCornerShape(14.dp),label={Text("远端设备 ID")},
                isError=draft.isNotBlank() && issue!=null,
                keyboardOptions=androidx.compose.foundation.text.KeyboardOptions(
                    keyboardType=androidx.compose.ui.text.input.KeyboardType.Ascii,
                    imeAction=androidx.compose.ui.text.input.ImeAction.Done),
                supportingText={Text(when{
                    draft.isBlank()->"可粘贴设备 ID"
                    issue!=null->issue
                    peer!=null->"我的设备  ·  "+peer.optString("name")
                    else->"临时连接不会添加到我的设备"
                })})
            if(peer?.hasCapability("view_only")!=true) Button({open(false)},Modifier.fillMaxWidth().height(50.dp),enabled=issue==null && !syncing,
                shape=RoundedCornerShape(14.dp)){Text("远程控制")}
            OutlinedButton({open(true)},Modifier.fillMaxWidth().height(50.dp),enabled=issue==null && !syncing,
                shape=RoundedCornerShape(14.dp)){Text("观看模式")}
            Text("观看模式只接收画面，不能操作远端。需要验证时，请在连接窗口输入远端密码。",
                style=MaterialTheme.typography.bodySmall,color=MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable private fun NavIcon(page:Int){
    val ink=LocalContentColor.current
    Canvas(Modifier.size(24.dp)){
        val u=size.minDimension/24f
        val stroke=androidx.compose.ui.graphics.drawscope.Stroke(1.8f*u,cap=androidx.compose.ui.graphics.StrokeCap.Round)
        fun p(x:Int,y:Int)=androidx.compose.ui.geometry.Offset(x*u,y*u)
        fun segment(x:Int,y:Int,a:Int,b:Int)=drawLine(ink,p(x,y),p(a,b),stroke.width,stroke.cap)
        when(page){
            0->{
                drawRoundRect(ink,p(2,4),androidx.compose.ui.geometry.Size(20*u,13*u),
                    androidx.compose.ui.geometry.CornerRadius(2*u),style=stroke)
                segment(12,17,12,20);segment(8,20,16,20)
            }
            1->{
                segment(3,8,20,8);segment(16,4,20,8);segment(16,12,20,8)
                segment(4,16,21,16);segment(8,12,4,16);segment(8,20,4,16)
            }
            else->{
                drawCircle(ink,4*u,p(12,7),style=stroke)
                drawArc(ink,180f,180f,false,p(4,14),androidx.compose.ui.geometry.Size(16*u,13*u),style=stroke)
            }
        }
    }
}

private enum class DeviceAction { Control, Watch, Files }

private val homeGutter = 20.dp

@Composable
private fun DeviceDirectory(
    peers: List<JSONObject>,
    localId: String,
    selectedId: String?,
    directoryStale: Boolean,
    choose: (JSONObject) -> Unit,
    detail: @Composable (Modifier) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val phoneList = rememberLazyListState()
    val tabletList = rememberLazyListState()
    val nameCounts = remember(peers) { peers.groupingBy { it.optString("name").trim() }.eachCount() }
    fun LazyListScope.devices(onSelect: (JSONObject) -> Unit) {
        item(key = "heading") {
            Text("全部设备", fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
        }
        items(peers, key = { "peer/" + it.getString("id") }) { peer ->
            val id = peer.getString("id")
            val selected = id == selectedId
            val online = peer.optBoolean("online")
            val cached = directoryStale && id != localId
            val status = when {
                cached && online -> "上次在线"
                cached -> "上次离线"
                online -> "在线"
                else -> "离线"
            }
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp))
                    .background(if (selected) MaterialTheme.colorScheme.primary.copy(alpha = .14f) else MaterialTheme.colorScheme.surface)
                    .selectable(selected = selected, enabled = id != localId, role = Role.RadioButton) { onSelect(peer) }
                    .padding(16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                val name = peer.getString("name")
                Column(Modifier.weight(1f)) {
                    Text(name, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    if (nameCounts.getValue(name.trim()) > 1) {
                        Text("ID $id", style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                Text(status, fontSize = 13.sp,
                    color = if (online && !cached) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val gap = 16.dp
        val wide = maxWidth + homeGutter * 2 >= 600.dp
        if (wide) {
            // Reveal the current peer when moving from the phone layout to two panes.
            LaunchedEffect(Unit) {
                val index = peers.indexOfFirst { it.optString("id") == selectedId }
                if (index >= 0) {
                    val visible = snapshotFlow { tabletList.layoutInfo.visibleItemsInfo }.first { it.isNotEmpty() }
                    if (visible.none { it.index == index + 1 }) tabletList.scrollToItem(index + 1)
                }
            }
            val coverHeight = minOf((maxWidth - gap) * .62f / 1.75f, (maxHeight - 126.dp).coerceAtLeast(120.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(gap)) {
                LazyColumn(Modifier.weight(.38f), state = tabletList, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    devices(choose)
                }
                key(selectedId) {
                    Column(Modifier.weight(.62f).verticalScroll(rememberScrollState())) {
                        detail(Modifier.height(coverHeight))
                    }
                }
            }
        } else {
            LazyColumn(Modifier.fillMaxSize(), state = phoneList, verticalArrangement = Arrangement.spacedBy(8.dp),
                contentPadding = PaddingValues(bottom = 12.dp)) {
                item(key = "detail") {
                    Column(Modifier.padding(bottom = 18.dp)) { key(selectedId) { detail(Modifier.aspectRatio(1.75f)) } }
                }
                devices { peer ->
                    choose(peer)
                    scope.launch { phoneList.animateScrollToItem(0) }
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable internal fun PreviewUpdateSettings(
    prepare: suspend (PreviewApk, Context, suspend (Int) -> Unit) -> java.io.File =
        { apk, context, progress -> apk.download(context, progress) },
    checkUpdate: () -> JSONObject = {
    Core.send(JSONObject().put("op", "preview_update"))
}) {
    val scope = rememberCoroutineScope()
    val links = androidx.compose.ui.platform.LocalUriHandler.current
    val context = androidx.compose.ui.platform.LocalContext.current
    val version = remember {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        "${info.versionName} (${info.longVersionCode})"
    }
    var checking by remember { mutableStateOf(false) }
    val statusPosition = remember { BringIntoViewRequester() }
    var revealCheckResult by remember { mutableStateOf(false) }
    var status by rememberSaveable { mutableStateOf("") }
    var url by rememberSaveable { mutableStateOf("") }
    val apk = remember(url) { PreviewApk.fromRelease(url) }
    var ready by remember(url) { mutableStateOf(apk?.cached(context) != null) }
    var transfer by remember { mutableStateOf<Job?>(null) }
    var percent by remember { mutableIntStateOf(-1) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text("DeskKite  $version", Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
        OutlinedButton(enabled = !checking && transfer == null, onClick = {
            if (!checking && transfer == null) {
                checking = true
                status = ""
                url = ""
                scope.launch {
                    try {
                        val result = withContext(Dispatchers.IO) { checkUpdate() }
                        status = result.optString("error").ifEmpty { result.getString("message") }
                        revealCheckResult = true
                        if (!result.isNull("release_url")) url = result.getString("release_url")
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        status = "更新检查失败，请重试"
                        revealCheckResult = true
                    } finally {
                        checking = false
                    }
                }
            }
        }) { Text(if (checking) "正在检查…" else "检查更新") }
    }
    if (status.isNotEmpty()) {
        Text(status, modifier = Modifier.bringIntoViewRequester(statusPosition)
            .semantics { liveRegion = LiveRegionMode.Polite }, style = MaterialTheme.typography.bodyMedium)
        LaunchedEffect(revealCheckResult) {
            if (revealCheckResult) {
                withFrameNanos { }
                statusPosition.bringIntoView()
                revealCheckResult = false
            }
        }
    }
    if (apk != null) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (transfer == null) Button(onClick = {
                if (transfer == null) {
                    percent = -1
                    transfer = scope.launch(start = CoroutineStart.LAZY) {
                        val request = coroutineContext.job
                        try {
                            if (ready) {
                                val intent = apk.installer(context)
                                context.startActivity(intent)
                                status = if (intent.action == android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES)
                                    "允许安装后，返回这里点「安装更新」" else "请在 Android 安装窗口确认"
                            } else {
                                status = "正在获取安装包"
                                prepare(apk, context) { p ->
                                    withContext(Dispatchers.Main.immediate) {
                                        if (transfer === request && request.isActive) percent = p
                                    }
                                }
                                request.ensureActive()
                                ready = true
                                status = "安装包已校验，可以安装"
                            }
                        } catch (cancelled: CancellationException) {
                            if (transfer === request) status = "已取消下载"
                            throw cancelled
                        } catch (failure: UpdateFailure) {
                            request.ensureActive()
                            ready = false
                            status = failure.message ?: "更新失败，请重试"
                        } catch (_: android.content.ActivityNotFoundException) {
                            request.ensureActive()
                            status = "系统安装器不可用"
                        } catch (_: Exception) {
                            request.ensureActive()
                            status = "更新失败，请检查网络、存储空间或系统安装权限后重试"
                        } finally {
                            if (transfer === request) {
                                transfer = null
                                percent = -1
                            }
                        }
                    }
                    transfer?.start()
                }
            }) { Text(if (ready) "安装更新" else "下载更新") }
            else if (!ready) {
                Text(if (percent < 0) "准备下载…" else "已下载 $percent%")
                val active = transfer
                TextButton(onClick = {
                    // A slow HTTP read can finish well after the user has retried.
                    if (active != null && transfer === active) {
                        transfer = null
                        percent = -1
                        status = "已取消下载"
                        active.cancel()
                    }
                }) { Text("取消下载") }
            } else Text("正在校验…")
        }
    }
    if (url.isNotEmpty()) TextButton(onClick = {
        try { links.openUri(url) } catch (_: Exception) {
            status = "找不到可打开 GitHub 的浏览器"
        }
    }) { Text("查看发行说明") }
}

@Composable
private fun DirectoryHeartbeat(token: String, discoverable: Boolean, busy: Boolean, sync: () -> Unit) {
    val manager = androidx.compose.ui.platform.LocalContext.current.applicationContext
        .getSystemService(ConnectivityManager::class.java)
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val syncing by rememberUpdatedState(busy)
    val refresh by rememberUpdatedState(sync)
    LaunchedEffect(token, discoverable, manager, lifecycle) {
        val wake = Channel<Unit>(Channel.CONFLATED)
        var stopped = false
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) stopped = true
            if (event == Lifecycle.Event.ON_START && stopped) {
                stopped = false
                wake.trySend(Unit)
            }
        }
        lifecycle.addObserver(observer)
        val callback = object : ConnectivityManager.NetworkCallback() {
            var current = try { manager?.activeNetwork } catch (_: SecurityException) { null }
            override fun onAvailable(network: Network) {
                if (network != current) wake.trySend(Unit)
                current = network
            }
            override fun onLost(network: Network) {
                if (current == network) current = null
            }
        }
        var registered = false
        try {
            if (manager != null) {
                try {
                    manager.registerDefaultNetworkCallback(callback)
                    registered = true
                } catch (_: SecurityException) { /* Periodic and foreground refresh still work. */ }
            }
            while (isActive) {
                while (syncing) delay(100)
                wake.tryReceive()
                refresh()
                val started = SystemClock.elapsedRealtime()
                withTimeoutOrNull(30_000L) { wake.receive() }
                // Foreground and network events often arrive together on wake.
                delay((2_000L - (SystemClock.elapsedRealtime() - started)).coerceAtLeast(0L))
            }
        } finally {
            if (registered) manager?.unregisterNetworkCallback(callback)
            lifecycle.removeObserver(observer)
            wake.close()
        }
    }
}

@Composable
internal fun PreviewTheme(dark: Boolean, content: @Composable () -> Unit) {
    val window = (androidx.compose.ui.platform.LocalContext.current as? ComponentActivity)?.window
    SideEffect {
        if (window != null) {
            val bars = androidx.core.view.WindowCompat.getInsetsController(window, window.decorView)
            bars.isAppearanceLightStatusBars = !dark
            bars.isAppearanceLightNavigationBars = !dark
        }
    }
    val colors = if (dark) darkColorScheme(primary = Color(0xff90b4ff), background = Color(0xff181a1e))
        else lightColorScheme(primary = Color(0xff3478f6), background = Color(0xfff5f7fa), surface = Color.White)
    MaterialTheme(colorScheme = colors, content = content)
}

@Composable internal fun Home(vault:Vault, syncDirectory:(JSONObject)->JSONObject=Core::send){
    val prefs=vault.prefs
    val who=remember{vault.identity()}
    val context=androidx.compose.ui.platform.LocalContext.current.applicationContext
    var deviceName by remember { mutableStateOf(systemDeviceName(context)) }
    DisposableEffect(context) {
        val resolver = context.contentResolver
        val observer = object : android.database.ContentObserver(android.os.Handler(android.os.Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) { deviceName = systemDeviceName(context) }
        }
        val registered = try {
            resolver.registerContentObserver(android.provider.Settings.Global.getUriFor(android.provider.Settings.Global.DEVICE_NAME), false, observer)
            true
        } catch (_: SecurityException) { false }
        deviceName = systemDeviceName(context)
        onDispose { if (registered) resolver.unregisterContentObserver(observer) }
    }

    var theme by remember {mutableIntStateOf(prefs.getInt("theme",0))}
    var direct by remember{mutableStateOf(SurfaceVideo.directLayer && prefs.getBoolean("direct-layer",false))}
    val dark=theme==2 || theme==0 && isSystemInDarkTheme()
    PreviewTheme(dark) {
        val scope=rememberCoroutineScope()
        var token by remember{mutableStateOf(vault.load())}
        var user by rememberSaveable{mutableStateOf("")}
        var reg by rememberSaveable{mutableStateOf(false)}
        var page by rememberSaveable{mutableIntStateOf(0)}
        // Bound uncompressed cover storage to eight 1200 × 480 thumbnails.
        val covers=remember(token){mutableStateMapOf<String,android.graphics.Bitmap>()}
        var peers by remember{mutableStateOf(listOf<JSONObject>())}
        var auth by remember{mutableStateOf(JSONObject())}
        var target by remember{mutableStateOf<Target?>(null)}
        var terminalPeer by remember{mutableStateOf<String?>(null)}
        var last by remember{mutableStateOf(prefs.getString("last",""))}
        var error by remember{mutableStateOf("")}
        var busy by remember{mutableStateOf(false)}
        var requestGeneration by remember{mutableIntStateOf(0)}
        // An empty successful directory differs from an unverified saved login.
        var syncFailed by remember{mutableStateOf(false)}
        val verified=auth.has("devices")
        val tablet=androidx.compose.ui.platform.LocalConfiguration.current.smallestScreenWidthDp>=600
        fun clearAccount(){
            AccountShare.stop()
            syncFailed=false
            covers.clear()
            vault.forgetAccount()
            terminalPeer=null;target=null;auth=JSONObject();token="";peers=emptyList();last=""
            user="";reg=false;page=2
        }
        fun submit(op:String, password:String="", invite:String=""){
            if(busy && op!="logout")return
            if(op=="logout" && token.isEmpty())return
            val generation=++requestGeneration
            busy=true;error=""
            deviceName=systemDeviceName(context)
            val body=directoryRequest(who,token,tablet,deviceName).put("op",op)
            if(op=="login"||op=="register"){
                body.put("user",user.trim()).put("password",password).put("invite",invite.trim())
            }
            // Retain the old token only in this revocation request, never in UI state.
            if(op=="logout")clearAccount()
            scope.launch{
                try{
                    val r=withContext(Dispatchers.IO){if(op=="sync")syncDirectory(body) else Core.send(body)}
                    if(generation!=requestGeneration)return@launch
                    if(op=="logout"){
                        if(r.has("error"))error="本机已退出，未能确认服务器已注销本次登录"
                    }else if(r.has("error")){
                        if(op=="sync")syncFailed=true else error=r.getString("error")
                        if(r.optString("error").contains("登录已失效")){
                            clearAccount()
                            error="登录已失效，请重新登录"
                        }
                    }else{
                        val t=r.getString("token")
                        val account=r.getString("user")
                        val rows=r.getJSONArray("devices")
                        val devices=List(rows.length()){rows.getJSONObject(it)}
                            .filter { it.optString("id").isNotBlank() && it.optString("id") != who.getString("id") }
                            .distinctBy { it.getString("id") }
                        if(token!=t)vault.save(t)
                        vault.coverStore.retain(t,devices.map{it.optString("id")}.toSet())
                        covers.keys.toList().filter { id->devices.none{it.optString("id")==id} }.forEach{covers.remove(it)}
                        auth=r;token=t;user=account;peers=devices
                        syncFailed=false
                        if(op!="sync")page=0
                    }
                }catch(e:CancellationException){throw e}
                catch(e:Exception){
                    if(generation!=requestGeneration)return@launch
                    if(op=="sync")syncFailed=true else error=if(op=="logout")"本机已退出，未能确认服务器已注销本次登录" else "同步失败，请检查网络或重新登录"}
                finally{if(generation==requestGeneration)busy=false}
            }
        }
        if (token.isNotEmpty()) {
            DirectoryHeartbeat(token, AccountShare.discoverable || MobileInbox.discoverable, busy) { submit("sync") }
        }
        val active=peers.find{it.optString("id")==last}?:peers.find{it.optBoolean("online")}?:peers.firstOrNull()
        val selectedId=active?.optString("id")
        LaunchedEffect(token,verified,selectedId){
            if(token.isBlank()){vault.coverStore.clear();return@LaunchedEffect}
            if(!verified || selectedId==null || selectedId in covers)return@LaunchedEffect
            val login=token
            val bitmap=vault.coverStore.load(login,selectedId)?:return@LaunchedEffect
            if(token==login && peers.any{it.optString("id")==selectedId} && selectedId !in covers){
                if(covers.size>=8)covers.remove(covers.keys.first())
                covers[selectedId]=bitmap
            }
        }
        fun choose(p:JSONObject){last=p.optString("id");prefs.edit().putString("last",last).apply()}
        val session=target
        terminalPeer?.let { id ->
            val current=verified && !syncFailed && token.isNotBlank() &&
                peers.any { it.optString("id")==id && terminalSupported(it) }
            TerminalSession(who,token,id,current,tablet,syncDirectory){terminalPeer=null}
            return@PreviewTheme
        }
        if(session!=null){
            Session(who,auth,session,direct=direct,syncDirectory=syncDirectory,onCover=if(!session.home || session.watch || session.manual || session.filesOnly) null else { bitmap,bytes ->
                if(target==session && peers.any{it.optString("id")==session.id}) {
                    if(session.id !in covers && covers.size>=8) covers.remove(covers.keys.first())
                    covers[session.id]=bitmap
                    vault.coverStore.store(token,session.id,bytes)
                }
            }){target=null}
            return@PreviewTheme
        }
        val disabled=if(active==null)"暂无其他设备" else hostUnavailable(active)
        val androidInbox = active?.optString("os") == "android"
        val filesDisabled = fileUnavailable(active, androidInbox)
        fun connect(action: DeviceAction){
            if(token.isEmpty()){page=2;return}
            val reason = if (action == DeviceAction.Files) filesDisabled else disabled
            if(active==null||reason!=null){error=reason.orEmpty();return}
            choose(active)
            val viewOnly = active.hasCapability("view_only")
            val sendingToPhone = action == DeviceAction.Files && androidInbox
            target=Target(active.getString("id"),active.getString("name"),action == DeviceAction.Watch || viewOnly || sendingToPhone,
                active.optString("os"),home=true,filesOnly=action == DeviceAction.Files)
        }
        Scaffold(bottomBar={
            NavigationBar(containerColor=MaterialTheme.colorScheme.surface){
                listOf("我的设备","远程协助","我的").forEachIndexed{i,t->
                    NavigationBarItem(selected=page==i,onClick={page=i;error=""},
                        colors=NavigationBarItemDefaults.colors(
                            selectedIconColor=MaterialTheme.colorScheme.primary,
                            selectedTextColor=MaterialTheme.colorScheme.primary,
                            indicatorColor=MaterialTheme.colorScheme.primary.copy(alpha=.12f)),
                        icon={
                        NavIcon(i)},label={Text(t)})
                }
            }
        }){insets->
            Column(Modifier.padding(insets).fillMaxSize().padding(horizontal=homeGutter)){
                Row(Modifier.fillMaxWidth().height(68.dp),verticalAlignment=Alignment.CenterVertically){
                    Image(painterResource(R.drawable.deskkite),null,Modifier.size(36.dp))
                    Spacer(Modifier.width(8.dp));Text("DeskKite",fontWeight=FontWeight.Bold,fontSize=22.sp)
                    Text("  2.0",color=MaterialTheme.colorScheme.primary)
                    Spacer(Modifier.weight(1f))
                    if(page != 2 && AccountShare.active) TextButton({AccountShare.stop()}){Text("停止共享")}
                    if(page != 2) StopShareAction()
                    if(token.isNotBlank())TextButton(enabled=!busy,onClick={submit("sync")}){Text("刷新")}
                }
                if(busy)LinearProgressIndicator(Modifier.fillMaxWidth())
                if(token.isNotBlank() && syncFailed && (verified || page!=0)){
                    Row(Modifier.fillMaxWidth().padding(vertical=4.dp),verticalAlignment=Alignment.CenterVertically){
                        Text(if(verified)"同步失败，显示上次的设备列表" else "设备列表同步失败",
                            Modifier.weight(1f),style=MaterialTheme.typography.bodyMedium,color=MaterialTheme.colorScheme.error)
                        TextButton({submit("sync")},enabled=!busy){Text("重试同步")}
                    }
                }
                if(error.isNotEmpty())Text(error,color=MaterialTheme.colorScheme.error,modifier=Modifier.padding(vertical=8.dp))
                if(page==1){
                    Assistance(who.getString("id"),peers,busy){target=it}
                }else if(page==2){
                    Column(Modifier.verticalScroll(rememberScrollState()),verticalArrangement=Arrangement.spacedBy(14.dp)){
                        Text(if(token.isNotEmpty())user else if(reg)"邀请注册" else "账号登录",fontSize=24.sp,fontWeight=FontWeight.SemiBold)
                        if(token.isEmpty()){
                            AccountForm(user, { user = it }, reg, { reg = !reg }, busy) { password, invite ->
                                submit(if (reg) "register" else "login", password, invite)
                            }
                        }else OutlinedButton({submit("logout")}){Text("退出登录")}
                        HorizontalDivider()
                        Text("预览版 ID    "+who.getString("id"))
                        if (!MobileInbox.active) AccountShareButton(token, verified, who, peers)
                        if (verified && token.isNotBlank() && Remote.available && !AccountShare.active && !AccountShare.pending && !localShareBusy)
                            MobileInboxControls(who, token)
                        if(!AccountShare.active && !AccountShare.pending && !MobileInbox.active) ShareCheck()
                        ShareNotificationAccess()
                        HorizontalDivider()
                        Text("外观",fontWeight=FontWeight.SemiBold)
                        Row(horizontalArrangement=Arrangement.spacedBy(6.dp)){
                            listOf("跟随系统","浅色","深色").forEachIndexed{i,t->FilterChip(theme==i,{theme=i;prefs.edit().putInt("theme",i).apply()},{Text(t)})}
                        }
                        if(SurfaceVideo.directLayer){
                            HorizontalDivider()
                            Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
                                Column(Modifier.weight(1f).padding(end=12.dp)){
                                    Text("独立显示层",fontWeight=FontWeight.SemiBold)
                                    Text("实验功能，下一次连接生效。画面异常时关闭此项，恢复默认显示。",style=MaterialTheme.typography.bodySmall,
                                        color=MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                                Switch(checked=direct,onCheckedChange={checked->
                                    direct=checked
                                    prefs.edit().putBoolean("direct-layer",checked).apply()
                                },modifier=Modifier.semantics{contentDescription="独立显示层"})
                            }
                        }
                        HorizontalDivider()
                        PreviewUpdateSettings()
                    }
                }else{
                    if(token.isNotBlank() && !verified){
                        val failed=syncFailed && !busy
                        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(top=44.dp),
                            horizontalAlignment=Alignment.CenterHorizontally,verticalArrangement=Arrangement.spacedBy(12.dp)){
                            Image(painterResource(R.drawable.deskkite),null,Modifier.size(54.dp))
                            Text(if(failed)"设备列表同步失败" else "正在同步设备",style=MaterialTheme.typography.titleLarge)
                            if(failed){
                                Text("请检查网络后重试，登录状态已保留。",style=MaterialTheme.typography.bodyMedium,
                                    color=MaterialTheme.colorScheme.onSurfaceVariant)
                                Button({submit("sync")}){Text("重试同步")}
                            }
                        }
                        return@Scaffold
                    }
                    val detail:@Composable (Modifier)->Unit={coverSize->
                        Text(active?.optString("name")?:"我的设备",fontSize=23.sp,fontWeight=FontWeight.SemiBold)
                        Spacer(Modifier.height(14.dp))
                        Box(Modifier.fillMaxWidth().then(coverSize).clip(RoundedCornerShape(16.dp)).clickable(enabled=token.isEmpty() || disabled==null){
                            connect(DeviceAction.Control)
                        }){
                            val preview=active?.let{covers[it.optString("id")]}
                            if(preview!=null)Image(preview.asImageBitmap(),"设备壁纸",Modifier.fillMaxSize(),contentScale=ContentScale.Crop)
                            else Image(painterResource(R.drawable.cover),null,Modifier.fillMaxSize(),contentScale=ContentScale.Crop)
                            Text(if(token.isEmpty())"登录以同步设备" else disabled ?: if(active?.hasCapability("view_only")==true) "点击观看共享画面" else "点击画面进入桌面",color=Color.White,
                                modifier=Modifier.align(Alignment.BottomCenter).padding(14.dp).background(Color(0x800c162b),RoundedCornerShape(32.dp)).padding(14.dp,7.dp))
                        }
                        Spacer(Modifier.height(12.dp))
                        if(token.isEmpty())Text("登录同一测试账号后，在这里查看你的电脑。",fontSize=14.sp)
                        else Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            Text(active?.optString("id").orEmpty(), fontSize = 14.sp)
                            @OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                if (active != null && (androidInbox || !active.hasCapability("view_only"))) {
                                    OutlinedButton({ connect(DeviceAction.Files) }, enabled = filesDisabled == null) {
                                        Text(if (androidInbox) "发送文件" else "文件传输")
                                    }
                                }
                                if(active!=null && verified && !syncFailed && terminalSupported(active)) {
                                    OutlinedButton({
                                        choose(active)
                                        terminalPeer=active.getString("id")
                                    },enabled=!busy && terminalAvailable()) {Text("远程终端")}
                                }
                                OutlinedButton({ connect(DeviceAction.Watch) }, enabled = disabled == null) { Text("观看模式") }
                            }
                        }
                    }
                    val local = remember(who, deviceName) {
                        JSONObject(who.toString()).put("name", deviceName + " · 本机").put("online", true)
                    }
                    DeviceDirectory(peers + local, who.getString("id"), selectedId, syncFailed, ::choose, detail)
                }
            }
        }
    }
}
