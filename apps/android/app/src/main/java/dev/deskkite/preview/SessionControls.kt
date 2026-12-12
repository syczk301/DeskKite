package dev.deskkite.preview

import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.isActive
import android.app.Activity
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import androidx.compose.foundation.background
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import kotlin.math.roundToInt

@Composable
internal fun RetrySession(reason: String, interruptedFileNote: String? = null, retry: (Boolean) -> Unit) {
    val context = LocalContext.current.applicationContext
    val manager = remember(context) { context.getSystemService(android.net.ConnectivityManager::class.java) }
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    fun defaultRoute(): Boolean? = try {
        manager?.let { it.activeNetwork != null }
    } catch (_: SecurityException) {
        null
    }
    var available by remember(manager) { mutableStateOf(defaultRoute()) }
    var wasOffline by remember(manager) { mutableStateOf(available == false) }
    fun update(connected: Boolean?) {
        available = connected
        if (connected == false) wasOffline = true
    }
    // A default-network callback registered during teardown can miss the loss.
    // Recheck while this failure page is visible. LAN routes need no internet validation.
    LaunchedEffect(manager, lifecycle) {
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.STARTED) {
            while (kotlinx.coroutines.currentCoroutineContext().isActive) {
                update(kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { defaultRoute() })
                kotlinx.coroutines.delay(1000)
            }
        }
    }
    fun tryAgain(viaRelay: Boolean) {
        val connected = defaultRoute()
        update(connected)
        if (connected != false) retry(viaRelay)
    }

    @Composable
    fun Explanation() {
        val colors = MaterialTheme.colorScheme
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(reason, style = MaterialTheme.typography.titleMedium, color = colors.onSurface)
            if (available == false || (available == true && wasOffline)) {
                Text(if (available == false) "本机网络已断开，恢复网络后可重试" else "本机网络已恢复，可以重试",
                    Modifier.semantics { liveRegion = androidx.compose.ui.semantics.LiveRegionMode.Polite },
                    color = if (available == false) colors.error else colors.primary,
                    style = MaterialTheme.typography.bodyMedium)
            }
            if (interruptedFileNote != null) {
                Surface(color = colors.surfaceVariant, shape = MaterialTheme.shapes.medium) {
                    Text(interruptedFileNote, Modifier.fillMaxWidth().padding(12.dp),
                        style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant)
                }
            }
        }
    }

    @Composable
    fun Actions(stacked: Boolean) {
        val enabled = available != false
        @Composable fun Auto(modifier: Modifier) {
            Button(onClick = { tryAgain(false) }, enabled = enabled, modifier = modifier.heightIn(min = 48.dp),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 10.dp)) { Text("重试") }
        }
        @Composable fun Relay(modifier: Modifier) {
            OutlinedButton(onClick = { tryAgain(true) }, enabled = enabled, modifier = modifier.heightIn(min = 48.dp),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 10.dp)) { Text("用中转重试") }
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (stacked) {
                Auto(Modifier.fillMaxWidth())
                Relay(Modifier.fillMaxWidth())
            } else {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Auto(Modifier.weight(1f))
                    Relay(Modifier.weight(1.25f))
                }
            }
            Text("中转仅本次生效，会消耗服务器流量。", color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
        }
    }

    BoxWithConstraints(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        val wide = maxWidth >= 490.dp && maxHeight < 340.dp
        val scroll = rememberScrollState()
        val body = Modifier.widthIn(max = if (wide) 760.dp else 480.dp).fillMaxWidth()
            .verticalScroll(scroll).padding(horizontal = 20.dp, vertical = 16.dp)
        if (wide) {
            Row(body, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(24.dp)) {
                Box(Modifier.weight(1.35f)) { Explanation() }
                Box(Modifier.weight(1f)) { Actions(stacked = true) }
            }
        } else {
            val stack = minOf(maxWidth, 480.dp) - 40.dp < 202.dp * LocalDensity.current.fontScale
            Column(body, verticalArrangement = Arrangement.spacedBy(20.dp)) {
                Explanation()
                Actions(stacked = stack)
            }
        }
    }
}

@Composable
internal fun FileRetrySession(name: String, reason: String, note: String?, back: () -> Unit, retry: (Boolean) -> Unit) {
    val colors = MaterialTheme.colorScheme
    Column(Modifier.fillMaxSize().background(colors.background).safeDrawingPadding()) {
        Row(Modifier.fillMaxWidth().padding(start = 8.dp, end = 16.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            TextButton(onClick = back) { Text("返回设备") }
            Text(name, Modifier.weight(1f), style = MaterialTheme.typography.titleMedium, color = colors.onBackground,
                maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        }
        Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
            RetrySession(reason, note, retry)
        }
    }
}

internal fun displayLabels(screens: org.json.JSONArray): List<String> =
    List(screens.length()) { index ->
        val model = (screens.optJSONObject(index)?.opt("name") as? String)?.trim().orEmpty()
        val number = "显示屏 ${index + 1}"
        if (model.isEmpty()) number else "$number（$model）"
    }

@Composable
internal fun NextDisplayChoice(count: Int, current: Int, ready: Boolean, choose: (Int) -> Unit) {
    if (ready && count > 1 && current in 0 until count) {
        DropdownMenuItem(text = { Text("切换到下一个屏幕") }, onClick = { choose((current + 1) % count) })
    }
}

@Composable
internal fun DisplayChoices(labels: List<String>, current: Int, choose: (Int) -> Unit) {
    labels.forEachIndexed { i, label ->
        DropdownMenuItem(
            text = { Text(label, maxLines = 2, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) },
            modifier = Modifier.semantics { selected = i == current },
            trailingIcon = { if (i == current) Text("✓") },
            onClick = { choose(i) }
        )
    }
}

@Composable
internal fun DisplaySelector(labels: List<String>, current: Int, expanded: Boolean,
                            open: () -> Unit, dismiss: () -> Unit, choose: (Int) -> Unit) {
    val label = labels.getOrNull(current) ?: return
    val marker = Modifier.semantics { stateDescription = "当前显示屏 ${current + 1}" }
    Box(Modifier.widthIn(max = 208.dp)) {
        if (labels.size == 1) {
            Text(label, marker, maxLines = 1, color = MaterialTheme.colorScheme.onSurfaceVariant,
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        } else {
            TextButton(onClick = open, modifier = marker, contentPadding = PaddingValues(horizontal = 8.dp)) {
                Text(label, Modifier.weight(1f, fill = false), maxLines = 1,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                Spacer(Modifier.width(6.dp))
                val ink = LocalContentColor.current
                Canvas(Modifier.size(12.dp)) {
                    val mid = Offset(size.width * .5f, size.height * .67f)
                    drawLine(ink, Offset(size.width * .12f, size.height * .30f), mid, 1.5.dp.toPx())
                    drawLine(ink, mid, Offset(size.width * .88f, size.height * .30f), 1.5.dp.toPx())
                }
            }
            DropdownMenu(expanded, dismiss) { DisplayChoices(labels, current, choose) }
        }
    }
}

@Composable
internal fun SessionHeader(
    name: String, watchOnly: Boolean, syncing: Boolean, ready: Boolean,
    disconnect: () -> Unit, stopSync: () -> Unit, input: () -> Unit, openMenu: () -> Unit,
    menu: @Composable () -> Unit, networkStatus: () -> Unit, inputPaused: Boolean = false,
    display: @Composable () -> Unit = {}
) {
    androidx.compose.ui.layout.Layout(
        modifier = Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface).padding(horizontal = 8.dp),
        content = {
            HeaderAction("断开", disconnect)
            Row(verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(name, Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurface, maxLines = 1,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                if (watchOnly) Text(if (inputPaused) "远端已暂停键鼠" else "仅观看",
                    color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
            }
            display()
            if (syncing) HeaderAction("停止同步", stopSync)
            if (!watchOnly && ready) HeaderAction("输入", input)
            if (ready) IconButton(onClick = networkStatus, modifier = Modifier.size(48.dp)
                .semantics { contentDescription = "网络状态" }) {
                Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                    for (height in listOf(7.dp, 12.dp, 17.dp)) {
                        Box(Modifier.width(3.dp).height(height).background(Color(0xff43ad78), CircleShape))
                    }
                }
            }
            Box {
                HeaderAction("控制中心", openMenu, ready)
                menu()
            }
        }
    ) { items, limits ->
        val width = limits.maxWidth
        val loose = limits.copy(minWidth = 0, minHeight = 0)
        val identity = items[1]
        val actions = items.filterIndexed { index, _ -> index != 1 }.map { it.measure(loose) }
        val remaining = width - actions.sumOf { it.width }
        // Reserve readable space for the device before putting all buttons on its row.
        val inline = remaining >= identity.maxIntrinsicWidth(limits.maxHeight).coerceAtMost(220.dp.roundToPx())
        val nameWidth = if (inline) remaining else width
        val label = identity.measure(loose.copy(minWidth = nameWidth, maxWidth = nameWidth))
        val rows = mutableListOf<MutableList<androidx.compose.ui.layout.Placeable>>()
        var usedWidth = 0
        val children = if (inline) listOf(actions.first(), label) + actions.drop(1) else actions
        for (child in children) {
            if (rows.isEmpty() || usedWidth + child.width > width) {
                rows.add(mutableListOf())
                usedWidth = 0
            }
            rows.last().add(child)
            usedWidth += child.width
        }
        val labelHeight = if (inline) 0 else label.height + 8.dp.roundToPx()
        val height = labelHeight + rows.sumOf { row -> row.maxOf { it.height } }
        layout(width, height.coerceIn(limits.minHeight, limits.maxHeight)) {
            if (!inline) label.placeRelative(0, (labelHeight - label.height) / 2)
            var y = labelHeight
            for (row in rows) {
                val rowHeight = row.maxOf { it.height }
                var x = 0
                for (child in row) {
                    child.placeRelative(x, y + (rowHeight - child.height) / 2)
                    x += child.width
                }
                y += rowHeight
            }
        }
    }
}

@Composable
private fun HeaderAction(label: String, click: () -> Unit, enabled: Boolean = true) {
    TextButton(onClick = click, enabled = enabled, colors = ButtonDefaults.textButtonColors(
        contentColor = MaterialTheme.colorScheme.primary,
        disabledContentColor = MaterialTheme.colorScheme.onSurface.copy(alpha = .38f))) {
        Text(label, maxLines = 1, softWrap = false)
    }
}

internal fun supportedWindowRate(fps:Int,rates:List<Float>):Float?{
    // Prefer a matching cadence; otherwise use a supported refresh rate high
    // enough to show the requested stream. Keep the current resolution.
    val valid=rates.filter{it.isFinite() && it>0}
    return valid.filter{it>=fps-0.1f}.minOrNull() ?: valid.maxOrNull()
}

@Composable
internal fun SessionRefreshRate(fps:Int){
    val window=(LocalContext.current as? Activity)?.window ?: return
    val display=androidx.compose.ui.platform.LocalView.current.display ?: return
    val config=androidx.compose.ui.platform.LocalConfiguration.current
    DisposableEffect(window,display.displayId,config,fps){
        val previous=window.attributes.preferredRefreshRate
        val rate=if(android.os.Build.VERSION.SDK_INT>=34)fps.toFloat() else{
            val current=display.mode
            supportedWindowRate(fps,display.supportedModes.filter{
                it.physicalWidth==current.physicalWidth && it.physicalHeight==current.physicalHeight
            }.map{it.refreshRate})
        }
        if(rate!=null && rate!=previous){
            window.attributes=window.attributes.apply{preferredRefreshRate=rate}
        }
        onDispose{
            if(rate!=null && rate!=previous && window.attributes.preferredRefreshRate==rate){
                window.attributes=window.attributes.apply{preferredRefreshRate=previous}
            }
        }
    }
}

@Composable
internal fun ImmersiveSession(enabled:Boolean) {
    val activity=LocalContext.current as? Activity ?: return
    DisposableEffect(activity,enabled) {
        val window=activity.window
        val bars=WindowInsetsCompat.Type.systemBars()
        val controller=WindowCompat.getInsetsController(window,window.decorView)
        val previous=controller.systemBarsBehavior
        if(enabled) {
            controller.systemBarsBehavior=WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            controller.hide(bars)
        }
        onDispose {
            if(enabled) {
                controller.systemBarsBehavior=previous
                controller.show(bars)
            }
        }
    }
}

internal class SessionDockPosition {
    var right by mutableStateOf(true)
    var fraction by mutableFloatStateOf(.35f)
}

@Composable
internal fun FloatingControls(position: SessionDockPosition, expanded:Boolean, tucked:Boolean, restore:()->Unit, open:()->Unit, menu:@Composable ()->Unit) {
    val activate by rememberUpdatedState(if(tucked) restore else open)
    // Leave both the display cutout and the system's back gesture unobstructed.
    BoxWithConstraints(Modifier.fillMaxSize().safeGesturesPadding().padding(6.dp),
        contentAlignment = AbsoluteAlignment.TopLeft) {
        val diameter=48.dp
        val spanX=with(LocalDensity.current){(maxWidth-diameter).toPx().coerceAtLeast(0f)}
        val spanY=with(LocalDensity.current){(maxHeight-diameter).toPx().coerceAtLeast(0f)}
        var drag by remember(spanX,spanY){mutableStateOf<Offset?>(null)}
        val resting=Offset(if(position.right) spanX else 0f,spanY*position.fraction)
        androidx.compose.ui.layout.Layout(modifier = Modifier.fillMaxSize(), content = {
            Box {
                Surface(
                    modifier=Modifier.size(diameter).semantics{contentDescription=if(tucked)"展开悬浮控制中心" else "悬浮控制中心"}
                        .pointerInput(spanX,spanY){
                            detectDragGestures(
                                onDragStart={drag=Offset(if(position.right) spanX else 0f,spanY*position.fraction)},
                                onDragCancel={drag=null},
                                onDragEnd={
                                    drag?.let{
                                        position.right=it.x>=spanX/2
                                        if(spanY>0)position.fraction=(it.y/spanY).coerceIn(0f,1f)
                                    }
                                    drag=null
                                }
                            ){change,delta->
                                change.consume()
                                val at=(drag?:resting)+delta
                                drag=Offset(at.x.coerceIn(0f,spanX),at.y.coerceIn(0f,spanY))
                            }
                        },
                    onClick={activate()},
                    shape=CircleShape, shadowElevation=if(tucked)0.dp else 4.dp,
                    color=when {
                        tucked -> Color.Transparent
                        expanded -> Color(0xff3478f6)
                        else -> Color(0xdc192233)
                    }
                ){
                    // Keep the full 48 dp touch target, including while moving the tab.
                    // A tap on the tab only restores it and cannot pass through to the desktop.
                    Canvas(Modifier.size(diameter)){
                        if(tucked){
                            val width=24.dp.toPx()
                            val left=if(position.right)size.width-width else 0f
                            val mid=Offset(left+width/2f,size.height/2f)
                            val dx=3.dp.toPx()*(if(position.right)-1 else 1)
                            val dy=6.dp.toPx()
                            drawRoundRect(Color(0xd4192233),Offset(left,4.dp.toPx()),
                                androidx.compose.ui.geometry.Size(width,size.height-8.dp.toPx()),
                                androidx.compose.ui.geometry.CornerRadius(width/2f))
                            for(sign in listOf(-1,1)){
                                drawLine(Color.White,mid+Offset(-dx,dy*sign),mid+Offset(dx,0f),
                                    2.dp.toPx(),androidx.compose.ui.graphics.StrokeCap.Round)
                            }
                        }else{
                            val inset=12.dp.toPx()
                            for(i in 0..2) {
                                val y=inset+(size.height-2*inset)*(.2f+.3f*i)
                                drawLine(Color.White,Offset(inset,y),Offset(size.width-inset,y),1.6.dp.toPx())
                                drawCircle(Color.White,3.dp.toPx(),Offset(inset+(size.width-2*inset)*(if(i==1).7f else .3f),y))
                            }
                        }
                    }
                }
                menu()
            }
        }) { children, limits ->
            val control = children.single().measure(limits.copy(minWidth = 0, minHeight = 0))
            layout(limits.maxWidth, limits.maxHeight) {
                val at = drag ?: resting
                control.place(at.x.roundToInt(), at.y.roundToInt())
            }
        }
    }
}


internal data class QuickKey(val label:String,val key:String,val modified:Boolean=false) {
    fun send(mac:Boolean,write:(String,org.json.JSONObject)->Boolean):Boolean {
        fun stroke(down:Boolean)=write(key,org.json.JSONObject().put("down",down)
            .put("ctrl",modified && !mac).put("cmd",modified && mac))
        // Legacy character releases need the same modifier mask as key-down.
        // Hold Ctrl explicitly on Windows until the associated key has been released.
        val holdCtrl=modified && !mac
        if(holdCtrl && !write("VK_CONTROL",org.json.JSONObject().put("down",true)))return false
        var released=true
        val sent=try{stroke(true) && stroke(false)}finally{
            if(holdCtrl)released=write("VK_CONTROL",org.json.JSONObject().put("down",false))
        }
        return sent && released
    }
}

@Composable
internal fun ShortcutPanel(mac:Boolean,close:()->Unit,send:(QuickKey)->Boolean) {
    var failure by remember{mutableStateOf(false)}
    var page by remember{mutableIntStateOf(0)}
    val groups=remember{listOf(
        listOf(
            QuickKey("全选","a",true),QuickKey("撤销","z",true),
            QuickKey("复制","c",true),QuickKey("粘贴","v",true),
            QuickKey("剪切","x",true),QuickKey("查找","f",true),
            QuickKey("Esc","VK_ESCAPE"),QuickKey("Tab","VK_TAB"),
            QuickKey("退格","VK_BACK"),QuickKey("回车","VK_RETURN")
        ).chunked(2),
        listOf(
            QuickKey("← 左","VK_LEFT"),QuickKey("右 →","VK_RIGHT"),
            QuickKey("↑ 上","VK_UP"),QuickKey("↓ 下","VK_DOWN"),
            QuickKey("Home","VK_HOME"),QuickKey("End","VK_END"),
            QuickKey("Page Up","VK_PRIOR"),QuickKey("Page Down","VK_NEXT"),
            QuickKey("空格","VK_SPACE"),QuickKey("Delete","VK_DELETE")
        ).chunked(2),
        (1..12).map{QuickKey("F$it","VK_F$it")}.chunked(3)
    )}
    AlertDialog(onDismissRequest=close,title={Text("远端快捷键")},
        text={
            Column(verticalArrangement=Arrangement.spacedBy(8.dp)){
                TabRow(selectedTabIndex=page){
                    listOf("常用","导航","功能键").forEachIndexed{i,title->
                        Tab(selected=page==i,onClick={page=i;failure=false},
                            modifier=Modifier.heightIn(min=48.dp)){
                            Text(title,style=MaterialTheme.typography.labelLarge)
                        }
                    }
                }
                if(failure)Text("发送失败，请检查连接",color=MaterialTheme.colorScheme.error)
                key(page){
                    Column(Modifier.weight(1f,fill=false).verticalScroll(rememberScrollState()),
                        verticalArrangement=Arrangement.spacedBy(4.dp)){
                        groups[page].forEach{row->
                            Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(8.dp)){
                                row.forEach{shortcut->
                                    FilledTonalButton(onClick={if(send(shortcut))close() else failure=true},
                                        modifier=Modifier.weight(1f).heightIn(min=48.dp),
                                        contentPadding=PaddingValues(horizontal=4.dp,vertical=6.dp)){
                                        Column(horizontalAlignment=Alignment.CenterHorizontally){
                                            Text(shortcut.label)
                                            if(shortcut.modified)Text((if(mac)"⌘ " else "Ctrl + ")+shortcut.key.uppercase(),
                                                style=MaterialTheme.typography.labelSmall)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        },confirmButton={TextButton(close){Text("取消")}})
}


// Preserve the selection, including reverse selections. No URI/intent coercion:
// pasting a file must never open its provider or send its local path.
internal fun insertText(field:TextFieldValue,clip:String):TextFieldValue {
    val from=field.selection.min
    val to=field.selection.max
    return TextFieldValue(field.text.replaceRange(from,to,clip),TextRange(from+clip.length))
}

internal fun plainClip(clip:android.content.ClipData?):String? {
    if(clip==null || clip.itemCount!=1)return null
    val item=clip.getItemAt(0)
    if(item.uri!=null || item.intent!=null)return null
    return item.text?.toString()?.takeUnless{it.isEmpty()}
}

// Keep the IME's UTF-16 ranges untouched until the user finishes composing.
// Count bytes of the actual transport text and never split a surrogate pair.
internal const val REMOTE_TEXT_LIMIT=4096
internal fun singleLineDraft(value:String)=value.replace("\r\n"," ")
    .replace('\r',' ').replace('\n',' ').replace('\t',' ')

internal fun draftIssue(value:String):String? = when {
    value.length>REMOTE_TEXT_LIMIT -> "最多 4096 字节，请分段输入"
    value.any{it.isISOControl()} -> "请移除不可见控制字符"
    !Charsets.UTF_8.newEncoder().canEncode(value) -> "文字含不完整字符，请重新输入"
    value.toByteArray().size>REMOTE_TEXT_LIMIT -> "最多 4096 字节，请分段输入"
    else -> null
}

@Composable
internal fun RemoteEditor(
    name:String,password:Boolean,close:()->Unit,
    readClipboard:()->String?,send:(String)->Boolean
){
    // Drafts live only in this dialog. Do not save them through activity restoration.
    var field by remember(password,name){mutableStateOf(TextFieldValue())}
    var error by remember(password,name){mutableStateOf<String?>(null)}
    var submitted by remember(password,name){mutableStateOf(false)}
    val focus=remember(password,name){FocusRequester()}
    // If the IME commits between layout and a tap, require a new tap on the
    // rendered value. Never use the previous preview for a new selection.
    val rendered=field
    val composing=!password && rendered.composition!=null
    val preview=remember(field.text,password){
        if(password)"" else singleLineDraft(field.text)
    }
    val needsPreview=!password && preview!=field.text
    val issue=remember(preview){draftIssue(preview)}
    val count=remember(preview){preview.toByteArray().size}
    fun dismiss(){
        if(submitted)return
        submitted=true
        field=TextFieldValue()
        close()
    }
    AlertDialog(
        onDismissRequest={dismiss()},
        properties=DialogProperties(securePolicy=if(password)SecureFlagPolicy.SecureOn else SecureFlagPolicy.Inherit),
        title={Text(if(password)"远控密码" else "发送文字")},
        text={
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
                verticalArrangement=Arrangement.spacedBy(8.dp)){
                Text(name,style=MaterialTheme.typography.labelLarge,maxLines=1,
                    overflow=androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                    color=MaterialTheme.colorScheme.onSurfaceVariant)
                OutlinedTextField(
                    value=field,
                    onValueChange={field=it;error=null},
                    modifier=Modifier.fillMaxWidth().focusRequester(focus),
                    singleLine=password,minLines=if(password)1 else 2,maxLines=if(password)1 else 5,
                    visualTransformation=if(password)PasswordVisualTransformation() else VisualTransformation.None,
                    keyboardOptions=if(password)KeyboardOptions(keyboardType=KeyboardType.Password,
                        autoCorrectEnabled=false) else KeyboardOptions.Default,
                    isError=error!=null || (!composing && issue!=null)
                )
                if(!password){
                    Text(when {
                        composing -> "请先选字，或确认当前拼写"
                        needsPreview -> "换行和制表符将转为空格 · $count / 4096 字节"
                        else -> "$count / 4096 字节"
                    },style=MaterialTheme.typography.bodySmall,color=MaterialTheme.colorScheme.onSurfaceVariant)
                }
                (error ?: issue?.takeUnless{composing})?.let{Text(it,color=MaterialTheme.colorScheme.error,
                    style=MaterialTheme.typography.bodySmall)}
                if(!password)Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){
                    TextButton({
                        if(field!=rendered || composing || submitted)return@TextButton
                        val clip=runCatching{readClipboard()}.getOrNull()
                        if(clip==null)error="剪贴板中没有可粘贴的文字"
                        else{
                            val clean=singleLineDraft(clip)
                            val proposed=insertText(field,clean)
                            error=draftIssue(singleLineDraft(proposed.text))
                            if(error==null)field=proposed
                        }
                        focus.requestFocus()
                    },enabled=!composing){Text("粘贴手机文字")}
                    TextButton({field=TextFieldValue();error=null;focus.requestFocus()},
                        enabled=field.text.isNotEmpty()){Text("清空")}
                }
            }
            LaunchedEffect(focus){focus.requestFocus()}
        },
        confirmButton={
            Button({
                if(!submitted && field==rendered && field.text.isNotEmpty()){
                    when{
                        composing -> {field=field.copy(composition=null);error=null}
                        issue!=null -> error=issue
                        needsPreview -> {field=TextFieldValue(preview,TextRange(preview.length));error=null}
                        send(field.text) -> dismiss()
                        else -> error=if(password)"连接请求未发出，请重试" else "文字未发出，请重试"
                    }
                }
            },enabled=field.text.isNotEmpty() && !submitted && (composing || issue==null)){
                Text(when{
                    password -> "连接"
                    composing -> "确认拼写"
                    needsPreview -> "预览单行"
                    else -> "发送"
                })
            }
        },
        dismissButton={TextButton({dismiss()}){Text("取消")}}
    )
}
