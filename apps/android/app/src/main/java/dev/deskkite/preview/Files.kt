package dev.deskkite.preview

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.SystemClock
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.util.Base64
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import java.io.File
import java.nio.file.Files
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.*
import org.json.JSONObject

internal object FileCore {
    external fun step(id:Long,op:Int,path:String,bytes:ByteArray):ByteArray?
}

private val serial=AtomicLong()
private const val LIMIT=512L*1024*1024
internal fun fileHello()=ByteArray(21){1}.also{"DKF1".toByteArray().copyInto(it);it[4]=0}
internal fun sendFilePacket(p:ByteArray)=Remote.send("file",Base64.encodeToString(p,Base64.NO_WRAP),JSONObject().put("route",0))
private fun cancelFor(p:ByteArray)=p.copyOf(21).also{it[4]=6}

private suspend fun stage(c:Context,dir:File,uri:Uri,id:Long):File {
    require(uri.scheme=="content")
    val key=OpenableColumns.DISPLAY_NAME
    val cr=c.contentResolver
    val name=requireNotNull(cr.query(uri,arrayOf(key),null,null,null)?.use{
        if(it.moveToFirst())it.getString(it.getColumnIndexOrThrow(key)) else null
    })
    require(FileCore.step(id,6,name,byteArrayOf())!=null)
    val f=File(dir,name)
    require(f.parentFile==dir && f.createNewFile())
    val max=minOf(LIMIT,dir.usableSpace-8388608)
    requireNotNull(cr.openInputStream(uri)).use{input->
        f.outputStream().use{out->
            val buf=ByteArray(65536)
            var n=0L
            while(true){
                currentCoroutineContext().ensureActive()
                val count=input.read(buf)
                if(count<0)break
                n+=count
                require(count>0 && n<=max)
                out.write(buf,0,count)
            }
        }
    }
    return f
}

// The UI process owns all file transfers. Run recovery before it creates any new staging area.
internal object TransferRecovery {
    private var checked = false
    private val stagingName = Regex("dk-transfer-[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}")

    private fun removeStaleDirectories(parent: File?) {
        for (dir in parent?.listFiles().orEmpty()) {
            if (!stagingName.matches(dir.name) ||
                !Files.isDirectory(dir.toPath(), java.nio.file.LinkOption.NOFOLLOW_LINKS)) continue
            // Transfer staging contains flat files only. Never traverse directory symlinks.
            val entries = dir.listFiles() ?: continue
            if (entries.any { Files.isDirectory(it.toPath(), java.nio.file.LinkOption.NOFOLLOW_LINKS) }) continue
            entries.forEach { it.delete() }
            dir.delete()
        }
    }

    @Synchronized
    fun prepare(context: Context) {
        if (checked) return
        removeStaleDirectories(context.cacheDir)
        if (Build.VERSION.SDK_INT >= 29) {
            @Suppress("DEPRECATION")
            val collection = MediaStore.setIncludePending(MediaStore.Downloads.EXTERNAL_CONTENT_URI)
            // Restrict deletion in the provider itself, including ownership and publication state.
            try {
                context.contentResolver.delete(collection,
                    "is_pending=1 AND relative_path=? AND owner_package_name=?",
                    arrayOf("Download/DeskKite/", context.packageName))
            } catch (error: RuntimeException) {
                android.util.Log.w("DeskKite", "Pending download cleanup unavailable", error)
            }
        }
        context.getExternalFilesDir(null)?.let { removeStaleDirectories(File(it, ".transfer-staging")) }
        checked = true
    }
}

internal suspend fun writeFile(source: File, output: java.io.OutputStream) {
    source.inputStream().use { input ->
        val buffer = ByteArray(65536)
        while (true) {
            currentCoroutineContext().ensureActive()
            val count = input.read(buffer)
            if (count < 0) break
            output.write(buffer, 0, count)
        }
    }
}

internal suspend fun saveToAppDownloads(c: Context, f: File): String {
    val dir=requireNotNull(c.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS))
    // Cache and external storage may be different filesystems. Publish only a complete copy.
    val parent = File(requireNotNull(c.getExternalFilesDir(null)), ".transfer-staging")
    check(parent.isDirectory || parent.mkdirs())
    val scratch = File(parent, "dk-transfer-" + java.util.UUID.randomUUID())
    check(scratch.mkdir())
    val copy = File(scratch, "data")
    try {
        copy.outputStream().use { writeFile(f, it) }
        currentCoroutineContext().ensureActive()
        Files.move(copy.toPath(),File(dir,f.name).toPath())
    } finally {
        copy.delete()
        scratch.delete()
    }
    return "已保存到应用下载目录"
}

internal data class SavedDownload(val displayName: String?, val message: String)

private suspend fun publish(c: Context, f: File): SavedDownload {
    if (Build.VERSION.SDK_INT < 29) return SavedDownload(f.name, saveToAppDownloads(c, f))
    val cr=c.contentResolver
    val uri=requireNotNull(cr.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI,ContentValues().apply{
        put(MediaStore.MediaColumns.DISPLAY_NAME,f.name)
        put(MediaStore.MediaColumns.MIME_TYPE,"application/octet-stream")
        put(MediaStore.MediaColumns.RELATIVE_PATH,Environment.DIRECTORY_DOWNLOADS+"/DeskKite")
        put(MediaStore.MediaColumns.IS_PENDING,1)
    }))
    try{
        requireNotNull(cr.openOutputStream(uri)).use { writeFile(f, it) }
        currentCoroutineContext().ensureActive()
        check(cr.update(uri,ContentValues().apply{put(MediaStore.MediaColumns.IS_PENDING,0)},null,null)==1)
    }catch(e:Throwable){
        runCatching{cr.delete(uri,null,null)}
        throw e
    }
    // MediaStore can disambiguate a filename when publishing the pending item.
    // The transfer is already saved even if its metadata is temporarily unavailable.
    val displayName = try {
        cr.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) cursor.getString(0)?.takeIf { it.isNotBlank() } else null
        }
    } catch (error: RuntimeException) {
        android.util.Log.w("DeskKite", "Saved download name unavailable", error)
        null
    }
    return SavedDownload(displayName, "已保存到下载 / DeskKite")
}

internal fun fileTimeoutMessage(kind: Int): String = when (kind) {
    1 -> "等待对方接收超时，请确认对方已准备好后重新发送"
    4 -> "未收到保存回执，请先确认对方是否已保存"
    else -> "文件传输超时，请检查连接后重新发送"
}

private enum class TransferPhase { Sending, Receiving, Publishing, PublishingToFolder, WaitingForReceipt }

// Each FilePanel belongs to a single authenticated connection. Reuse
// only a receipt produced after publication, never the private staging file.
private val retryGaps = longArrayOf(3000, 7000, 15000, 25000)

private class SavedReceipt(packet: ByteArray, private val savedAt: Long) {
    private val receipt = packet.copyOf()
    private val finish = receipt.copyOf().also { it[4] = 4 }
    private var replies = 0

    fun reply(packet: ByteArray, now: Long): ByteArray? {
        if (now - savedAt !in 0L until 120000L || replies >= retryGaps.size ||
            !packet.contentEquals(finish)) return null
        replies++
        return receipt.copyOf()
    }
}

internal class FilePanel(
    private val context: Context,
    private val writePacket: (ByteArray) -> Boolean = ::sendFilePacket,
    private val readPacket: () -> ByteArray? = { Remote.read(4) },
    private val clock: () -> Long = SystemClock::elapsedRealtime
) {
    var visible by mutableStateOf(false)
    var ready by mutableStateOf(false)
    var note by mutableStateOf("")
    var name by mutableStateOf("")
    var total by mutableLongStateOf(0)
    var done by mutableLongStateOf(0)
    var offer by mutableStateOf<ByteArray?>(null)
    private var phase by mutableStateOf<TransferPhase?>(null)
    val busy: Boolean get() = phase != null
    val canCancel: Boolean get() = busy && phase != TransferPhase.Publishing && phase != TransferPhase.PublishingToFolder
    var picking by mutableStateOf(false)
    val interruptionNote: String? get() = when (phase) {
        TransferPhase.Sending -> "文件发送中断。重连后，请重新选择文件发送。"
        TransferPhase.WaitingForReceipt -> "未收到保存回执。重新发送前，请先确认对方是否已保存。"
        TransferPhase.Publishing -> "保存结果尚未确认。请先检查本机下载目录。"
        TransferPhase.PublishingToFolder -> "保存结果尚未确认。请先检查所选文件夹。"
        TransferPhase.Receiving -> if (done < total) "文件未收完。重连后，请让对方重新发送。"
            else "文件尚未保存。重连后，请让对方重新发送。"
        null -> if (offer != null) "接收请求已失效。重连后，请让对方重新发送。" else null
    }
    private var savedReceipt: SavedReceipt? = null
    val waitingForReceipt: Boolean get() = phase == TransferPhase.WaitingForReceipt
    private var folderOffer: ByteArray? = null
    private var active:Job?=null
    private var wire:ByteArray?=null
    private var since=0L
    private var closed=false

    fun open(){
        if(closed)return
        visible=true
        if(ready || busy)return
        since=SystemClock.elapsedRealtime()
        note=if(writePacket(fileHello()))"正在确认对端支持…" else "本次连接不允许传输文件"
    }
    fun cancel(reason:String="传输已取消",notify:Boolean=true){
        val outcome = if (waitingForReceipt && !closed) fileTimeoutMessage(4) else reason
        savedReceipt = null
        if(notify)(wire ?: offer)?.let{writePacket(cancelFor(it))}
        active?.cancel()
        active=null;wire=null;offer=null;phase=null;picking=false;folderOffer=null;note=outcome
    }
    fun close(){
        closed=true;visible=false;ready=false;cancel("",false)
    }
    fun revoked(closePanel:Boolean=false){
        if(closePanel)visible=false
        ready=false;cancel("对端已关闭文件传输",false)
    }
    private fun read():ByteArray?{
        val raw=readPacket() ?: return null
        if(raw.size<25 || (0..3).any{raw[it]!=0.toByte()})return null
        return raw.copyOfRange(4,raw.size)
    }
    suspend fun listen(){
        while(!closed){
            delay(if(busy)100 else 40)
            if(closed || busy)continue
            val now=SystemClock.elapsedRealtime()
            if(offer!=null && now-since>60000)cancel("接收请求已过期，请让对方重新发送")
            if(!ready && note=="正在确认对端支持…" && now-since>8000)note="文件通道未响应，请检查双方版本和文件权限后重新检测"
            val p=read() ?: continue
            if (ready && p[4].toInt() == 4) {
                savedReceipt?.reply(p, clock())?.let { writePacket(it) }
                continue
            }
            when(p[4].toInt()){
                0->if(visible && p.contentEquals(fileHello())){ready=true;note="对端已就绪"}
                1->{
                    val desc=FileCore.step(0,4,"",p)?.let{JSONObject(String(it))}
                    if(!ready || picking || offer!=null || desc==null || desc.getLong("size")>LIMIT){
                        writePacket(cancelFor(p))
                        if(ready && offer==null && !picking)note="文件名不受支持或大小超过 512 MiB"
                    }else{
                        name=desc.getString("name");total=desc.getLong("size");done=0
                        savedReceipt = null
                        offer=p;since=now;note="对端请求发送文件";visible=true
                    }
                }
                6->if(offer?.let{cancelFor(it).contentEquals(p)}==true)cancel("对端已取消",false)
            }
        }
    }
    fun beginFolderChoice(): Boolean {
        val pending = offer ?: return false
        if (closed || !visible || !ready || busy || picking) return false
        folderOffer = pending
        picking = true
        return true
    }

    fun finishFolderChoice(scope: CoroutineScope, pending: ByteArray, folder: Uri?) {
        if (folderOffer !== pending) return
        folderOffer = null
        picking = false
        if (folder != null && offer === pending) start(scope, null, folder)
    }

    fun start(scope:CoroutineScope,uri:Uri?, folder: Uri? = null){
        val pending=offer
        if(closed || !visible || !ready || busy || picking || (uri==null)==(pending==null))return
        if(folder!=null && (pending==null || !android.provider.DocumentsContract.isTreeUri(folder)))return
        savedReceipt = null
        val id=serial.incrementAndGet()
        phase = if (pending == null) TransferPhase.Sending else TransferPhase.Receiving
        wire=pending;offer=null;done=0
        if(uri!=null){name="";total=0}
        note="正在准备文件…"
        active=scope.launch{
            val dir=File(context.cacheDir,"dk-transfer-"+java.util.UUID.randomUUID())
            try{
                var next=withContext(Dispatchers.IO){
                    TransferRecovery.prepare(context)
                    check(dir.mkdir())
                    if(uri!=null){
                        val f=stage(context,dir,uri,id)
                        requireNotNull(FileCore.step(id,1,f.absolutePath,byteArrayOf()))
                    }else{
                        require(total<=(dir.usableSpace-8388608)/2)
                        requireNotNull(FileCore.step(id,2,dir.absolutePath,requireNotNull(pending)))
                    }
                }
                if(uri!=null){
                    val desc=JSONObject(String(requireNotNull(FileCore.step(id,4,"",next))))
                    name=desc.getString("name");total=desc.getLong("size");wire=next
                }
                while(isActive){
                    if(next.isEmpty()){note="对端已校验并保存";break}
                    if(next[4].toInt()==5){
                        phase = if (folder == null) TransferPhase.Publishing else TransferPhase.PublishingToFolder
                        note="正在保存文件…"
                        val saved = withContext(Dispatchers.IO) {
                            val source = File(dir, name)
                            if (folder == null) publish(context, source)
                            else publishToSelectedFolder(context, source, folder)
                        }
                        savedReceipt = SavedReceipt(next, clock())
                        name=saved.displayName.orEmpty()
                        note=if(writePacket(next))saved.message else "已保存，未能发送回执"
                        break
                    }
                    check(writePacket(next))
                    note = when (next[4].toInt()) {
                        1 -> "等待对端确认"
                        4 -> {
                            phase = TransferPhase.WaitingForReceipt
                            "等待对方保存回执…"
                        }
                        else -> if (uri == null) "正在接收" else "正在发送"
                    }
                    var lastSend = clock()
                    val deadline = lastSend + 60000
                    var retries = 0
                    val canRetryAck = next[4].toInt() == 2
                    while(true){
                        val now = clock()
                        if (now >= deadline) {
                            wire?.let { writePacket(cancelFor(it)) }
                            note = fileTimeoutMessage(next[4].toInt())
                            return@launch
                        }
                        val data=read()
                        if (data == null) {
                            if ((canRetryAck || waitingForReceipt) && retries < retryGaps.size &&
                                now - lastSend >= retryGaps[retries]) {
                                if (canRetryAck) {
                                    val retry = withContext(Dispatchers.IO) {
                                        FileCore.step(id, 7, "", byteArrayOf())
                                    }
                                    if (retry != null && writePacket(retry)) note = "正在重新确认接收进度…"
                                } else {
                                    if (!writePacket(next)) {
                                        note = fileTimeoutMessage(4)
                                        return@launch
                                    }
                                    note = "正在重新确认对方是否已保存…"
                                }
                                lastSend = now
                                retries++
                            }
                            delay(8)
                            continue
                        }
                        if(data[4].toInt()==1){writePacket(cancelFor(data));continue}
                        if(!data.copyOfRange(5,21).contentEquals(requireNotNull(wire).copyOfRange(5,21)))continue
                        if (data[4].toInt() == 6) {
                            note = if (waitingForReceipt) fileTimeoutMessage(4) else "对端已取消"
                            return@launch
                        }
                        val result = withContext(Dispatchers.IO) {
                            requireNotNull(FileCore.step(id, 8, "", data))
                        }
                        when (result.firstOrNull()?.toInt()) {
                            0 -> continue // delayed duplicate
                            1 -> {
                                // Re-send the cached block without starting a new deadline.
                                check(writePacket(result.copyOfRange(1, result.size)))
                                note = "正在补发未收到的数据…"
                                continue
                            }
                        }
                        next = result
                        when (data[4].toInt()) {
                            3 -> done += data.size - 29
                            2, 7 -> done = java.nio.ByteBuffer.wrap(data, data.size - 8, 8).long
                        }
                        break
                    }
                }
            }catch(e:CancellationException){throw e}
            catch(e:Exception){
                ensureActive()
                wire?.let{writePacket(cancelFor(it))}
                note = if (waitingForReceipt) fileTimeoutMessage(4) else "传输失败，请检查文件、空间和连接后重试"
            }finally{
                if(active===coroutineContext[Job]){wire=null;active=null;phase=null}
                withContext(NonCancellable+Dispatchers.IO){
                    FileCore.step(id,5,"",byteArrayOf())
                    dir.deleteRecursively()
                }
            }
        }
    }
}

@Composable internal fun FilesDialog(panel:FilePanel, deviceName: String, returnToDevice: (() -> Unit)? = null, receiverOnly: Boolean = false){
    val scope=rememberCoroutineScope()
    val picker=rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()){uri->
        if(panel.picking){
            panel.picking=false
            if(uri!=null)panel.start(scope,uri)
        }
    }
    fun dismiss(){
        if (panel.busy || panel.offer != null || panel.picking) return
        panel.visible=false
        returnToDevice?.invoke()
    }
    AlertDialog(onDismissRequest={dismiss()},title={Text("文件传输")},text={
        Column(Modifier.verticalScroll(rememberScrollState()),verticalArrangement=Arrangement.spacedBy(10.dp)){
            Text(deviceName, style = MaterialTheme.typography.titleSmall)
            if(panel.name.isNotEmpty()){
                Text(panel.name,style=MaterialTheme.typography.titleSmall)
                Text(android.text.format.Formatter.formatFileSize(androidx.compose.ui.platform.LocalContext.current,panel.total))
            }
            Text(panel.note)
            panel.offer?.let { pending ->
                key(pending) {
                    val folderPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { folder ->
                        panel.finishFolderChoice(scope, pending, folder)
                    }
                    OutlinedButton(onClick = {
                        if (panel.beginFolderChoice()) {
                            runCatching { folderPicker.launch(null) }.onFailure {
                                panel.finishFolderChoice(scope, pending, null)
                                panel.note = "无法打开系统文件夹选择器"
                            }
                        }
                    }, enabled = !panel.picking) { Text("选择其他文件夹接收") }
                }
            }
            if(panel.busy && panel.total>0)LinearProgressIndicator(
                progress={panel.done.toFloat()/panel.total},modifier=Modifier.fillMaxWidth())
            if(!panel.busy && panel.offer==null)Text("每次传输一个文件，最大 512 MiB。接收前需要确认。",style=MaterialTheme.typography.bodySmall)
        }
    },confirmButton={
        when{
            panel.busy->TextButton({panel.cancel()}, enabled = panel.canCancel){Text(if (panel.waitingForReceipt) "停止等待" else "取消传输")}
            panel.offer!=null->Button({panel.start(scope,null)}, enabled = !panel.picking){Text(if(Build.VERSION.SDK_INT>=29)"接收到下载" else "接收到应用目录")}
            receiverOnly -> Unit
            panel.ready->Button({
                panel.picking=true
                runCatching{picker.launch(arrayOf("*/*"))}.onFailure{panel.picking=false;panel.note="无法打开文件选择器"}
            },enabled=!panel.picking){Text("选择文件")}
            else->TextButton({panel.open()}){Text("重新连接")}
        }
    },dismissButton={
        if(panel.offer!=null)TextButton({panel.cancel("已拒绝接收")}){Text("拒绝")}
        else if(!panel.busy)TextButton({dismiss()}){Text(if (receiverOnly) "关闭" else if (returnToDevice == null) "返回桌面" else "返回设备")}
    })
}
