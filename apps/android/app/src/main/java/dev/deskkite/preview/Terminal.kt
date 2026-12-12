package dev.deskkite.preview

import android.graphics.Paint
import android.graphics.Typeface
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/** One renderer per terminal channel. Authorization and delivery belong to the transport. */
internal class TerminalModel(private val peer:String, val id:Int) : AutoCloseable {
    var phase by mutableStateOf("waiting")
        private set
    var picture by mutableStateOf<JSONObject?>(null)
        private set
    private var released=false
    private fun request(action:String, body:JSONObject=JSONObject()):JSONObject =
        Core.send(body.put("op","terminal_model").put("peer",peer).put("id",id).put("action",action))
    init { check(request("begin",JSONObject().put("cols",80).put("rows",24)).optBoolean("ok")) }

    private fun update(action:String,body:JSONObject=JSONObject()):Boolean {
        if(released) return false
        val result=request(action,body)
        if(!result.optBoolean("ok")) return false
        phase=result.getString("phase")
        if(phase!="open") picture=null
        else if(result.has("screen")) picture=result.optJSONObject("screen")
        return true
    }
    fun decision(granted:Boolean)=update("decision",JSONObject().put("granted",granted))
    fun receive(event:JSONObject)=update("response",JSONObject().put("event",event))
    fun transport(event:JSONObject)=update("transport",JSONObject().put("event",event))
    fun interrupt()=update("interrupt")
    fun refresh()=update("screen")
    fun poll()=update("status")
    fun scroll(offset:Int)=update("scroll",JSONObject().put("offset",offset.coerceAtLeast(0)))
    fun resize(rows:Int,cols:Int)=update("resize",JSONObject().put("rows",rows).put("cols",cols))
    fun encode(key:String,text:String=""):String? {
        if(released || phase!="open") return null
        val result=request("input",JSONObject().put("key",key).put("text",text))
        return if(result.optBoolean("ok")) result.getString("data") else null
    }
    override fun close() {
        if(!released) {
            released=true
            picture=null
            phase="closed"
            request("release")
        }
    }
}

@Composable
private fun TerminalGrid(model:TerminalModel, modifier:Modifier, resize:(Int,Int)->Unit) {
    val (font,cw,ch)=with(LocalDensity.current) {
        val px=14.sp.toPx()
        Triple(px,px*0.62f,px*1.45f)
    }
    val paint=remember(font) { Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface=Typeface.MONOSPACE
        textSize=font
    } }
    BoxWithConstraints(modifier.background(Color(0xff11151d)).padding(8.dp)) {
        val cols=(constraints.maxWidth/cw).toInt().coerceIn(8,240)
        val rows=(constraints.maxHeight/ch).toInt().coerceIn(2,100)
        LaunchedEffect(model,rows,cols,model.phase) {
            if(model.phase=="open" && model.resize(rows,cols)) resize(rows,cols)
        }
        val picture=model.picture
        Canvas(Modifier.fillMaxSize().semantics {contentDescription="终端输出"}) {
            val grid=picture?.optJSONArray("rows") ?: return@Canvas
            val canvas=drawContext.canvas.nativeCanvas
            for(y in 0 until grid.length()) {
                val line=grid.getJSONArray(y)
                for(i in 0 until line.length()) {
                    val run=line.getJSONObject(i)
                    val style=run.getJSONObject("style")
                    val x=run.getInt("col")*cw
                    val width=run.getInt("width")*cw
                    paint.color=style.getInt("bg") or 0xff000000.toInt()
                    canvas.drawRect(x,y*ch,x+width,(y+1)*ch,paint)
                    paint.color=style.getInt("fg") or 0xff000000.toInt()
                    paint.isFakeBoldText=style.getBoolean("bold")
                    paint.isUnderlineText=style.getBoolean("underline")
                    paint.textSkewX=if(style.getBoolean("italic")) -0.2f else 0f
                    val text=run.getString("text")
                    val saved=canvas.save()
                    canvas.translate(x,y*ch)
                    canvas.scale(width/paint.measureText(text).coerceAtLeast(1f),1f)
                    canvas.drawText(text,0f,(ch-paint.ascent()-paint.descent())/2,paint)
                    canvas.restoreToCount(saved)
                }
            }
            picture.optJSONArray("cursor")?.let {
                val y=it.getInt(0)*ch
                val x=it.getInt(1)*cw
                paint.color=0xff7de0d5.toInt()
                canvas.drawRect(x,y,x+2.dp.toPx(),y+ch,paint)
            }
        }
    }
}

@Composable
internal fun TerminalPanel(model:TerminalModel, send:(String)->Boolean, resize:(Int,Int)->Unit, exit:()->Unit) {
    var draft by remember(model,model.phase){mutableStateOf("")}
    var failed by remember(model,model.phase){mutableStateOf(false)}
    fun leave(){draft="";model.close();exit()}
    BackHandler {leave()}
    DisposableEffect(model){onDispose{model.close()}}
    LaunchedEffect(model,model.phase){
        while(model.phase in listOf("waiting","opening")){
            kotlinx.coroutines.delay(500)
            model.poll()
        }
    }
    val offset=model.picture?.optInt("offset") ?: 0
    fun key(name:String,text:String=""):Boolean {
        val payload=model.encode(name,text) ?: return false
        if(!send(payload)) {failed=true;return false}
        failed=false
        return true
    }
    fun commit() {if(draft.isNotEmpty() && key("text",draft))draft=""}
    Column(Modifier.fillMaxSize().imePadding().padding(horizontal=12.dp)) {
        Row(Modifier.fillMaxWidth(),verticalAlignment=androidx.compose.ui.Alignment.CenterVertically) {
            Text("远程终端",Modifier.weight(1f),style=MaterialTheme.typography.titleMedium)
            if(offset>0) TextButton(onClick={model.scroll(0)}) {Text("回到最新")}
            TextButton(onClick=::leave){Text("关闭终端")}
        }
        if(model.phase!="open") {
            Text(when(model.phase){
                "waiting"->"等待对方允许本次终端连接"
                "opening"->"已获准，正在打开终端"
                "denied"->"对方未同意或已撤销授权"
                "expired"->"本次授权请求已超时"
                "closed"->"终端已关闭"
                else->"终端连接异常，已停止输入"
            })
            return@Column
        }
        TerminalGrid(model,Modifier.weight(1f).fillMaxWidth(),resize)
        if(failed) Text("输入发送失败，请确认连接状态",color=MaterialTheme.colorScheme.error)
        Row(Modifier.horizontalScroll(rememberScrollState())) {
            val page=model.picture?.optJSONArray("rows")?.length() ?: 10
            TextButton(onClick={model.scroll(offset+page)}){Text("上翻")}
            TextButton(onClick={model.scroll(offset-page)},enabled=offset>0){Text("下翻")}
            for((label,name) in listOf("Ctrl+C" to "ctrl-c","Tab" to "tab","Esc" to "escape",
                "↑" to "up","↓" to "down","←" to "left","→" to "right","退格" to "backspace",
                "Ctrl+D" to "ctrl-d","Ctrl+L" to "ctrl-l")){
                TextButton(enabled=offset==0,onClick={key(name)}){Text(label)}
            }
        }
        Row(Modifier.fillMaxWidth(),verticalAlignment=androidx.compose.ui.Alignment.CenterVertically){
            OutlinedTextField(draft,{value->
                if(value.toByteArray().size<=4096 && value.none{it.isISOControl() || it in '\u2028'..'\u202e'}) draft=value
            },enabled=offset==0,singleLine=true,label={Text("输入文字")},modifier=Modifier.weight(1f).onPreviewKeyEvent {
                if(it.key!=Key.Enter) false else {
                    if(it.type==KeyEventType.KeyDown) {if(draft.isEmpty()) key("enter") else commit()}
                    true
                }
            },keyboardOptions=KeyboardOptions(keyboardType=KeyboardType.Password),
                visualTransformation=PasswordVisualTransformation())
            TextButton(enabled=offset==0 && draft.isNotEmpty(),onClick=::commit){Text("发送")}
            Button(enabled=offset==0 && draft.isEmpty(),onClick={key("enter")}){Text("回车")}
        }
    }
}

internal fun terminalSupported(peer:JSONObject?):Boolean =
    peer!=null && peer.optBoolean("online") && peer.optString("id").matches(Regex("[0-9]{10}")) &&
        peer.optString("os") in listOf("macos","windows") &&
        peer.hasCapability("host") && peer.hasCapability("terminal") && !peer.hasCapability("view_only")

internal fun terminalAvailable() = Remote.available && !MobileInbox.active &&
    !AccountShare.active && !AccountShare.pending && !localShareBusy

/** Only a fresh, foreground terminal may own this transport. Never close a viewer. */
private class TerminalLink(val peer:String) {
    val model=TerminalModel(peer,java.security.SecureRandom().nextInt(Int.MAX_VALUE)+1)
    private var started=false
    private var stopped=false
    private fun send(op:String,text:String="",data:JSONObject=JSONObject()) =
        Remote.send(op,text,data.put("terminal_id",model.id))

    fun start(root:String,local:String,auth:JSONObject,token:String):Boolean {
        val rows=auth.optJSONArray("devices") ?: return false
        val target=(0 until rows.length()).asSequence().mapNotNull { rows.optJSONObject(it) }
            .firstOrNull { it.optString("id")==peer }
        if(stopped || started || !terminalAvailable() || peer==local || auth.has("error") ||
            token.isBlank() || auth.optString("token")!=token || !terminalSupported(target)) return false
        if(!Remote.send("init",local,JSONObject().put("root",root)) ||
            !Remote.send("auth","",JSONObject(auth.toString()))) return false
        started=send("terminal_connect",peer)
        if(!started) Remote.send("auth")
        return started
    }
    fun stop() {
        if(stopped) return
        stopped=true
        if(started && send("terminal_stop")) Remote.send("auth")
        started=false
    }
    fun abort() {
        stop()
        model.interrupt()
    }
    fun input(text:String):Boolean {
        if(started && model.phase=="open" && send("terminal_input",text)) return true
        abort()
        return false
    }
    fun resize(rows:Int,cols:Int) {
        if(!started || !send("terminal_resize",data=JSONObject().put("rows",rows).put("cols",cols))) abort()
    }
    fun pump():Boolean {
        if(!started) return false
        var bytes=0
        for(i in 0 until 32) {
            val raw=Remote.read(5) ?: break
            val event=JSONObject(raw.decodeToString())
            if(!model.transport(event)) { abort();return false }
            if(event.optString("name")=="terminal_grant" && !send("terminal_open")) {
                abort();return false
            }
            bytes+=raw.size
            if(model.phase!="open" && model.phase!="opening") break
            if(bytes>=128*1024) break
        }
        if(model.phase=="open" && bytes>0 && !model.refresh()) abort()
        return model.phase in listOf("waiting","opening","open")
    }
}

@Composable
internal fun TerminalSession(who:JSONObject, token:String, peer:String, current:Boolean, tablet:Boolean,
                             sync:(JSONObject)->JSONObject, exit:()->Unit) {
    val context=androidx.compose.ui.platform.LocalContext.current.applicationContext
    val lifecycle=LocalLifecycleOwner.current.lifecycle
    val link=remember(peer,token){TerminalLink(peer)}
    val valid=current && terminalAvailable()
    DisposableEffect(link,lifecycle) {
        val observer=LifecycleEventObserver { _,event ->
            if(event==Lifecycle.Event.ON_STOP) link.abort()
        }
        lifecycle.addObserver(observer)
        onDispose {
            lifecycle.removeObserver(observer)
            link.stop()
            link.model.close()
        }
    }
    LaunchedEffect(link,valid) {
        try {
            if(!valid) {link.abort();return@LaunchedEffect}
            val args=directoryRequest(who,token,tablet,systemDeviceName(context))
            val verified=withContext(Dispatchers.IO){sync(args)}
            if(!lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) ||
                !link.start(context.filesDir.absolutePath,who.getString("id"),verified,token)) {
                link.abort();return@LaunchedEffect
            }
            while(link.pump()) delay(if(link.model.phase=="open")16L else 60L)
        } catch(e:CancellationException) {throw e}
        catch(_:Exception) {link.abort()}
        finally {link.stop()}
    }
    TerminalPanel(link.model,link::input,link::resize){link.stop();exit()}
}
