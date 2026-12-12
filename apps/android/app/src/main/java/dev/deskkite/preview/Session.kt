package dev.deskkite.preview

import android.graphics.Bitmap
import android.view.TextureView
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.stateDescription
import kotlin.math.roundToInt
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.key.onPreviewKeyEvent
import android.view.KeyEvent as PhysicalKey
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.graphics.*
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import org.json.*
import java.nio.ByteBuffer
import java.nio.ByteOrder

// Only a confirmed user selection survives an interrupted attempt. A matching
// inventory is not a picture: another transport failure can still happen.
internal class DisplayRecovery {
    private var saved: Pair<JSONArray, Int>? = null

    fun rememberScreen(screens: JSONArray, index: Int) {
        saved = screens to index
    }

    fun clear() { saved = null }

    fun target(screens: JSONArray): Int? {
        val (previous, index) = saved ?: return null
        val match = Core.send(JSONObject().put("op", "restore_display")
            .put("before", previous).put("selected", index).put("after", screens))
        val next = match.optInt("index", -1)
        if (next in 0 until screens.length()) return next
        clear()
        return null
    }

    fun accept(selected: Int, incoming: Int): Boolean {
        if (selected < 0) return saved == null
        if (selected != incoming) return false
        clear()
        return true
    }
}

object Remote {
    val available by lazy { runCatching { System.loadLibrary("dk_engine") }.isSuccess }
    external fun inboxPeer(): String
    external fun accountViewers(): String
    external fun accountHostRegistered(): Boolean
    external fun write(json:String):Int
    external fun read(kind:Int):ByteArray?
    fun send(op:String, text:String="", extra:JSONObject=JSONObject()) =
        available && write(extra.put("op",op).put("text",text).toString())==0
    fun start(root:String,id:String,auth:JSONObject,target:String,watch:Boolean,cover:Boolean=false,sendToInbox:Boolean=false,relayOnce:Boolean=false):Boolean {
        if (!send("init",id,JSONObject().put("root",root))) return false
        if (!send("auth","",JSONObject(auth.toString()))) return false
        if (send("connect",target,JSONObject().put("view",watch || sendToInbox).put("cover",cover && !watch && !sendToInbox).put("send_to_inbox",sendToInbox).put("relay_once",relayOnce))) return true
        send("auth")
        return false
    }
    fun stop(){send("close");send("auth");pictures.clear()}
    fun mouse(type:String,button:String="",x:Int=0,y:Int=0,metaState:Int=0):Boolean {
        val data=JSONObject().put("type",type).put("buttons",button)
            .put("x",x.toString()).put("y",y.toString())
        if(metaState and PhysicalKey.META_CTRL_ON != 0)data.put("ctrl","1")
        if(metaState and PhysicalKey.META_SHIFT_ON != 0)data.put("shift","1")
        if(metaState and PhysicalKey.META_ALT_ON != 0)data.put("alt","1")
        if(metaState and PhysicalKey.META_META_ON != 0)data.put("command","1")
        return send("mouse","",JSONObject().put("data",data))
    }
    private external fun copyPicture(buffer: ByteBuffer): Int
    private val pictures = BitmapFrameReader(::copyPicture)
    fun frame() = pictures.next()
}

internal class BitmapFrameReader(private val copy: (ByteBuffer) -> Int) {
    private val headerSize = 12
    private val maxSize = headerSize + 128 * 1024 * 1024
    private var buffer: ByteBuffer? = null

    @Synchronized fun clear() { buffer = null }

    @Synchronized fun next(): Pair<Bitmap, Int>? {
        var dest = buffer ?: allocate(headerSize)
        dest.clear()
        var size = copy(dest)
        if (size > dest.capacity() && size <= maxSize) {
            dest = allocate(size)
            size = copy(dest)
        }
        // A display switch can replace the pending picture between the two calls.
        if (size !in headerSize..dest.capacity()) return null
        dest.position(0)
        dest.limit(size)
        val width = dest.int
        val height = dest.int
        val display = dest.int
        if (width !in 1..16384 || height !in 1..16384 ||
            width.toLong() * height * 4 != dest.remaining().toLong()) return null
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        bitmap.copyPixelsFromBuffer(dest)
        return bitmap to display
    }

    private fun allocate(size: Int) =
        ByteBuffer.allocateDirect(size).order(ByteOrder.nativeOrder()).also { buffer = it }
}

data class Target(val id:String,val name:String,val watch:Boolean,val os:String="",val manual:Boolean=false,val home:Boolean=false,val filesOnly:Boolean=false) {
    val sendToInbox get() = filesOnly && home && !manual && os == "android"
}

fun pointer(p:Offset,w:Int,h:Int,fw:Int,fh:Int,zoom:Float,pan:Offset):Pair<Int,Int>? {
    if(minOf(w,h,fw,fh)<=0 || zoom<1f)return null
    val k=minOf(w.toFloat()/fw,h.toFloat()/fh)*zoom
    val x=(p.x-w/2f-pan.x)/k+fw/2f
    val y=(p.y-h/2f-pan.y)/k+fh/2f
    return if(x>=0 && x<fw && y>=0 && y<fh)x.toInt() to y.toInt() else null
}

// Video pixels may cover more desktop pixels when the stream is downscaled.
// Preserve both screen edges and add the virtual desktop origin only once.
internal data class InputDisplay(val x: Int, val y: Int, val width: Int, val height: Int) {
    fun fromFrame(px: Int, py: Int, frameWidth: Int, frameHeight: Int): Pair<Int, Int>? {
        fun axis(pixel: Int, frame: Int, length: Int, origin: Int): Int? {
            if (pixel !in 0 until frame || length <= 0) return null
            val last = frame.toLong() - 1
            val local = if (last == 0L) 0L else (pixel.toLong() * (length - 1) + last / 2) / last
            val absolute = origin + local
            return absolute.takeIf { it in Int.MIN_VALUE.toLong()..Int.MAX_VALUE.toLong() }?.toInt()
        }
        return (axis(px, frameWidth, width, x) ?: return null) to
            (axis(py, frameHeight, height, y) ?: return null)
    }
}

private val keypadNavigation = listOf(
    "VK_INSERT", "VK_END", "VK_DOWN", "VK_NEXT", "VK_LEFT",
    "VK_CLEAR", "VK_RIGHT", "VK_HOME", "VK_UP", "VK_PRIOR"
)

private fun remoteKey(e:PhysicalKey, windowsTarget: Boolean):String? =
    when(e.keyCode){
        in PhysicalKey.KEYCODE_NUMPAD_0..PhysicalKey.KEYCODE_NUMPAD_9 -> {
            val digit = e.keyCode - PhysicalKey.KEYCODE_NUMPAD_0
            if (e.isNumLockOn) digit.toString() else keypadNavigation[digit]
        }
        PhysicalKey.KEYCODE_NUMPAD_DOT -> if (e.isNumLockOn) {
            // Keep the decimal separator selected by the keyboard layout.
            e.getUnicodeChar(PhysicalKey.META_NUM_LOCK_ON).takeIf { it == '.'.code || it == ','.code }
                ?.toChar()?.toString() ?: "."
        } else "VK_DELETE"
        PhysicalKey.KEYCODE_MOVE_HOME->"VK_HOME"
        PhysicalKey.KEYCODE_MOVE_END->"VK_END"
        PhysicalKey.KEYCODE_PAGE_UP->"VK_PRIOR"
        PhysicalKey.KEYCODE_PAGE_DOWN->"VK_NEXT"
        PhysicalKey.KEYCODE_INSERT->"VK_INSERT"
        in PhysicalKey.KEYCODE_F1..PhysicalKey.KEYCODE_F12->"VK_F${e.keyCode-PhysicalKey.KEYCODE_F1+1}"
        PhysicalKey.KEYCODE_DEL->"VK_BACK"
        PhysicalKey.KEYCODE_FORWARD_DEL->"VK_DELETE"
        PhysicalKey.KEYCODE_ENTER,PhysicalKey.KEYCODE_NUMPAD_ENTER->"VK_RETURN"
        PhysicalKey.KEYCODE_TAB->"VK_TAB"
        PhysicalKey.KEYCODE_ESCAPE->"VK_ESCAPE"
        PhysicalKey.KEYCODE_DPAD_LEFT->"VK_LEFT"
        PhysicalKey.KEYCODE_DPAD_RIGHT->"VK_RIGHT"
        PhysicalKey.KEYCODE_DPAD_UP->"VK_UP"
        PhysicalKey.KEYCODE_DPAD_DOWN->"VK_DOWN"
        else -> {
            // Windows legacy input inserts plain text literally. Shortcuts use the base key.
            val characterModifiers = if (windowsTarget && !e.isCtrlPressed && !e.isAltPressed && !e.isMetaPressed) {
                e.metaState and (PhysicalKey.META_SHIFT_MASK or PhysicalKey.META_CAPS_LOCK_ON)
            } else 0
            e.getUnicodeChar(characterModifiers).takeIf { it in 32..126 }?.toChar()?.toString()
        }
    }

// Match releases by physical key, even if the keyboard layout or modifiers change.
// A repeat arriving after focus loss must not reopen a key on the new screen.
internal class KeyboardState(private val send:(String,JSONObject)->Boolean){
    private data class KeyPress(val key:String,val ctrl:Boolean,val shift:Boolean,val alt:Boolean,val cmd:Boolean){
        fun args(down:Boolean)=JSONObject().put("down",down).put("ctrl",ctrl)
            .put("shift",shift).put("alt",alt).put("cmd",cmd)
    }
    var windowsTarget = false
    private val held=linkedMapOf<Pair<Int,Int>,KeyPress>()
    fun event(e:PhysicalKey):Boolean {
        val id=e.deviceId to e.keyCode
        val down=e.action==PhysicalKey.ACTION_DOWN
        if(!down && e.action!=PhysicalKey.ACTION_UP)return false
        val press=held[id] ?: if(down && e.repeatCount==0)KeyPress(remoteKey(e, windowsTarget) ?: return false,
            e.isCtrlPressed,e.isShiftPressed,e.isAltPressed,e.isMetaPressed) else return false
        val ok=send(press.key,press.args(down))
        if(ok && down)held[id]=press
        if(ok && !down)held.remove(id)
        return ok
    }
    fun forget() = held.clear()
    fun release(){
        held.values.toList().asReversed().forEach{send(it.key,it.args(false))}
        held.clear()
    }
}

internal fun Modifier.sessionKeyboard(
    focus: FocusRequester,
    keyboard: KeyboardState,
    enabled: Boolean
): Modifier = focusRequester(focus)
    .onFocusChanged { if (!it.isFocused) keyboard.release() }
    .onPreviewKeyEvent { enabled && keyboard.event(it.nativeKeyEvent) }
    .focusable(enabled = enabled)
    .pointerInput(focus, enabled) {
        if (!enabled) return@pointerInput
        awaitPointerEventScope {
            while (true) {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                if (event.changes.any { it.pressed && !it.previousPressed }) focus.requestFocus()
            }
        }
    }

internal fun decodeCover(encoded:String):Pair<Bitmap,ByteArray>? {
    if(encoded.length !in 1..349528)return null
    val data=try{android.util.Base64.decode(encoded,android.util.Base64.NO_WRAP)}catch(_:IllegalArgumentException){return null}
    return decodeCover(data)?.let{it to data}
}

internal fun decodeCover(data:ByteArray):Bitmap? {
    if(data.size !in 1..262144)return null
    val bounds=android.graphics.BitmapFactory.Options().apply{inJustDecodeBounds=true}
    android.graphics.BitmapFactory.decodeByteArray(data,0,data.size,bounds)
    if(bounds.outWidth!=1200 || bounds.outHeight!=480 || bounds.outMimeType!="image/jpeg")return null
    return android.graphics.BitmapFactory.decodeByteArray(data,0,data.size)
}

internal enum class PictureWait { WAIT, RETRY_DECODER, TIMEOUT }

internal fun pictureWait(now:Long, since:Long, waiting:Boolean, software:Boolean,
                         decoderFailed:Boolean, firstPacketAt:Long?):PictureWait {
    val timedOut=waiting && now-since>=35000
    val decoderStalled=waiting && firstPacketAt!=null && (now-firstPacketAt>=12000 || timedOut)
    if(!software && (decoderFailed || decoderStalled))return PictureWait.RETRY_DECODER
    return if(timedOut) PictureWait.TIMEOUT else PictureWait.WAIT
}

private enum class SessionMenu { Controls, Displays }

@Composable fun Session(who:JSONObject,auth:JSONObject,t:Target,testMediaCodec:Boolean=false,direct:Boolean=false,onCover:((Bitmap,ByteArray)->Unit)?=null,syncDirectory:(JSONObject)->JSONObject=Core::send,back:()->Unit){
    var viewSession by remember(t) { mutableStateOf(t.watch || t.sendToInbox) }
    var usedDesktopPassword by remember(t) { mutableStateOf(false) }
    var previouslyConnected by remember(t) { mutableStateOf(false) }
    var retriedAccountHandshake by remember(t) { mutableStateOf(false) }
    val root=LocalContext.current.filesDir.absolutePath
    val hostView=LocalView.current
    val tablet=androidx.compose.ui.platform.LocalConfiguration.current.smallestScreenWidthDp>=600
    var frame by remember{mutableStateOf<Bitmap?>(null)}
    var surfaceFrame by remember{mutableStateOf<SurfaceVideo.Picture?>(null)}
    var forceSoftware by remember(t){mutableStateOf(false)}
    var switching by remember(t){mutableIntStateOf(-1)}
    val displayRecovery = remember(t) { DisplayRecovery() }
    var selectedDisplay by remember(t){mutableIntStateOf(-1)}
    var switchTime by remember(t){mutableLongStateOf(0L)}
    val hasPicture=switching<0 && (frame!=null || surfaceFrame!=null)
    var attempt by remember(t){mutableIntStateOf(0)}
    var relayOnce by remember(t){mutableStateOf(false)}
    var filePeerReady by remember(t,attempt){mutableStateOf(false)}
    var remoteInput by remember(t,attempt){mutableStateOf(true)}
    var curtainAvailable by remember(t,attempt){mutableStateOf(false)}
    var curtain by remember(t,attempt){mutableStateOf(CurtainPhase.Ready)}
    CurtainTimeout(curtain) { curtain=CurtainPhase.Unknown }
    var inputRevision by remember(t,attempt){mutableLongStateOf(0)}
    var resumeInput by remember(t,attempt){mutableStateOf(false)}
    LaunchedEffect(t,attempt,inputRevision){
        if(resumeInput && !viewSession && inputRevision>0) {
            remoteInput=Remote.send("input_resume","",JSONObject().put("revision",inputRevision))
        }
    }
    val watchOnly by remember(t,attempt){derivedStateOf { viewSession || !remoteInput }}
    var index by remember(t,attempt){mutableIntStateOf(0)}
    var screens by remember{mutableStateOf(JSONArray())}
    var status by remember{mutableStateOf("正在建立加密连接…")}
    val bitmapPaints=remember(t,attempt,index,switching,surfaceFrame!=null,frame?.width,frame?.height){BitmapPaints()}
    var stats by remember(t,attempt){mutableStateOf(LinkStats())}
    var tuning by remember(t,attempt,index){mutableStateOf(false)}
    var rateRequest by remember(t,attempt){mutableStateOf<RateRequest?>(null)}
    fun restoreBitrate(display:Int,width:Int,height:Int) {
        val previous=rateRequest ?: return
        rateRequest=previous.forFrame(display,width,height) { it.submit() }
    }
    var fpsRequest by remember(t,attempt){mutableStateOf<Int?>(null)}
    var details by remember(t,attempt,index){mutableStateOf(false)}
    var macShortcuts by remember(t,attempt){mutableStateOf(t.os=="macos")}
    var ask by remember{mutableStateOf(false)}
    var input by remember{mutableStateOf(false)}
    var quit by remember{mutableStateOf(false)}
    var activeMenu by remember(t, attempt) { mutableStateOf<SessionMenu?>(null) }
    val menu = activeMenu != null
    var menuScroll by remember { mutableStateOf(ScrollState(0)) }
    fun openControls() {
        menuScroll = ScrollState(0)
        activeMenu = SessionMenu.Controls
    }
    var failed by remember{mutableStateOf(false)}
    val appContext=LocalContext.current.applicationContext
    val files=remember(t,attempt){FilePanel(appContext)}
    var interruptedFileNote by remember(t) { mutableStateOf<String?>(null) }
    val allowFiles=t.home && !t.manual && (t.sendToInbox || !watchOnly && (onCover!=null || t.filesOnly))
    DisposableEffect(files){onDispose{files.close()}}
    var clipPanel by remember(t,attempt){mutableStateOf(false)}
    var clipEnabled by remember(t,attempt){mutableStateOf(false)}
    var clipIncoming by remember(t,attempt){mutableStateOf<String?>(null)}
    var clipNote by remember(t,attempt){mutableStateOf("")}
    val cm=LocalContext.current.getSystemService(android.content.ClipboardManager::class.java)
    val autoBoard=LocalAutoBoard.current ?: remember(cm){cm?.let(::SystemAutoBoard)}
    val lifecycle=androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    var autoClip by remember(t,attempt){mutableStateOf<ClipWindow?>(null)}
    fun resetClip(){autoClip=null;clipEnabled=false;clipIncoming=null;clipNote=""}
    fun stopAuto(){
        if(autoClip==null)return
        resetClip()
        Remote.send("clip_enable","",JSONObject().put("enabled",false))
        clipNote="自动同步已停止"
    }
    DisposableEffect(autoClip,lifecycle,autoBoard){
        val active=autoClip
        var unsubscribe:(()->Unit)?=null
        fun detach(){
            val cancel=unsubscribe
            unsubscribe=null
            runCatching{cancel?.invoke()}
        }
        val observer=androidx.lifecycle.LifecycleEventObserver { _,event->
            if(event==androidx.lifecycle.Lifecycle.Event.ON_PAUSE && active===autoClip){
                detach()
                stopAuto()
            }
        }
        if(active!=null){
            lifecycle.addObserver(observer)
            if(lifecycle.currentState!=androidx.lifecycle.Lifecycle.State.RESUMED)stopAuto()
            else runCatching{
                val board=requireNotNull(autoBoard)
                unsubscribe=board.listen {
                    if(active===autoClip && lifecycle.currentState==androidx.lifecycle.Lifecycle.State.RESUMED){
                        runCatching{
                            board.readChange(active)?.let{
                                check(Remote.send("clip_send",it))
                                clipNote="本机文字已提交发送"
                            }
                        }.onFailure{stopAuto()}
                    }
                }
            }.onFailure{stopAuto()}
        }
        onDispose{
            lifecycle.removeObserver(observer)
            detach()
        }
    }
    LaunchedEffect(quit,ask,failed,hasPicture){
        if(quit || ask || failed || !hasPicture)stopAuto()
    }
    var shortcuts by remember(t,attempt){mutableStateOf(false)}
    var dragOnce by remember(t,attempt,index){mutableStateOf(false)}
    LaunchedEffect(menu,ask,input,quit,failed,shortcuts,details,tuning,clipPanel,files.visible){
        if(menu || ask || input || quit || failed || shortcuts || details || tuning || clipPanel || files.visible)dragOnce=false
    }
    var pad by remember(t){mutableStateOf(false)}
    var zoom by remember(index){mutableFloatStateOf(1f)}
    var panFraction by remember(t,attempt,index){mutableStateOf(Offset.Zero)}
    var fullscreen by remember(t){mutableStateOf(false)}
    val dockPosition = remember(t, attempt) { SessionDockPosition() }
    var tucked by remember(t,attempt,fullscreen){mutableStateOf(false)}
    // A paused Activity can stop drawing before Compose disposes focus effects.
    // Close the input gate synchronously, leaving only releases through.
    var resumed by remember(lifecycle){mutableStateOf(false)}
    val buttons = remember(t,attempt,lifecycle) {
        SessionPointer(sendModifier = { key, down, mask ->
            (!down || resumed && !watchOnly) && Remote.send("key",key,JSONObject()
                .put("down",down).put("ctrl",mask and PhysicalKey.META_CTRL_ON != 0)
                .put("shift",mask and PhysicalKey.META_SHIFT_ON != 0)
                .put("alt",mask and PhysicalKey.META_ALT_ON != 0)
                .put("cmd",mask and PhysicalKey.META_META_ON != 0))
        }) { type,button,x,y,meta ->
            (type=="up" || resumed && !watchOnly) && Remote.mouse(type,button,x,y,meta)
        }.apply { windowsDrag = t.os.equals("windows",true) }
    }
    var viewport by remember(t){mutableStateOf(IntSize.Zero)}
    val keyboard=remember(t,attempt,lifecycle){KeyboardState{key,args->
        (!args.getBoolean("down") || resumed && !watchOnly) && Remote.send("key",key,args)
    }.apply { windowsTarget = t.os.equals("windows", true) }}
    DisposableEffect(lifecycle,buttons,keyboard){
        val observer=androidx.lifecycle.LifecycleEventObserver { _,event->
            when(event){
                androidx.lifecycle.Lifecycle.Event.ON_RESUME -> resumed=true
                androidx.lifecycle.Lifecycle.Event.ON_PAUSE -> {
                    resumed=false
                    dragOnce=false
                    buttons.release()
                    keyboard.release()
                }
                else -> Unit
            }
        }
        lifecycle.addObserver(observer)
        onDispose{lifecycle.removeObserver(observer)}
    }
    ImmersiveSession(fullscreen)
    if(hasPicture && !failed)fpsRequest?.let{SessionRefreshRate(it)}
    BackHandler {
        when {
            menu -> activeMenu=null
            dragOnce -> dragOnce=false
            fullscreen -> fullscreen=false
            else -> quit=true
        }
    }
    LaunchedEffect(t,attempt){
        failed=false;ask=false;frame=null;selectedDisplay=-1;switching=-1;zoom=1f;panFraction=Offset.Zero;screens=JSONArray();stats=LinkStats();details=false;tuning=false;status="正在建立加密连接…"
        // Retry only the original account device. Never select another online device
        // or fall back to password authentication from a stale directory snapshot.
        // A manually entered ID outside the directory never receives account credentials.
        var verified=if(t.manual)JSONObject() else auth
        if((attempt>0 || t.filesOnly) && !t.manual){
            status="正在核对设备状态…"
            val req=directoryRequest(who,auth.optString("token"),tablet,systemDeviceName(appContext))
            verified=try{withContext(Dispatchers.IO){syncDirectory(req)}}
            catch(e:CancellationException){throw e}
            catch(_:Exception){failed=true;status="无法同步设备，请检查网络后重试";return@LaunchedEffect}
            val devices=verified.optJSONArray("devices")
            val peer = devices?.let { rows -> (0 until rows.length()).asSequence()
                .mapNotNull { rows.optJSONObject(it) }.firstOrNull { it.optString("id")==t.id } }
            val reason=when{
                verified.has("error")->verified.optString("error").ifBlank{"同步失败，请稍后重试"}
                devices==null->"无法核对设备，请稍后重试"
                t.filesOnly->fileUnavailable(peer,t.sendToInbox)
                else->hostUnavailable(peer)
            }
            if(reason!=null){failed=true;status=reason;return@LaunchedEffect}
            if(peer?.hasCapability("view_only")==true) viewSession=true
            status="正在建立加密连接…"
        }
        if (t.filesOnly && (!t.home || t.manual || watchOnly && !t.sendToInbox)) {
            status="此设备当前不支持文件传输"
            failed=true
            return@LaunchedEffect
        }
        if(Remote.available && !t.filesOnly){
            withTimeoutOrNull(1200L){while(!SurfaceVideo.ready)delay(20)}
            withContext(Dispatchers.Default){SurfaceVideo.begin(!forceSoftware,testMediaCodec)}
        }
        val accountTools=t.home && !t.manual && !watchOnly && (onCover!=null || t.filesOnly)
        val requestCover=accountTools && !t.filesOnly
        var coverDue=Long.MAX_VALUE
        val requestedRelay=relayOnce
        var setupStart:Long?=android.os.SystemClock.elapsedRealtime()
        if(!Remote.start(root,who.getString("id"),verified,t.id,viewSession,accountTools,t.sendToInbox,requestedRelay)){
            SurfaceVideo.stop();status="远控核心启动失败";failed=true;return@LaunchedEffect
        }
        try{
            if(accountTools || t.sendToInbox)launch{files.listen()}
            var since=android.os.SystemClock.elapsedRealtime()
            var peerReady=false
            val bitmapPacer=BitmapPollClock()
            var displayRate=60f
            var refreshCheckedAt=System.nanoTime()-1_000_000_000L
            while(isActive){
                var reconnectAccount = false
                val pollStart=System.nanoTime()
                if(pollStart-refreshCheckedAt>=1_000_000_000L){
                    displayRate=hostView.display?.refreshRate?.takeIf{it in 24f..360f} ?: 60f
                    SurfaceVideo.periodNs=(1e9/displayRate).toLong()
                    refreshCheckedAt=pollStart
                }
                Remote.read(1)?.let{data->
                    val m=JSONObject(String(data))
                    when(m.optString("name")){
                        "msgbox"->{
                            val type=m.optString("type")
                            if (t.sendToInbox) {
                                if (type != "success") {
                                    status = Core.send(JSONObject().put("op","interruption").put("kind",type)
                                        .put("detail",m.optString("text"))).opt("message") as? String
                                        ?: "文件连接已结束，请确认对方已开启接收文件后重试"
                                    failed = true
                                }
                                return@let
                            }
                            val wantsDesktopPassword = type == "input-password" || type == "re-input-password"
                            if (wantsDesktopPassword && !t.manual && (t.filesOnly || (previouslyConnected && !usedDesktopPassword && attempt > 0))) {
                                // A new connection must verify the same account device again.
                                // Leave system login, 2FA and manual-ID prompts to their own flows.
                                if (retriedAccountHandshake) {
                                    failed = true
                                    status = "同账号验证未通过，请确认两端账号后重试"
                                } else {
                                    retriedAccountHandshake = true
                                    reconnectAccount = true
                                }
                                return@let
                            }
                            ask=type.contains("password")||type.contains("re-input")
                            if(ask)input=false
                            val diagnosis=Core.send(JSONObject().put("op","interruption")
                                .put("kind",type).put("detail",m.optString("text")))
                            failed=!diagnosis.isNull("message")
                            if(failed)status=diagnosis.getString("message")
                            else if(!peerReady && type=="wait-accept")status="等待远端接受连接…"
                        }
                        "clip_off"->{resetClip();clipNote="远端已限制剪贴板或键鼠权限"}
                        "curtain" -> if(requestCover && !watchOnly && curtainAvailable) {
                            curtain=curtain.received(m.optString("state"))
                        }
                        "input_permission"->{
                            curtain=CurtainPhase.Ready
                            remoteInput=false
                            clipPanel=false
                            resetClip()
                            files.revoked(closePanel=true)
                            buttons.forget()
                            keyboard.forget()
                            input=false
                            shortcuts=false
                            dragOnce=false
                            inputRevision=m.getLong("revision")
                            resumeInput=m.optBoolean("allowed")
                        }
                        "file_off"->files.revoked()
                        "clip_text"->if(clipEnabled && requestCover){
                            val text=(m.opt("text") as? String)?.takeIf(::validClip)
                            val active=autoClip
                            if(active==null){
                                clipIncoming=text
                                clipNote=if(text!=null)"已收到远端文字" else "远端内容为空、过长或不是纯文字"
                            }else if(text!=null && lifecycle.currentState==androidx.lifecycle.Lifecycle.State.RESUMED){
                                runCatching{
                                    clipNote=if(requireNotNull(autoBoard).writeIfCurrent(active,text))
                                        "远端文字已同步到本机" else "保留了本机刚复制的内容"
                                }.onFailure{stopAuto()}
                            }
                        }
                        "wallpaper"->if(requestCover && coverDue!=Long.MAX_VALUE){
                            val jpeg=m.optString("jpeg")
                            withContext(Dispatchers.Default){decodeCover(jpeg)}?.let{onCover?.invoke(it.first,it.second)}
                        }
                        "inbox_ready" -> if (t.sendToInbox && !peerReady) {
                            peerReady = true
                            filePeerReady = true
                            interruptedFileNote = null
                            status = "已连接到对方手机"
                            files.open()
                        }
                        "peer_info","sync_peer_info"->{
                            if (t.sendToInbox) return@let
                            if (!peerReady) {
                                if (m.optString("name") == "peer_info") previouslyConnected = true
                                interruptedFileNote = null
                                peerReady=true
                                since=android.os.SystemClock.elapsedRealtime()
                                if (t.filesOnly) {
                                    filePeerReady=true
                                    status="正在打开文件传输…"
                                    if (!watchOnly && inputRevision==0L) files.open()
                                } else status="已连接，正在等待第一帧…"
                            }
                            if(m.optString("name")=="peer_info") {
                                stats=stats.peerInfo(m)
                                curtainAvailable=requestCover && curtainSupported(m)
                                curtain=CurtainPhase.Ready
                            }
                            if(requestCover && m.optString("name")=="peer_info" && runCatching{
                                JSONObject(m.optString("platform_additions")).optInt("deskkite_wallpaper_preview")==1
                            }.getOrDefault(false))coverDue=0L
                            val platform = m.optString("platform")
                            if (platform.isNotBlank()) {
                                macShortcuts = platform.equals("Mac OS",true) || platform.equals("macos",true)
                                buttons.windowsDrag = platform.equals("Windows",true)
                                keyboard.windowsTarget = buttons.windowsDrag
                            }
                            val updated=runCatching{JSONArray(m.optString("displays"))}.getOrDefault(JSONArray())
                            val active=if(selectedDisplay>=0) selectedDisplay else if(frame!=null || surfaceFrame!=null) index else -1
                            if(active>=0 && Core.send(JSONObject().put("op","display_replaced")
                                .put("before",screens).put("after",updated).put("selected",active)).optBoolean("replaced",true)){
                                failed=true
                                displayRecovery.clear()
                                status="所选显示屏已断开或被替换，请重新连接"
                                return@let
                            }
                            screens=updated
                            if (m.optString("name") == "peer_info" && selectedDisplay < 0) {
                                displayRecovery.target(updated)?.let { target ->
                                    if (target != m.optInt("current_display", -1) &&
                                        !Remote.send("display", "", JSONObject().put("index", target))) {
                                        failed = true
                                        status = "无法恢复先前的显示屏，请重新连接"
                                    } else {
                                        selectedDisplay = target
                                        SurfaceVideo.selectDisplay(target)
                                        switchTime = android.os.SystemClock.elapsedRealtime()
                                        switching = target
                                        status = "正在恢复显示屏 ${target + 1}…"
                                    }
                                }
                            }
                            ask=false
                        }
                        "connection_ready"->{
                            curtainAvailable=false
                            curtain=CurtainPhase.Ready
                            resetClip()
                            stats=LinkStats.connected(m,requestedRelay,setupStart?.let { android.os.SystemClock.elapsedRealtime()-it })
                            setupStart=null
                            if (!ask && !failed && !peerReady && frame==null && surfaceFrame==null) status=if (t.sendToInbox) "正在确认对方可接收文件…" else "连接已建立，正在等待远端画面…"
                        }
                        "update_quality_status"->{
                            if(switching<0)stats=stats.merge(m,index,android.os.SystemClock.elapsedRealtime())
                        }
                    }
                }
                if (reconnectAccount) {
                    attempt++
                    break
                }
                if(failed)break
                if (t.filesOnly) {
                    val now = android.os.SystemClock.elapsedRealtime()
                    if (ask) since = now
                    if (!peerReady && !ask && now - since >= 35000) {
                        failed = true
                        status = "连接超时，请检查两端网络后重试"
                        break
                    }
                    delay(35)
                    continue
                }
                val pollBitmap=bitmapPacer.due(pollStart)
                val next=if(pollBitmap)withContext(Dispatchers.Default){Remote.frame()} else null
                if(next!=null){
                    if(displayRecovery.accept(selectedDisplay, next.second)){
                        restoreBitrate(next.second,next.first.width,next.first.height)
                        frame=next.first;surfaceFrame=null;index=next.second;ask=false;switching=-1
                    }
                }else SurfaceVideo.visible?.let{
                    if(displayRecovery.accept(selectedDisplay, it.display)){
                        restoreBitrate(it.display,it.width,it.height)
                        surfaceFrame=it;frame=null;index=it.display;ask=false;switching=-1
                    }
                }
                if((frame!=null || surfaceFrame!=null) && android.os.SystemClock.elapsedRealtime()>=coverDue){
                    coverDue=if(Remote.send("wallpaper"))android.os.SystemClock.elapsedRealtime()+30000L else Long.MAX_VALUE
                }
                if(switching>=0){
                    since=android.os.SystemClock.elapsedRealtime()
                    if (since - switchTime >= 12000L) {
                        failed = true
                        // A stalled display must not trap every later retry on that display.
                        displayRecovery.clear()
                        status = "显示屏 ${switching + 1} 未在 12 秒内返回画面，请重试连接"
                        break
                    }
                }
                val now=android.os.SystemClock.elapsedRealtime()
                if(ask)since=now
                val waitingForPicture=frame==null && surfaceFrame==null && !ask && switching<0
                val action=pictureWait(now,since,waitingForPicture,forceSoftware,
                    SurfaceVideo.failed,SurfaceVideo.firstPacketAt)
                if(action==PictureWait.RETRY_DECODER){
                    forceSoftware=true;attempt++;break
                }
                if(action==PictureWait.TIMEOUT){
                    failed=true
                    status=when {
                        peerReady->"已连接，但未收到远端画面。请确认被控电脑已进入桌面后重试。"
                        stats.route!=null->"远端未及时响应连接请求，请重试"
                        else->"连接超时，请检查两端网络后重试"
                    }
                    break
                }
                val waitMs=bitmapPacer.waitMillis(pollStart,System.nanoTime(),pollBitmap,next!=null,displayRate,fpsRequest)
                if(waitMs>0)delay(waitMs) else yield()
            }
        }finally{
            if (selectedDisplay == index && switching < 0 && (frame != null || surfaceFrame != null)) {
                displayRecovery.rememberScreen(screens, index)
            }
            if (failed) files.interruptionNote?.let { interruptedFileNote = it }
            files.close();resetClip();clipPanel=false;buttons.close();keyboard.release();Remote.stop();SurfaceVideo.stop();surfaceFrame=null;frame=null;input=false;ask=false;shortcuts=false;dragOnce=false;activeMenu=null;fullscreen=false;stats=LinkStats();details=false;tuning=false;screens=JSONArray()}
    }
    val inventory = screens
    val labels = remember(inventory) { displayLabels(inventory) }
    val showSelector = hasPicture && !failed && !ask && index in labels.indices
    LaunchedEffect(showSelector, labels.size) {
        if (activeMenu == SessionMenu.Displays && (!showSelector || labels.size < 2)) activeMenu = null
    }
    fun chooseDisplay(i: Int) {
        activeMenu = null
        if (screens !== inventory || i !in labels.indices || i == index || switching >= 0 ||
            !hasPicture || failed || ask || quit) return
        buttons.release()
        keyboard.release()
        dragOnce = false
        if (Remote.send("display", "", JSONObject().put("index", i))) {
            selectedDisplay = i
            SurfaceVideo.selectDisplay(i)
            frame = null
            surfaceFrame = null
            switchTime = android.os.SystemClock.elapsedRealtime()
            switching = i
            zoom = 1f
            panFraction = Offset.Zero
            stats = stats.forDisplay(i)
            details = false
            tuning = false
            status = "正在切换到显示屏 ${i+1}…"
        } else {
            failed = true
            status = "切屏请求未能发送，请重试连接"
        }
    }
    fun openNetworkStatus() {
        if (!hasPicture || failed || ask || quit || input || clipPanel || files.visible || tuning || shortcuts) return
        buttons.release()
        keyboard.release()
        dragOnce = false
        activeMenu = null
        details = true
    }
    val controls: @Composable () -> Unit = {
                DropdownMenu(activeMenu == SessionMenu.Controls,{activeMenu=null},scrollState=menuScroll){
                    if(!remoteInput && !viewSession) Text("远端已暂停键鼠",Modifier.padding(horizontal=16.dp,vertical=8.dp))
                    DropdownMenuItem({Text(if(fullscreen)"退出全屏" else "进入全屏")},{
                        activeMenu=null;fullscreen=!fullscreen
                    })
                    if(fullscreen){
                        DropdownMenuItem({Text("收起悬浮按钮")},{activeMenu=null;tucked=true})
                        if(!watchOnly && hasPicture) DropdownMenuItem({Text("输入")},{activeMenu=null;input=true})
                        DropdownMenuItem({Text("断开")},{activeMenu=null;quit=true})
                    }
                    DropdownMenuItem({Text("画质与帧率")},{activeMenu=null;tuning=true})
                    DropdownMenuItem({Text("连接统计")}, ::openNetworkStatus)
                    NextDisplayChoice(labels.size, index, showSelector && switching < 0, ::chooseDisplay)
                    HorizontalDivider()
                    if(!watchOnly && hasPicture){
                        if(curtainAvailable && !failed && !ask) CurtainChoice(curtain) { action ->
                            if(!watchOnly && hasPicture && !failed && !ask && !quit && curtain.action==action) {
                                val sent=Remote.send("curtain_request",action)
                                curtain=when {
                                    action=="cancel" -> if(sent) CurtainPhase.Cancelling else CurtainPhase.Unknown
                                    sent -> CurtainPhase.Waiting
                                    else -> CurtainPhase.Failed
                                }
                            }
                        }
                        if(allowFiles) DropdownMenuItem({Text("文件传输")},{activeMenu=null;files.open()})
                        if(t.home && !t.manual && onCover!=null) DropdownMenuItem(
                            {Text(if(autoClip!=null)"文字剪贴板 · 自动同步中" else if(clipEnabled)"文字剪贴板 · 已开启" else "文字剪贴板")},
                            {activeMenu=null;clipPanel=true})
                        DropdownMenuItem({Text("快捷键")},{activeMenu=null;shortcuts=true})
                        DropdownMenuItem({Text("拖拽一次")},{activeMenu=null;dragOnce=true})
                    }
                    if(!watchOnly) DropdownMenuItem(
                        text={Text(if(pad) "切换到触控模式" else "切换到触控板模式")},
                        onClick={pad=!pad;activeMenu=null}
                    )
                    DropdownMenuItem({Text("还原画面")},{zoom=1f;panFraction=Offset.Zero;activeMenu=null})
                    if (showSelector) {
                        HorizontalDivider()
                        DisplayChoices(labels, index, ::chooseDisplay)
                    }

                }
    }
    if (t.filesOnly && failed) {
        FileRetrySession(t.name, status, interruptedFileNote, back) { viaRelay ->
            relayOnce = viaRelay
            retriedAccountHandshake = false
            failed = false
            attempt++
        }
    } else if (t.filesOnly) {
        Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).safeDrawingPadding().padding(20.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
            Text(t.name, style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.onBackground)
            if (!files.visible) {
                when {
                    !remoteInput -> Text("远端已暂停键鼠，文件传输已关闭", modifier = Modifier.padding(16.dp))
                    filePeerReady && allowFiles && !ask && !quit ->
                        TextButton(onClick = { files.open() }) { Text("重新打开文件传输") }
                    else -> Text(status, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(16.dp))
                }
            }
            TextButton(onClick = back) { Text("返回设备") }
        }
    } else Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface).safeDrawingPadding()){
        if (!fullscreen) SessionHeader(
            name = t.name,
            watchOnly = watchOnly, syncing = autoClip != null, ready = hasPicture,
            inputPaused = !remoteInput && !viewSession,
            disconnect = { quit = true }, stopSync = { stopAuto() }, input = { input = true },
            openMenu = ::openControls, menu = { controls() }, networkStatus = ::openNetworkStatus, display = {
                if (showSelector) DisplaySelector(labels, index, activeMenu == SessionMenu.Displays,
                    open = {
                        buttons.release()
                        keyboard.release()
                        activeMenu = SessionMenu.Displays
                    }, dismiss = { activeMenu = null }, choose = ::chooseDisplay)
            }
        )
        val frameSize = IntSize(surfaceFrame?.width ?: frame?.width ?: 0, surfaceFrame?.height ?: frame?.height ?: 0)
        val geometry = remember(viewport, frameSize) { ViewportGeometry(viewport, frameSize) }
        fun panPixels() = geometry.pixels(panFraction, zoom)
        Box(Modifier.fillMaxWidth().weight(1f).clipToBounds().background(Color.Black).onSizeChanged{
            if (it.width > 0 && it.height > 0) viewport = it
            buttons.release()
            dragOnce=false
        },contentAlignment=Alignment.Center){
            val b=frame
            val hw=surfaceFrame
            AndroidView(
                factory={ctx->
                    if(direct && SurfaceVideo.directLayer)android.view.SurfaceView(ctx).apply{
                        holder.addCallback(SurfaceVideo)
                    }
                    else TextureView(ctx).apply{surfaceTextureListener=SurfaceVideo}
                },
                modifier=Modifier.fillMaxSize().graphicsLayer {
                    alpha=if(b!=null)0f else 1f
                    if(hw!=null && size.width>0 && size.height>0){
                        val fit=minOf(size.width/hw.width,size.height/hw.height)
                        scaleX=hw.width*fit*zoom/size.width;scaleY=hw.height*fit*zoom/size.height
                        val offset = panPixels(); translationX=offset.x;translationY=offset.y
                    }
                }
            )
            if(!hasPicture){
                Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface))
                Column(horizontalAlignment=Alignment.CenterHorizontally){
                    if (failed) RetrySession(status, interruptedFileNote = interruptedFileNote) { viaRelay ->
                        relayOnce = viaRelay
                        forceSoftware = false
                        retriedAccountHandshake = false
                        failed = false
                        attempt++
                    } else {
                        CircularProgressIndicator()
                        Text(status, Modifier.padding(16.dp), color = MaterialTheme.colorScheme.onSurface)
                    }
                }
            }else{
                val w=hw?.width ?: b!!.width;val h=hw?.height ?: b!!.height
                val meta=screens.optJSONObject(index)
                val focus=remember{FocusRequester()}
                var cursor by remember(t,attempt,index,w,h){mutableStateOf(Offset(w/2f,h/2f))}
                val knownOrigin=meta?.opt("x") is Number && meta.opt("y") is Number
                val inputDisplay = if (knownOrigin && meta != null) InputDisplay(meta.getInt("x"), meta.getInt("y"),
                    meta.optInt("width", w), meta.optInt("height", h)) else null
                val acceptKeys=resumed && LocalWindowInfo.current.isWindowFocused && !files.visible && !clipPanel && !tuning && !details && !shortcuts && knownOrigin && !watchOnly && !quit && !ask && !menu && !input && !failed && meta!=null
                val fingerSource=remember(buttons,index,w,h,viewport,acceptKeys,pad,dragOnce,inputRevision){Any()}
                DisposableEffect(acceptKeys,index,w,h,attempt){
                    onDispose{buttons.release();keyboard.release()}
                }
                LaunchedEffect(acceptKeys){if(acceptKeys)focus.requestFocus()}
                fun move(p:Offset,width:Int,height:Int,delta:Offset=Offset.Zero):Boolean {
                    if(clipPanel||!acceptKeys||!knownOrigin||switching>=0||meta==null||watchOnly||(frame==null && surfaceFrame==null)||quit||activeMenu!=null||input||ask||failed)return false
                    val (x,y)=if(pad){
                        cursor=relativePointer(cursor,delta,width,height,w,h,zoom)
                        panFraction=geometry.fraction(followPointer(cursor,width,height,w,h,zoom,panPixels()), zoom)
                        cursor.x.toInt() to cursor.y.toInt()
                    }else pointer(p,width,height,w,h,zoom,panPixels())?:return false
                    val point = inputDisplay?.fromFrame(x,y,w,h) ?: return false
                    val moved=buttons.event(fingerSource,"move","",point.first,point.second)
                    if(moved && !pad)cursor=Offset(x.toFloat(),y.toFloat())
                    return moved
                }
                if(b!=null)Image(remember(b){b.asImageBitmap()},null,
                    Modifier.fillMaxSize().graphicsLayer{
                        scaleX=zoom;scaleY=zoom;val offset = panPixels(); translationX=offset.x;translationY=offset.y
                    }.drawWithContent{
                        drawContent()
                        bitmapPaints.record(b)
                    }
                )
                Box(Modifier.fillMaxSize().semantics{contentDescription="远程桌面"; stateDescription="缩放 ${(zoom * 100).roundToInt()}%"}
                    .sessionKeyboard(focus,keyboard,acceptKeys)
                    .externalMouse(buttons,viewport,acceptKeys,index,IntSize(w,h),inputDisplay,inputRevision){p,viewport->
                        pointer(p,viewport.width,viewport.height,w,h,zoom,panPixels())?.also{(x,y)->
                            cursor=Offset(x.toFloat(),y.toFloat())
                        }
                    }
                    .pointerInput(fingerSource,meta){
                        if(dragOnce)return@pointerInput
                        fun click(p:Offset,key:String){
                            if(move(p,size.width,size.height)){if(buttons.event(fingerSource,"down",key))buttons.event(fingerSource,"up",key)}
                        }
                        detectTapGestures(onTap={click(it,"left")},onLongPress={click(it,"right")})
                    }.pointerInput(fingerSource,meta){
                        if(dragOnce){
                            if(!acceptKeys)return@pointerInput
                            awaitEachGesture{
                                val down=awaitFirstDown(requireUnconsumed=false)
                                if(down.type==PointerType.Mouse)return@awaitEachGesture
                                down.consume()
                                var pressed=false
                                try{
                                    if(!move(down.position,size.width,size.height))return@awaitEachGesture
                                    pressed=buttons.event(fingerSource,"down","left")
                                    if(!pressed)return@awaitEachGesture
                                    while(true){
                                        val event=awaitPointerEvent()
                                        val finger=event.changes.singleOrNull() ?: break
                                        if(finger.id!=down.id || finger.isConsumed)break
                                        finger.consume()
                                        if(finger.position!=finger.previousPosition &&
                                            !move(finger.position,size.width,size.height,finger.position-finger.previousPosition))break
                                        if(!finger.pressed)break
                                    }
                                }finally{
                                    if(pressed)buttons.event(fingerSource,"up","left")
                                    dragOnce=false
                                }
                            }
                            return@pointerInput
                        }
                        detectDesktopMotion(
                            zoom = { zoom },
                            allowScroll = { acceptKeys && switching < 0 },
                            move = { position, delta -> move(position, size.width, size.height, delta) },
                            transform = { focus, movement, ratio ->
                                val next = (zoom * ratio).coerceIn(1f, 4f)
                                val offset = pinchPan(panPixels(), focus, movement, zoom, next, size.width, size.height, w, h)
                                panFraction = geometry.fraction(offset, next)
                                zoom = next
                            },
                            wheel = { anchor, ticks ->
                                if (move(anchor, size.width, size.height))
                                    buttons.event(fingerSource, "wheel", "", ticks.x, ticks.y)
                            }
                        )
                    })
                if(pad && !watchOnly && knownOrigin) Canvas(Modifier.fillMaxSize()){
                    val pos=projectPointer(cursor,size.width.toInt(),size.height.toInt(),w,h,zoom,panPixels())
                    val ring=androidx.compose.ui.graphics.drawscope.Stroke(width=2.dp.toPx())
                    drawCircle(Color.Black.copy(alpha=.70f),11.dp.toPx(),pos,style=ring)
                    drawCircle(Color.White,9.dp.toPx(),pos,style=ring)
                    drawCircle(Color(0xff377bff),4.dp.toPx(),pos)
                }
            }
            if(dragOnce && hasPicture && !watchOnly){
                FilledTonalButton(onClick={dragOnce=false},modifier=Modifier.align(Alignment.TopCenter).padding(top=8.dp)){
                    Text(if(pad)"滑动拖拽指针 · 取消" else "按住拖拽 · 取消")
                }
            }
            if(fullscreen) FloatingControls(dockPosition,menu,tucked,{tucked=false},::openControls,controls)
        }
    }
    if(tuning && hasPicture && !ask && !failed){
        val w=surfaceFrame?.width ?: frame?.width ?: 0
        val h=surfaceFrame?.height ?: frame?.height ?: 0
        val size=IntSize(w,h)
        VideoOptions(rateRequest?.takeIf{it.size==size}?.mbps,fpsRequest,stats.takeIf{it.display==index},
            quality={n->
                val request=RateRequest(n,size,index)
                val ok=request.submit()
                if(ok)rateRequest=request
                ok
            },limit={n->
                val ok=Remote.send("fps","",JSONObject().put("value",n))
                if(ok)fpsRequest=n
                ok
            },close={tuning=false})
    }
    if(files.visible && allowFiles && !failed && !ask && !quit)key(files){FilesDialog(files, t.name, if (t.filesOnly) back else null)}
    if(clipPanel && t.home && !t.manual && !watchOnly && hasPicture && !quit && !ask && !failed){
        AlertDialog(onDismissRequest={clipPanel=false},title={Text("文字剪贴板")},text={
            Column(Modifier.verticalScroll(rememberScrollState()),verticalArrangement=Arrangement.spacedBy(8.dp)){
                Text("开启后接收远端复制的文字。发送或复制将覆盖对应设备的剪贴板。仅支持 64 KiB 以内的纯文字。")
                Button({
                    val on=!clipEnabled
                    val ok=Remote.send("clip_enable","",JSONObject().put("enabled",on))
                    resetClip()
                    clipEnabled=ok && on
                    clipNote=when{!ok->"操作失败，请核对远端权限和加密状态";on->"等待远端复制文字";else->"已关闭并清空收到的文字"}
                }){Text(if(clipEnabled)"关闭交换" else "本次连接开启")}
                if(clipEnabled){
                    Text("自动同步会双向覆盖剪贴板，切到后台即停止。请勿复制密码或验证码。",style=MaterialTheme.typography.bodySmall)
                    OutlinedButton({
                        clipIncoming=null
                        if(autoClip!=null){
                            autoClip=null
                            clipNote="已切换到手动交换"
                        }else{
                            runCatching{ClipWindow(requireNotNull(autoBoard).revision())}.fold(
                                onSuccess={autoClip=it;clipNote="仅同步接下来复制的文字"},
                                onFailure={clipNote="无法访问系统剪贴板，请重试"}
                            )
                        }
                    },enabled=autoBoard!=null && lifecycle.currentState==androidx.lifecycle.Lifecycle.State.RESUMED){
                        Text(if(autoClip==null)"开启前台自动同步" else "改为手动交换")
                    }
                }
                if(clipEnabled && autoClip==null){
                    OutlinedButton({
                        val v=runCatching{plainClip(cm?.primaryClip)}.getOrNull()
                        clipNote=when{
                            v==null||!validClip(v)->"本机剪贴板无有效文字或超过 64 KiB"
                            Remote.send("clip_send",v)->"文字已提交发送"
                            else->"发送失败，请检查远端权限"
                        }
                    }){Text("发送本机剪贴板")}
                    clipIncoming?.let{v->
                        OutlinedButton({
                            if(clipEnabled && clipIncoming==v)runCatching{
                                requireNotNull(cm).setPrimaryClip(android.content.ClipData.newPlainText("DeskKite",v))
                            }.onSuccess{clipIncoming=null;clipNote="已复制到本机"}.onFailure{clipNote="系统未允许复制"}
                        }){Text("复制到本机")}
                    }
                }
                if(clipNote.isNotEmpty())Text(clipNote,style=MaterialTheme.typography.bodySmall)
            }
        },confirmButton={TextButton({clipPanel=false}){Text("返回桌面")}})
    }
    if(details && hasPicture && !ask && !failed){
        LinkPanel(stats,index,surfaceFrame,frame?.width,frame?.height,direct,bitmapPaints){details=false}
    }
    if(shortcuts && hasPicture && !watchOnly && !ask && !failed){
        ShortcutPanel(macShortcuts,{shortcuts=false}){shortcut->
            resumed && !quit && switching<0 && !failed && !ask && !watchOnly && hasPicture &&
                shortcut.send(macShortcuts){key,args->Remote.send("key",key,args)}
        }
    }
    if(!failed && !quit && (ask || (input && hasPicture && !watchOnly))){
        val password=ask
        val context=LocalContext.current
        key(t,attempt,index,password){
            RemoteEditor(t.name,password,
                close={
                    if(password && ask)back()
                    else input=false
                },
                readClipboard={
                    if(!resumed || password || watchOnly || !input || ask || failed || quit || switching>=0)null
                    else plainClip(context.getSystemService(android.content.ClipboardManager::class.java)?.primaryClip)
                },
                send={text->
                    val ready=resumed && !failed && !quit && password==ask &&
                        (password || (input && !watchOnly && switching<0 && (frame!=null || surfaceFrame!=null)))
                    if(ready && Remote.send(if(password)"password" else "text",text)){
                        if (password) usedDesktopPassword = true
                        ask=false;input=false
                        true
                    }else false
                })
        }
    }
    if(quit)AlertDialog({quit=false},title={Text("断开与 ${t.name} 的连接？")},
        confirmButton={TextButton(back){Text("断开")}},dismissButton={TextButton({quit=false}){Text("取消")}})
}



// The engine sends round trips and video samples on independent timers.
internal data class LinkStats(
    val display:Int = -1, val videoAt:Long?=null, val pingAt:Long?=null,
    val speed:String?=null,val codec:String?=null,val fps:Int?=null,
    val encoderKbps:Int?=null,val delay:Int?=null,val loss:Int?=null,val decodeMs:Double?=null,
    val local:String?=null,val peer:String?=null,val hostEncoder:String?=null,val capture:String?=null,
    val route:String?=null,val setup:String?=null,val receivedBytes:Long?=null,val rustDecoder:String?=null,
    val secure:Boolean=false,val relayed:Boolean=false,val reported:String?=null,
    val deadlineProbe:Boolean=false,val timeoutTenths:Int?=null
){
    companion object {
        // Parse numeric addresses only. Never resolve names supplied by a peer.
        private fun address(value:String?):String? {
            val text=value?.takeIf{it.length in 2..45} ?: return null
            val family=if(':' in text)android.system.OsConstants.AF_INET6 else android.system.OsConstants.AF_INET
            val ip=runCatching{android.system.Os.inet_pton(family,text)}.getOrNull() ?: return null
            return text.takeUnless{ip.isAnyLocalAddress || ip.isLoopbackAddress || ip.isMulticastAddress ||
                ip.hostAddress=="255.255.255.255"}
        }
        fun connected(m:JSONObject,relayOnce:Boolean=false,elapsedMs:Long?=null):LinkStats {
            val security=when(m.optString("secure")){"true"->"加密";"false"->"未加密";else->""}
            val path=when(m.optString("direct")){"true"->"直连";"false"->"中继";else->"连接"}
            val protocol=tag(m.optString("stream_type"))
            val label=listOfNotNull(security+path,protocol).joinToString(" · ")
            val setup=elapsedMs?.takeIf { it>=0 }?.let {
                val mode=if(relayOnce) "指定中继" else "自动"
                String.format(java.util.Locale.ROOT,"%s · %.2f 秒",mode,it/1000.0)
            }
            val relayed=m.optString("direct")=="false"
            return LinkStats(local=address(m.optString("local_ip")),peer=if(relayed)null else address(m.optString("peer_ip")),
                route=label,setup=setup,secure=m.optString("secure")=="true",relayed=relayed)
        }
        private fun tag(value:String?)=value?.trim()?.takeIf{it.length in 1..42 && it!="null" && it.none(Char::isISOControl)}
    }
    fun peerInfo(m:JSONObject):LinkStats {
        if(!secure)return this
        val ip=runCatching { JSONObject(m.optString("platform_additions")).optString("deskkite_peer_ip") }.getOrNull()
        return copy(reported=address(ip))
    }
    fun receivedSize():String? = receivedBytes?.let { bytes ->
        val shift = when {
            bytes >= (1L shl 30) -> 30
            bytes >= (1L shl 20) -> 20
            bytes >= (1L shl 10) -> 10
            else -> return@let "$bytes B"
        }
        val unit = when(shift) { 30 -> "GiB"; 20 -> "MiB"; else -> "KiB" }
        String.format(java.util.Locale.ROOT,"%.2f %s",bytes.toDouble() / (1L shl shift),unit)
    }
    fun forDisplay(screen:Int)=LinkStats(display=screen,local=local,peer=peer,route=route,setup=setup,
        receivedBytes=receivedBytes,secure=secure,relayed=relayed,reported=reported,deadlineProbe=deadlineProbe)
    // A fresh sample can arrive between two ticks of the panel's clock.
    fun sampledNow(tick:Long)=maxOf(tick,videoAt ?: 0L,pingAt ?: 0L)
    fun merge(m:JSONObject,screen:Int,now:Long):LinkStats {
        fun obj(k:String)=runCatching{JSONObject(m.optString(k))}.getOrNull()
        val route=obj("route_diagnostics")
        val count=when(val value=route?.opt("received_bytes")) {
            is Int -> value.toLong()
            is Long -> value
            else -> null
        }
        val selected=if(display==screen)this else forDisplay(screen)
        val base=if(count!=null && count>(selected.receivedBytes ?: -1L)) selected.copy(receivedBytes=count) else selected
        val ping=m.optInt("delay",-1).takeIf{it>=0}
        val p=if(ping!=null)base.copy(delay=ping,pingAt=now,encoderKbps=m.optInt("target_bitrate",-1).takeIf{it>0}) else base
        val raw=m.optString("speed").trim()
        if(raw.isBlank())return p
        val key=screen.toString()
        val host=obj("host_display_diagnostics")?.optJSONObject(key)
        val localDisplay=obj("display_diagnostics")?.optJSONObject(key)
        val kb=raw.removeSuffix("kB/s").trim().toDoubleOrNull()?.takeIf{it.isFinite() && it in 0.0..1.0e10 && raw.endsWith("kB/s")}
        val mbps=kb?.times(8192.0/1000000)
        val timed=when {
            route?.has("timeout_tenths")==true -> true
            route?.has("loss_tenths")==true -> false
            else -> p.deadlineProbe
        }
        fun tenths(name:String)=(route?.opt(name) as? Int)?.takeIf { it in 0..1000 }
        return p.copy(videoAt=now,
            speed=mbps?.let{String.format(java.util.Locale.ROOT,"%.2f Mbps",it)},
            codec=tag(m.optString("codec_format")),
            local=address(route?.optString("local")) ?: p.local,
            peer=if(relayed)null else address(route?.optString("remote")) ?: p.peer,
            hostEncoder=when(host?.optString("encoder")){"hardware"->"硬件";"software"->"软件";else->null},
            capture=tag(host?.optString("capture")),
            fps=obj("fps")?.optInt(key,-1)?.takeIf{it>=0},
            deadlineProbe=timed,timeoutTenths=if(timed)tenths("timeout_tenths") else null,
            loss=if(timed)null else tenths("loss_tenths"),
            rustDecoder=when(localDisplay?.optString("decoder")){
                "hardware"->"Rust 硬解"; "software"->"Rust 软解"; else->null
            },
            decodeMs=localDisplay?.optDouble("decode_ms")?.takeIf{it.isFinite() && it>=0})
    }
    fun fresh(now:Long)=videoAt?.let{now-it in 0..4000}==true
    fun encoder(now:Long):String?=encoderKbps?.takeIf{ping(now)!=null}?.let{
        String.format(java.util.Locale.ROOT,"%.2f Mbps",it/1000.0)
    }
    fun ping(now:Long)=delay?.takeIf{pingAt?.let{now-it in 0..10000}==true}
}

// Keep time against the start of the frame interval. Millisecond rounding and
// bitmap conversion time must not be added to every interval in a moving stream.
internal class BitmapPollClock {
    private var deadlineNs=0L
    private var periodNs=0L
    private var lastBitmapNs:Long?=null

    fun due(nowNs:Long)=periodNs==0L || nowNs>=deadlineNs

    fun waitMillis(startNs:Long,nowNs:Long,polled:Boolean,gotBitmap:Boolean,displayHz:Float,requestedFps:Int?):Long{
        if(gotBitmap)lastBitmapNs=nowNs
        val last=lastBitmapNs
        if(last==null || nowNs-last>100_000_000L){
            lastBitmapNs=null
            periodNs=0
            return 20
        }
        val hz=minOf(displayHz, (requestedFps ?: 160).coerceIn(1,160).toFloat())
        val period=(1e9/hz).toLong()
        if(period!=periodNs || startNs-deadlineNs>=period){
            deadlineNs=startNs
            periodNs=period
        }
        if(polled)deadlineNs+=period
        val remaining=deadlineNs-nowNs
        if(remaining<=0){
            // Discard missed slots. A busy renderer reads only the latest frame.
            deadlineNs=nowNs
            return 0
        }
        // Keep connection and monitor events responsive even at a low video rate.
        return minOf(20L,(remaining+999_999L)/1_000_000L)
    }
}

// Draw callbacks and sampling both run on the Compose UI thread.
internal class BitmapPaints {
    private var last:java.lang.ref.WeakReference<Bitmap>?=null
    private val hold = FrameHold()
    fun sampleHold(at: Long) = hold.sample(at)
    var total=0L
        private set

    fun record(frame:Bitmap, at:Long=System.nanoTime()){
        if(last?.get()===frame)return
        last=java.lang.ref.WeakReference(frame)
        total++
        hold.frame(at)
    }

    fun fps(previous:Long,elapsedNs:Long):Int?{
        if(total==0L || previous !in 0..total || elapsedNs !in 1L..4_000_000_000L)return null
        return ((total-previous)*1e9/elapsedNs+0.5).toInt()
    }
}

internal data class VideoRates(val submitted:Int,val decoded:Int,val rendered:Int,val inputWaitMs:Double?,val ageMs:Double?)

internal fun videoRates(a:SurfaceVideo.Counters?,b:SurfaceVideo.Counters?):VideoRates?{
    if(a==null || b==null || a.generation!=b.generation)return null
    val interval=b.timeNs-a.timeNs
    if(interval<=0 || interval>4_000_000_000L || b.decoded<a.decoded || b.rendered<a.rendered ||
        b.submitted<a.submitted || b.inputWaitUs<a.inputWaitUs || b.samples<a.samples || b.outputAgeUs<a.outputAgeUs)return null
    fun hz(delta:Long)=((delta*1e9/interval)+0.5).toInt()
    val samples=b.samples-a.samples
    val submitted=b.submitted-a.submitted
    return VideoRates(hz(submitted),hz(b.decoded-a.decoded),hz(b.rendered-a.rendered),
        if(submitted==0L)null else (b.inputWaitUs-a.inputWaitUs)/1000.0/submitted,
        if(samples==0L)null else (b.outputAgeUs-a.outputAgeUs)/1000.0/samples)
}

@Composable internal fun LinkPanel(data:LinkStats,screen:Int,surface:SurfaceVideo.Picture?,w:Int?,h:Int?,direct:Boolean,bitmapPaints:BitmapPaints,close:()->Unit){
    var tick by remember{mutableLongStateOf(android.os.SystemClock.elapsedRealtime())}
    var rates by remember(screen,surface){mutableStateOf<VideoRates?>(null)}
    var drawnFps by remember(bitmapPaints){mutableStateOf<Int?>(null)}
    var holdNs by remember(screen,surface,bitmapPaints){mutableStateOf<Long?>(null)}
    LaunchedEffect(screen,surface,bitmapPaints){
        var previousPaints=bitmapPaints.total
        var previousAt=System.nanoTime()
        var last=surface?.let{SurfaceVideo.counters(screen)}
        fun sampleHold() = if(surface==null) bitmapPaints.sampleHold(System.nanoTime()) else SurfaceVideo.sampleHold(screen)
        sampleHold()
        while(true){
            delay(1000)
            tick=android.os.SystemClock.elapsedRealtime()
            holdNs=sampleHold()
            if(surface==null){
                val at=System.nanoTime()
                drawnFps=bitmapPaints.fps(previousPaints,at-previousAt)
                previousPaints=bitmapPaints.total
                previousAt=at
            }else{
                val current=SurfaceVideo.counters(screen)
                rates=videoRates(last,current)
                last=current
            }
        }
    }
    val now=data.sampledNow(tick)
    val sample=data.takeIf{it.display==screen}
    val video=sample?.takeIf{it.fresh(now)}
    val width=surface?.width ?: w
    val height=surface?.height ?: h
    @Composable fun line(label:String,value:String?){
        Row(Modifier.fillMaxWidth().padding(vertical=6.dp),horizontalArrangement=Arrangement.spacedBy(8.dp)){
            Text(label,Modifier.weight(0.4f),color=MaterialTheme.colorScheme.onSurfaceVariant)
            Text(value ?: "—",Modifier.weight(0.6f),color=MaterialTheme.colorScheme.onSurface)
        }
    }
    AlertDialog(onDismissRequest=close,title={Text("连接统计")},text={
        Column(Modifier.verticalScroll(rememberScrollState())){
            line("网络延时",sample?.ping(now)?.let{"$it ms"})
            line("接收带宽",video?.speed)
            line("本次接收量",data.receivedSize())
            line("编码目标",sample?.encoder(now))
            val probe=if(data.deadlineProbe)video?.timeoutTenths else video?.loss
            line(if(data.deadlineProbe)"探测超时率" else "探测丢包率",probe?.let{"${it/10}.${it%10}%"})
            line("连接方式",data.route)
            line("选路与耗时",data.setup)
            HorizontalDivider(Modifier.padding(vertical=6.dp))
            line("显示屏 ${screen+1}",if(width!=null && height!=null)"$width × $height" else null)
            line("视频编码",surface?.decoder?.format ?: video?.codec)
            line("解码方式",when(surface?.hardware){true->"MediaCodec 硬解";false->"MediaCodec 软解";null->if(w!=null && h!=null) video?.rustDecoder ?: "Rust 解码" else null})
            if(surface!=null)line("解码器组件",surface.decoder.component)
            if(surface!=null){
                line("解码器输入",rates?.let{"${it.submitted} FPS"})
                line("解码帧率",rates?.let{"${it.decoded} FPS"})
                line(if(direct)"渲染回调" else "画面更新",rates?.let{"${it.rendered} FPS"})
                line("等待输入缓冲区",rates?.inputWaitMs?.let{String.format(java.util.Locale.ROOT,"%.1f ms/帧",it)})
                line("解码排队及输出",rates?.ageMs?.let{String.format(java.util.Locale.ROOT,"%.1f ms",it)})
            }
            else{
                line("解码帧率",video?.fps?.let{"$it FPS"})
                line("本机绘制帧率",drawnFps?.let{"$it FPS"})
                line("解码耗时",video?.decodeMs?.let{"$it ms"})
            }
            line("最长画面停留",holdNs?.let{String.format(java.util.Locale.ROOT,"%.1f ms",it/1e6)})
            line("远端编码",video?.hostEncoder)
            line("采集方式",video?.capture)
            HorizontalDivider(Modifier.padding(vertical=6.dp))
            line("控制端 IP",data.local)
            line(if(data.peer==null && data.reported!=null)"被控端本机 IP" else "被控端 IP",data.peer ?: data.reported)
            val observation = if(surface==null) "绘制新图像" else if(direct) "收到有效渲染回调" else "检测到纹理更新"
            Text("最长画面停留按本机$observation 的间隔统计，静止画面也计入。",style=MaterialTheme.typography.bodySmall)
            if(direct && surface!=null)Text("渲染回调可能合并上报，无法代表屏幕实际刷新次数。",style=MaterialTheme.typography.bodySmall)
            Text("建连耗时从发起连接算到传输通道就绪，不含等待首帧的时间。本次接收量统计此连接收到的应用数据。云服务商另按公网用量计费。— 表示暂无有效采样。WebRTC 显示探测丢包率。可靠连接显示 2 秒内未收到回复的探测占比，含排队和重传时间。被控端本机 IP 由对方报告，可能是内网地址。",style=MaterialTheme.typography.bodySmall,color=MaterialTheme.colorScheme.onSurfaceVariant,modifier=Modifier.padding(top=10.dp))
        }
    },confirmButton={TextButton(close){Text("关闭统计")}})
}

internal data class RateRequest(val mbps:Int,val size:IntSize,val display:Int){
    inline fun forFrame(index:Int,width:Int,height:Int,send:(RateRequest)->Boolean):RateRequest? {
        if (index==display && size.width==width && size.height==height) return this
        if (width<=0 || height<=0) return null
        return copy(size=IntSize(width,height),display=index).takeIf(send)
    }

    fun submit():Boolean{
        if(size.width<=0 || size.height<=0)return false
        val args=JSONObject().put("op","quality").put("width",size.width).put("height",size.height).put("mbps",mbps)
        return runCatching{Remote.send("quality","",Core.send(args))}.getOrDefault(false)
    }
}

@Composable internal fun VideoOptions(mbps:Int?,fps:Int?,stats:LinkStats?,
    quality:(Int)->Boolean,limit:(Int)->Boolean,close:()->Unit){
    var error by remember{mutableStateOf(false)}
    var now by remember{mutableLongStateOf(android.os.SystemClock.elapsedRealtime())}
    LaunchedEffect(Unit){while(true){delay(1000);now=android.os.SystemClock.elapsedRealtime()}}
    @Composable fun choices(options:List<Int>,unit:String,selected:Int?,send:(Int)->Boolean){
        val labelStyle = MaterialTheme.typography.labelLarge
        val measure = androidx.compose.ui.text.rememberTextMeasurer()
        val density = androidx.compose.ui.platform.LocalDensity.current
        val minWidth = remember(measure, density, labelStyle, options, unit) {
            val widest = options.maxOf { measure.measure("$it $unit", style = labelStyle).size.width }
            with(density) { widest.toDp() } + 36.dp
        }
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val gap = 8.dp
            val columns = ((maxWidth + gap) / (minWidth + gap)).toInt().coerceIn(1, options.size)
            Column {
                options.chunked(columns).forEach { row ->
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                        row.forEach { n ->
                            FilterChip(selected == n, { error = !send(n) }, label = {
                                Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                                    Text("$n $unit", maxLines = 1)
                                }
                            }, modifier = Modifier.weight(1f).heightIn(min = 48.dp))
                        }
                        repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
        }
    }
    val configuration = androidx.compose.ui.platform.LocalConfiguration.current
    val shortLandscape = configuration.screenHeightDp < 480 && configuration.screenWidthDp >= 600
    AlertDialog(onDismissRequest=close,
        properties = androidx.compose.ui.window.DialogProperties(usePlatformDefaultWidth = !shortLandscape),
        modifier = if (shortLandscape) Modifier.widthIn(max = 680.dp).fillMaxWidth(.94f) else Modifier,
        title={Text("画质与帧率")},text={
        Column(Modifier.verticalScroll(rememberScrollState())){
            Text("目标码率",style=MaterialTheme.typography.titleSmall)
            choices(listOf(8,15,20,30),"Mbps",mbps,quality)
            val reported=stats?.encoder(stats.sampledNow(now)) ?: "—"
            Text("远端编码目标  $reported",style=MaterialTheme.typography.bodyMedium,color=MaterialTheme.colorScheme.primary)
            HorizontalDivider(Modifier.padding(vertical=12.dp))
            Text("帧率上限",style=MaterialTheme.typography.titleSmall)
            choices(listOf(30,60,90,120,160),"FPS",fps,limit)
            Text("点选即发送。高亮表示本次请求，实际帧率和带宽可在连接统计中查看。",style=MaterialTheme.typography.bodySmall,modifier=Modifier.padding(top=8.dp))
        }
    },confirmButton={
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.End) {
            if (error) Text("发送失败，请重试", Modifier.weight(1f).padding(end = 8.dp),
                color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
            TextButton(close) { Text("完成") }
        }
    })
}

internal fun validClip(s:String)=s.isNotEmpty() && s.length<=65536 && '\u0000' !in s && s.toByteArray().size<=65536

private const val WRITE_ID="dev.deskkite.preview.WRITE_ID"
internal data class ClipRevision(val timestamp:Long,val writeId:String?)
internal fun android.content.ClipDescription.revision(stamp:Long=timestamp)=
    ClipRevision(stamp,extras?.getString(WRITE_ID))

internal interface AutoBoard {
    fun listen(onChange:()->Unit):()->Unit
    fun readChange(window:ClipWindow):String?
    fun revision():ClipRevision?
    fun write(data:android.content.ClipData)
    fun writeIfCurrent(window:ClipWindow,text:String):Boolean {
        if(window.observed!=revision())return false
        val packet=window.incoming(text)
        val writeId=requireNotNull(packet.description.revision().writeId)
        write(packet)
        // A local copy may already have replaced ours before setPrimaryClip returns.
        val current=revision()
        if(current?.writeId==writeId)window.observed=current
        return true
    }
}
internal val LocalAutoBoard=androidx.compose.runtime.staticCompositionLocalOf<AutoBoard?>{null}

internal class SystemAutoBoard(private val cm:android.content.ClipboardManager):AutoBoard {
    override fun listen(onChange:()->Unit):()->Unit {
        val listener=android.content.ClipboardManager.OnPrimaryClipChangedListener{onChange()}
        cm.addPrimaryClipChangedListener(listener)
        return {cm.removePrimaryClipChangedListener(listener)}
    }
    override fun revision()=cm.primaryClipDescription?.revision()
    override fun readChange(window:ClipWindow):String? {
        val description=cm.primaryClipDescription
        if(description==null || !window.accepts(description)){
            window.observed=description?.revision()
            return null
        }
        val data=cm.primaryClip ?: return null
        if(data.description.revision()!=description.revision())return null
        return window.changed(data)
    }
    override fun write(data:android.content.ClipData)=cm.setPrimaryClip(data)
}

internal class ClipWindow(var observed:ClipRevision?){

    private val sensitive="android.content.extra.IS_SENSITIVE"
    private val echo="dev.deskkite.preview.LOCAL_ECHO"
    fun accepts(d:android.content.ClipDescription,stamp:Long=d.timestamp)=d.revision(stamp)!=observed &&
        d.hasMimeType("text/plain") && d.extras?.getBoolean(sensitive)!=true &&
        d.extras?.getBoolean(echo)!=true
    fun changed(data:android.content.ClipData,stamp:Long=data.description.timestamp):String?{
        val eligible=accepts(data.description,stamp)
        observed=data.description.revision(stamp)
        if(!eligible)return null
        return plainClip(data)?.takeIf(::validClip)
    }
    fun incoming(text:String):android.content.ClipData{
        require(validClip(text))
        return android.content.ClipData.newPlainText("DeskKite",text).apply{
            description.extras=android.os.PersistableBundle().apply{
                putString(WRITE_ID,java.util.UUID.randomUUID().toString())
                putBoolean(echo,true)
                putBoolean(sensitive,true)
            }
        }
    }
}
