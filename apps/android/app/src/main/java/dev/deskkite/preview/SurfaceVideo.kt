package dev.deskkite.preview

import android.graphics.SurfaceTexture
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.view.Surface
import android.view.SurfaceHolder
import android.view.TextureView

/** One foreground viewer per process. Never retain an Activity or a decoded bitmap here. */
internal object SurfaceVideo : TextureView.SurfaceTextureListener, SurfaceHolder.Callback {
    // From API 34 MediaCodec guarantees one callback per rendered frame.
    val directLayer = Build.VERSION.SDK_INT>=34
    private var owner:SurfaceHolder?=null
    @Volatile private var textureOwner:SurfaceTexture?=null
    @Volatile var periodNs=16_666_667L
    private var lastRenderNs=0L
    private var awaitingSurface = false
    private var standbyTexture: SurfaceTexture? = null
    private var standbySurface: Surface? = null

    private fun releaseStandby() {
        standbySurface?.release()
        standbySurface = null
        standbyTexture?.release()
        standbyTexture = null
    }
    @Synchronized override fun surfaceCreated(holder:SurfaceHolder){
        if (!awaitingSurface && owner !== holder) detachOutput()
        owner = holder
        surface = holder.surface
        ready = holder.surface.isValid
        if (awaitingSurface) {
            awaitingSurface = false
            try {
                check(ready)
                track?.codec?.setOutputSurface(holder.surface)
                releaseStandby()
                lastRenderNs = 0L
            } catch (error: Exception) {
                report(error)
            }
        }
    }
    override fun surfaceChanged(holder:SurfaceHolder,format:Int,width:Int,height:Int){}
    @Synchronized override fun surfaceDestroyed(holder:SurfaceHolder){
        if (owner !== holder) return
        if (track?.inputSlots == null || failed) {
            detachOutput()
            return
        }
        // Keep decoding reference pictures while the Activity has no visible output.
        // The holder owns the old Surface. Only the next valid holder can render again.
        owner = null
        surface = null
        ready = false
        awaitingSurface = true
        try {
            // Some codecs keep dequeuing buffers even when render is false.
            // Switch the producer before Android abandons the holder's queue.
            val texture = SurfaceTexture(false)
            standbyTexture = texture
            val standby = Surface(texture)
            standbySurface = standby
            checkNotNull(track).codec.setOutputSurface(standby)
        } catch (error: Exception) {
            report(error)
        }
        synchronized(presentation) {
            outputPictures.fill(null)
            visible = null
            hold.reset()
        }
    }
    private fun detachOutput(){
        if(surface==null && !awaitingSurface)return
        val releaseSurface=textureOwner!=null
        val active=track!=null
        textureOwner=null
        owner=null
        ready=false
        stop()
        // Only TextureView's wrapper belongs to this object.
        if(releaseSurface)surface?.release()
        surface=null
        if(active)failed=true
    }
    data class Picture(val width:Int,val height:Int,val display:Int,val decoder:Decoder) {
        val hardware get() = decoder.hardware
    }
    data class Decoder(val format:String,val component:String,val hardware:Boolean)
    private data class Track(val id:Int,val screen:Int,val codec:MediaCodec,val decoder:Decoder,
        val inputSlots:java.util.ArrayDeque<Int>?)
    private external fun currentWorker():Boolean
    private external fun configure(avc:Boolean,hevc:Boolean):Boolean
    private var surface:Surface?=null
    private var track:Track?=null
    private var candidates=emptyMap<String,MediaCodecInfo>()
    private var thread:HandlerThread?=null
    private var pump:OutputPump?=null
    private var backgroundPolls=0L
    // Avoid blocking UI texture updates on codec input retries.
    // Only the decoder may acquire both locks, and always presentation last.
    private val presentation=Any()
    private val hold = FrameHold()
    fun sampleHold(display: Int): Long? = synchronized(presentation) {
        if (visible?.display == display) hold.sample(System.nanoTime()) else null
    }
    // The codec can release several buffers before Android presents any of them.
    // Retain only recent output metadata, never buffers. A delayed or repeated
    // notification must not publish the geometry of a different frame.
    private val outputTimesUs = LongArray(256)
    private val outputPictures = arrayOfNulls<Picture>(outputTimesUs.size)
    private var nextOutput = 0
    private var textureNotified = false

    private fun rememberOutput(timeUs: Long, picture: Picture) = synchronized(presentation) {
        outputTimesUs[nextOutput] = timeUs
        outputPictures[nextOutput] = picture
        nextOutput = (nextOutput + 1) % outputTimesUs.size
    }

    // Caller holds presentation. Both surfaces identify a buffer by its codec PTS.
    private fun presented(timeUs: Long) {
        var slot = nextOutput
        repeat(outputTimesUs.size) {
            slot = if (slot == 0) outputTimesUs.lastIndex else slot - 1
            if (outputTimesUs[slot] == timeUs) {
                val picture = outputPictures[slot] ?: return
                outputPictures[slot] = null
                if (visible != picture) hold.reset()
                hold.frame(System.nanoTime())
                visible = picture
                updates++
                return
            }
        }
    }
    private var output:Picture?=null
    // Keep filtering after the first frame. A trailing packet on the previous
    // display must never reopen its decoder on the currently visible texture.
    private var selected:Int?=null
    @Synchronized fun selectDisplay(display:Int) {
        selected=display
        if(track?.screen!=display)release()
    }
    @Volatile var visible:Picture?=null
        private set
    @Volatile var firstPacketAt: Long? = null
        private set
    @Volatile var failed=false
        private set
    @Volatile var ready=false
        private set
    @Volatile var lastFailure=""
        private set
    private class InputSlotTimeout(val queued:Long,val output:Long):Exception()
    private fun report(e:Exception){
        lastFailure=e.javaClass.simpleName+"@"+e.stackTrace.firstOrNull{it.fileName=="SurfaceVideo.kt"}?.lineNumber
        if(e is InputSlotTimeout)lastFailure+=" (submitted=${e.queued}, decoded=${e.output})"
        failed=true
        release()
    }
    private const val AVC="video/avc"
    private const val HEVC="video/hevc"
    private val info=MediaCodec.BufferInfo()
    private var lastPts=0L

    @Synchronized override fun onSurfaceTextureAvailable(texture:SurfaceTexture,w:Int,h:Int){
        if(textureOwner===texture)return
        detachOutput()
        textureOwner=texture
        surface=Surface(texture)
        ready=true
    }
    override fun onSurfaceTextureSizeChanged(texture:SurfaceTexture,w:Int,h:Int){}
    // Count texture updates independently of network and decoder throughput.
    // One generation per decoder. Counts describe distinct steps, not network FPS.
    data class Counters(val generation:Long,val timeNs:Long,val submitted:Long,val decoded:Long,
        val rendered:Long,val inputWaitUs:Long,val outputAgeUs:Long,val samples:Long,val backgroundPolls:Long=0)
    private var generation=0L
    private var submitted=0L
    private var decoded=0L
    private var inputWaitUs=0L
    private var outputAgeUs=0L
    private var samples=0L
    @Synchronized fun counters(display:Int):Counters? {
        if(visible?.display!=display || track?.screen!=display)return null
        return synchronized(presentation){
            Counters(generation,System.nanoTime(),submitted,decoded,updates,inputWaitUs,outputAgeUs,samples,backgroundPolls)
        }
    }
    private var updates=0L
    // TextureView may notify on the UI thread before RenderThread latches the
    // buffer (even for a lone first frame). The existing output pump rechecks
    // the timestamp without taking the UI thread's codec lock or adding a timer.
    private fun sampleNotifiedTexture() {
        if (!textureNotified) return
        val texture = textureOwner ?: return
        val timestamp = texture.timestamp
        if (timestamp > 0) presented(timestamp / 1000L)
        val newest = if (nextOutput == 0) outputPictures.lastIndex else nextOutput - 1
        textureNotified = outputPictures[newest] != null
    }

    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) {
        synchronized(presentation) {
            if (textureOwner !== texture) return
            textureNotified = true
            sampleNotifiedTexture()
        }
    }
    @Synchronized override fun onSurfaceTextureDestroyed(texture:SurfaceTexture):Boolean {
        if(textureOwner===texture)detachOutput()
        return true
    }

    @Synchronized fun begin(enabled:Boolean,allowSoftware:Boolean=false){
        stop()
        failed=false
        if(!enabled || !ready || Build.VERSION.SDK_INT<29)return
        val codecs=runCatching{MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.toList()}.getOrDefault(emptyList())
        candidates=listOf(AVC,HEVC).mapNotNull{mime->
            codecs.firstOrNull{c->runCatching{
                !c.isEncoder && !c.isAlias && (c.isHardwareAccelerated || allowSoftware) &&
                c.supportedTypes.any{it.equals(mime,true)} &&
                c.getCapabilitiesForType(mime).videoCapabilities.isSizeSupported(1920,1080)
            }.getOrDefault(false)}?.let{mime to it}
        }.toMap()
        if(candidates.isNotEmpty())configure(AVC in candidates, HEVC in candidates)
    }
    private fun release(){
        val old=track
        pump=null;backgroundPolls=0L
        track=null;output=null;lastRenderNs=0L
        if(old?.inputSlots!=null)codecMonitor.notifyAll()
        synchronized(presentation) {
            textureNotified = false
            outputPictures.fill(null)
            nextOutput = 0
            visible = null
            updates = 0L
            hold.reset()
        }
        generation++;submitted=0L;decoded=0L;inputWaitUs=0L;outputAgeUs=0L;samples=0L
        thread?.quitSafely();thread=null
        old?.let{runCatching{it.codec.stop()};runCatching{it.codec.release()}}
        releaseStandby()
    }
    @Synchronized fun stop(){
        awaitingSurface=false
        if(Remote.available)configure(false,false)
        firstPacketAt=null
        selected=null;candidates=emptyMap();release()
    }
    private fun open(mime:String,id:Int,display:Int):Track{
        release()
        val target=checkNotNull(surface)
        val selected=checkNotNull(candidates[mime])
        val decoder=MediaCodec.createByCodecName(selected.name)
        val next=Track(id,display,decoder,Decoder(
            if(mime==HEVC) "H.265" else "H.264", selected.name,
            Build.VERSION.SDK_INT>=29 && selected.isHardwareAccelerated),
            if(owner!=null) java.util.ArrayDeque<Int>() else null)
        track=next
        val f=MediaFormat.createVideoFormat(mime,1920,1080)
        f.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE,4*1024*1024)
        if(selected.getCapabilitiesForType(mime).videoCapabilities.isSizeSupported(3840,2160)){
            f.setInteger(MediaFormat.KEY_MAX_WIDTH,3840)
            f.setInteger(MediaFormat.KEY_MAX_HEIGHT,2160)
        }
        if(Build.VERSION.SDK_INT>=30 && selected.getCapabilitiesForType(mime).isFeatureSupported(MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency))
            f.setInteger(MediaFormat.KEY_LOW_LATENCY,1)
        val worker=HandlerThread("DeskKite video output").apply{start()}
        thread=worker
        val handler=Handler(worker.looper)
        if(next.inputSlots!=null)decoder.setCallback(CodecEvents(next),handler)
        decoder.configure(f,target,null,0)
        if(owner!=null){
            decoder.setOnFrameRenderedListener({codec,pts,_->
                synchronized(this@SurfaceVideo){
                    if(track===next && codec===next.codec && pts>0L){
                        synchronized(presentation) { presented(pts) }
                    }
                }
            },handler)
        }
        decoder.start()
        if(next.inputSlots==null)pump=OutputPump(next,handler)
        return next
    }

    // The codec may have a delayed output even after packets stop. Keep a slow
    // watchdog, and wake immediately when the first packet of a new burst arrives.
    private class OutputPump(private val decoder:Track, private val handler:Handler) {
        private var idle=true
        private var lastPacket=0L
        private val activePoll=Runnable { poll(false) }
        private val idlePoll=Runnable { poll(true) }

        // Called with the SurfaceVideo lock held, immediately after queueInputBuffer.
        fun submitted() {
            lastPacket=android.os.SystemClock.uptimeMillis()
            if(idle) {
                idle=false
                handler.removeCallbacks(idlePoll)
                handler.post(activePoll)
            }
        }

        private fun poll(fromIdle:Boolean) {
            synchronized(SurfaceVideo) {
                if(pump!==this || idle!=fromIdle)return
                try {
                    drain(decoder)
                    synchronized(presentation) { sampleNotifiedTexture() }
                } catch(e:Exception) { report(e); return }
                backgroundPolls++
                idle=android.os.SystemClock.uptimeMillis()-lastPacket>=250
                handler.postDelayed(if(idle) idlePoll else activePoll, if(idle) 250L else 4L)
            }
        }
    }
    private fun drain(t:Track){
        val codec=t.codec
        repeat(8){
            val i=codec.dequeueOutputBuffer(info,0)
            if(i==MediaCodec.INFO_TRY_AGAIN_LATER)return
            if(i==MediaCodec.INFO_OUTPUT_FORMAT_CHANGED)output=null
            if(i>=0){
                publishOutput(t,i,info.presentationTimeUs)
            }
        }
    }
    private fun publishOutput(t:Track,i:Int,pts:Long){
        val codec=t.codec
        // Re-read crop geometry when adaptive playback changes output format.
        val picture=output ?: run {
            val format=codec.getOutputFormat(i)
            fun size(axis:String,min:String,max:String)=if(format.containsKey(min)&&format.containsKey(max))
                format.getInteger(max)-format.getInteger(min)+1 else format.getInteger(axis)
            val w=size("width","crop-left","crop-right")
            val h=size("height","crop-top","crop-bottom")
            check(w in 1..16384 && h in 1..16384)
            Picture(w,h,t.screen,t.decoder).also{output=it}
        }
        if (awaitingSurface) {
            decoded++
            codec.releaseOutputBuffer(i, false)
            return
        }
        rememberOutput(pts, picture)
        val age=System.nanoTime()/1000-pts
        if(age>=0 && pts>0){outputAgeUs+=age;samples++}
        decoded++
        if(owner!=null){
            // Absorb short bursts without accumulating a frame queue.
            val now=System.nanoTime()
            val tick=periodNs
            val due=(lastRenderNs+tick).coerceIn(now+tick,now+2*tick)
            codec.releaseOutputBuffer(i,due)
            lastRenderNs=due
        } else {
            codec.releaseOutputBuffer(i, pts * 1000L)
        }
    }

    // The JNI entry, track lifecycle and callbacks use this same monitor.
    @Suppress("PLATFORM_CLASS_MAPPED_TO_KOTLIN")
    private val codecMonitor get() = this as java.lang.Object

    private class CodecEvents(private val decoder:Track):MediaCodec.Callback(){
        override fun onInputBufferAvailable(codec:MediaCodec,index:Int){
            synchronized(SurfaceVideo){
                if(track!==decoder)return
                decoder.inputSlots!!.addLast(index)
                codecMonitor.notifyAll()
            }
        }
        override fun onOutputBufferAvailable(codec:MediaCodec,index:Int,info:MediaCodec.BufferInfo){
            synchronized(SurfaceVideo){
                if(track!==decoder)return
                try { publishOutput(decoder,index,info.presentationTimeUs) }
                catch(e:Exception){ report(e) }
            }
        }
        override fun onOutputFormatChanged(codec:MediaCodec,format:MediaFormat){
            synchronized(SurfaceVideo){ if(track===decoder)output=null }
        }
        override fun onError(codec:MediaCodec,error:MediaCodec.CodecException){
            synchronized(SurfaceVideo){ if(track===decoder)report(error) }
        }
    }

    // Called synchronously by the Rust video thread. Only encoded access units cross JNI.
    @Synchronized fun packet(hevc:Boolean,id:Int,display:Int,bytes:ByteArray):Boolean {
        if(!currentWorker())return true // Drop late packets without disabling the new decoder.
        return decodePacket(hevc,id,display,bytes)
    }

    // The caller holds this object's lock while selecting the track and queuing input.
    private fun decodePacket(hevc:Boolean,id:Int,display:Int,bytes:ByteArray):Boolean {
        if(selected!=null && selected!=display)return true
        if (failed || candidates.isEmpty()) return false
        if (!ready) {
            if (!awaitingSurface) return false
            val current = track
            if (current == null || current.id != id || current.screen != display) return true
        }
        if(firstPacketAt==null)firstPacketAt=android.os.SystemClock.elapsedRealtime()
        return try{
            val t=track?.takeIf{it.id==id && it.screen==display} ?: open(if(hevc) HEVC else AVC,id,display)
            val slots=t.inputSlots
            if(slots==null)drain(t)
            val waitStart=System.nanoTime()
            val i=if(slots!=null){
                val deadline=waitStart+if(decoded==0L) 1_500_000_000L else 350_000_000L
                while(slots.isEmpty()){
                    val remaining=deadline-System.nanoTime()
                    if(remaining<=0L)throw InputSlotTimeout(submitted,decoded)
                    // Let output and lifecycle callbacks run until a slot is available.
                    java.util.concurrent.TimeUnit.NANOSECONDS.timedWait(codecMonitor,remaining)
                    if(track!==t)return !failed
                }
                slots.removeFirst()
            }else{
                var index=t.codec.dequeueInputBuffer(2000)
                var retries=0
                while(index<0 && retries++<60){
                    drain(t)
                    index=t.codec.dequeueInputBuffer(2500)
                }
                check(index>=0)
                index
            }
            inputWaitUs+=(System.nanoTime()-waitStart)/1000
            val buf=checkNotNull(t.codec.getInputBuffer(i))
            buf.clear();buf.put(bytes)
            lastPts=maxOf(lastPts+1,System.nanoTime()/1000)
            t.codec.queueInputBuffer(i,0,bytes.size,lastPts,0)
            submitted++
            pump?.submitted()
            true
        }catch(e:Exception){report(e);false}
    }
}
