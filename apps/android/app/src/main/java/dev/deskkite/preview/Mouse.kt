package dev.deskkite.preview

import android.view.KeyEvent
import android.view.MotionEvent
import androidx.compose.runtime.*
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.unit.IntSize

// Touch and an attached mouse share one remote pointer. Keep an input owner for
// the duration of a drag and retire this instance before closing the connection.
internal class SessionPointer(
    private val sendModifier: ((String, Boolean, Int) -> Boolean)? = null,
    private val send: (String, String, Int, Int, Int) -> Boolean
) {
    var metaState: Int = 0
    var windowsDrag: Boolean = false
    private val held = linkedSetOf<String>()
    private var owner: Any? = null
    private var closed = false
    private var heldModifiers = 0

    // Windows consumes a mouse packet's modifier flags at button-down.
    // Hold the corresponding keys through movement and drop.
    private fun setModifiers(mask: Int): Boolean {
        val transmit = sendModifier ?: return true
        if (mask == heldModifiers) return true
        for ((bit, key) in modifierKeys) {
            if ((mask xor heldModifiers) and bit == 0) continue
            val next = heldModifiers xor bit
            if (transmit(key, next and bit != 0, next)) heldModifiers = next
        }
        return heldModifiers == mask
    }

    fun event(source: Any, type: String, button: String = "", x: Int = 0, y: Int = 0): Boolean {
        if (closed || (owner != null && owner !== source)) return false
        if (type == "up" && button !in held || type == "down" && button in held) return false
        val dragging = windowsDrag && (held.isNotEmpty() || type == "down")
        val ready = setModifiers(if (dragging) metaState and modifierMask else 0)
        if (!ready && type != "up" || !send(type, button, x, y, metaState)) {
            if (held.isEmpty()) setModifiers(0)
            return false
        }
        when (type) {
            "down" -> { held.add(button); owner = source }
            "up" -> {
                held.remove(button)
                if (held.isEmpty()) {
                    owner = null
                    setModifiers(0)
                }
            }
        }
        return true
    }

    fun forget() {
        held.clear()
        heldModifiers = 0
        metaState = 0
        owner = null
    }

    fun release() {
        metaState = heldModifiers
        owner?.let { source -> held.toList().asReversed().forEach { event(source, "up", it) } }
        setModifiers(0)
        metaState = 0
    }

    fun close() {
        release()
        closed = true
    }

    private companion object {
        const val modifierMask = KeyEvent.META_CTRL_ON or KeyEvent.META_SHIFT_ON or
            KeyEvent.META_ALT_ON or KeyEvent.META_META_ON
        val modifierKeys = listOf(KeyEvent.META_CTRL_ON to "VK_CONTROL", KeyEvent.META_ALT_ON to "VK_MENU",
            KeyEvent.META_SHIFT_ON to "VK_SHIFT", KeyEvent.META_META_ON to "Meta")
    }
}

/** Only release buttons that this session pressed. Ignore drags that started in a margin. */
internal class MouseState(private val send:(String,String,Int,Int)->Boolean) {
    private val buttons=arrayOf("left","right","wheel","back","forward")
    private var down=0
    private var physical=0
    private var wheel=Offset.Zero

    fun reset() {
        release(0)
        physical=0
        wheel=Offset.Zero
    }

    private fun release(mask:Int) {
        for(i in buttons.indices) {
            val bit=1 shl i
            if(down and bit!=0 && mask and bit==0) {
                send("up",buttons[i],0,0)
                down=down and bit.inv()
            }
        }
    }

    fun chordChanged(mask: Int) = down != 0 && (mask and 31) != physical

    fun event(point:Pair<Int,Int>?,mask:Int,scroll:Offset,allowPress:Boolean=true) {
        val pressed=mask and physical.inv()
        physical=mask
        if(point==null || !send("move","",point.first,point.second)) {
            release(0)
            wheel=Offset.Zero
            return
        }
        // Android may deliver a second button as a new bit on a move.
        // Only an established press may claim that transition without a press event.
        val acceptDown = allowPress || down != 0
        release(mask)
        for(i in buttons.indices) {
            val bit=1 shl i
            if(acceptDown && pressed and bit!=0 && send("down",buttons[i],0,0))down=down or bit
        }
        if(scroll!=Offset.Zero && scroll.x.isFinite() && scroll.y.isFinite()){
            // Compose inverts Android's vertical scroll axis.
            wheel+=Offset(scroll.x,-scroll.y)
            val x=wheel.x.toInt()
            val y=wheel.y.toInt()
            if(x!=0 || y!=0) {
                send("wheel","",x.coerceIn(-12,12),y.coerceIn(-12,12))
                wheel-=Offset(x.toFloat(),y.toFloat())
            }
        }
    }
}

@Composable
internal fun Modifier.externalMouse(
    pointer:SessionPointer, viewport:IntSize, enabled:Boolean, display:Int, dimensions:IntSize, inputDisplay:InputDisplay?,
    permissionRevision:Long=0, local:(Offset,IntSize)->Pair<Int,Int>?
): Modifier {
    val activity = LocalContext.current as? MainActivity
    val latestLocal by rememberUpdatedState(local)
    val state = remember(pointer,viewport,enabled,display,dimensions,inputDisplay,permissionRevision) {
        val source = Any()
        MouseState { kind,button,x,y -> pointer.event(source,kind,button,x,y) }
    }
    val layout = remember { arrayOfNulls<LayoutCoordinates>(1) }
    DisposableEffect(activity, state) {
        val chord: (MotionEvent) -> Boolean = chord@{ event ->
            val mask = event.buttonState and 31
            if (!enabled || inputDisplay == null || activity?.hasWindowFocus() != true ||
                !state.chordChanged(mask)) return@chord false
            val coords = layout[0]?.takeIf { it.isAttached } ?: return@chord false
            val pos = coords.windowToLocal(Offset(event.x, event.y))
            val remote = latestLocal(pos,coords.size) ?: return@chord false
            pointer.metaState = KeyEvent.normalizeMetaState(event.metaState)
            val point = inputDisplay.fromFrame(remote.first,remote.second,dimensions.width,dimensions.height) ?: return@chord false
            state.event(point,mask,Offset.Zero,false)
            true
        }
        if (enabled) activity?.mouseChord = chord
        onDispose {
            if (activity?.mouseChord === chord) activity.mouseChord = null
            state.reset()
        }
    }
    return onGloballyPositioned { layout[0] = it }.pointerInput(state) {
        awaitPointerEventScope {
            while(true) {
                val event=awaitPointerEvent(PointerEventPass.Initial)
                if (enabled) {
                    val keys = event.keyboardModifiers
                    pointer.metaState = (if (keys.isCtrlPressed) KeyEvent.META_CTRL_ON else 0) or
                        (if (keys.isShiftPressed) KeyEvent.META_SHIFT_ON else 0) or
                        (if (keys.isAltPressed) KeyEvent.META_ALT_ON else 0) or
                        (if (keys.isMetaPressed) KeyEvent.META_META_ON else 0)
                }
                val mouse=event.changes.firstOrNull{it.type==PointerType.Mouse} ?: continue
                mouse.consume()
                if(!enabled || inputDisplay==null)continue
                if(event.type==PointerEventType.Exit) {
                    state.reset()
                    continue
                }
                val buttons=event.buttons
                val mask=(if(buttons.isPrimaryPressed)1 else 0) or
                    (if(buttons.isSecondaryPressed)2 else 0) or
                    (if(buttons.isTertiaryPressed)4 else 0) or
                    (if(buttons.isBackPressed)8 else 0) or
                    (if(buttons.isForwardPressed)16 else 0)
                val point=latestLocal(mouse.position,size)?.let{(x,y)->inputDisplay.fromFrame(x,y,dimensions.width,dimensions.height)}
                state.event(point,mask,mouse.scrollDelta,event.type==PointerEventType.Press)
            }
        }
    }
}
