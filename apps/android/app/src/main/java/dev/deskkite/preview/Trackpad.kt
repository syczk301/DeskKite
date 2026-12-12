package dev.deskkite.preview

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlin.math.max

/** Retain sub-pixel motion. The cursor lives in display-local pixels, independent of rotation. */
internal fun relativePointer(
    at: Offset, delta: Offset, vw: Int, vh: Int, fw: Int, fh: Int, zoom: Float
): Offset {
    if (minOf(vw, vh, fw, fh) <= 0 || !zoom.isFinite() || zoom < 1 ||
        !delta.x.isFinite() || !delta.y.isFinite()) return at
    val scale = minOf(vw.toFloat() / fw, vh.toFloat() / fh) * zoom
    return Offset(
        (at.x + delta.x / scale).coerceIn(0f, (fw-1).toFloat()),
        (at.y + delta.y / scale).coerceIn(0f, (fh-1).toFloat())
    )
}

internal fun boundedPan(value:Offset, vw:Int, vh:Int, fw:Int, fh:Int, zoom:Float):Offset {
    if (minOf(vw, vh, fw, fh) <= 0) return Offset.Zero
    val scale = minOf(vw.toFloat() / fw, vh.toFloat() / fh) * zoom
    val x = max(0f, (fw * scale - vw) / 2)
    val y = max(0f, (fh * scale - vh) / 2)
    return Offset(value.x.coerceIn(-x,x), value.y.coerceIn(-y,y))
}

/** Store the pan as a fraction of the fitted image so changing its aspect ratio cannot leave it offscreen. */
internal class ViewportGeometry(private val view: IntSize, frame: IntSize) {
    private val fit = if (minOf(view.width, view.height, frame.width, frame.height) > 0)
        minOf(view.width.toFloat() / frame.width, view.height.toFloat() / frame.height) else 0f
    private val width = frame.width * fit
    private val height = frame.height * fit

    fun pixels(fraction: Offset, zoom: Float): Offset {
        val xLimit = max(0f, (width * zoom - view.width) / 2f)
        val yLimit = max(0f, (height * zoom - view.height) / 2f)
        return Offset(
            (fraction.x * width * zoom).coerceIn(-xLimit, xLimit),
            (fraction.y * height * zoom).coerceIn(-yLimit, yLimit)
        )
    }

    fun fraction(pan: Offset, zoom: Float): Offset = if (fit == 0f) Offset.Zero
        else Offset(pan.x / (width * zoom), pan.y / (height * zoom))
}

/** Keep the same remote pixel under the fingers, except on axes pinned to fit. */
internal fun pinchPan(
    pan:Offset, previous:Offset, movement:Offset, oldZoom:Float, newZoom:Float,
    vw:Int, vh:Int, fw:Int, fh:Int
):Offset {
    if (!previous.x.isFinite() || !previous.y.isFinite() || !movement.x.isFinite() ||
        !movement.y.isFinite() || !oldZoom.isFinite() || oldZoom<1f ||
        !newZoom.isFinite() || newZoom<1f) return pan
    val focus = previous - Offset(vw/2f, vh/2f)
    val next = focus + movement - (focus-pan)*(newZoom/oldZoom)
    return boundedPan(next,vw,vh,fw,fh,newZoom)
}

internal fun projectPointer(at:Offset, vw:Int, vh:Int, fw:Int, fh:Int, zoom:Float, pan:Offset):Offset {
    val scale = minOf(vw.toFloat() / fw, vh.toFloat() / fh) * zoom
    return Offset(vw/2f, vh/2f) + pan + (at - Offset(fw/2f, fh/2f)) * scale
}

internal fun followPointer(at:Offset, vw:Int, vh:Int, fw:Int, fh:Int, zoom:Float, pan:Offset):Offset {
    val p = projectPointer(at, vw, vh, fw, fh, zoom, pan)
    val edge = minOf(vw,vh)*0.06f
    val visible = Offset(p.x.coerceIn(edge,vw-edge), p.y.coerceIn(edge,vh-edge))
    return boundedPan(pan + (visible-p), vw, vh, fw, fh, zoom)
}

/** Keep fractional movement and discard the remainder on an axis when its direction reverses. */
private class TouchWheel(private val step: Float) {
    private var remainder = Offset.Zero

    fun advance(delta: Offset): IntOffset {
        fun accumulate(old: Float, movement: Float) =
            if (old * movement < 0f) movement else old + movement
        val x = accumulate(remainder.x, delta.x)
        val y = accumulate(remainder.y, delta.y)
        remainder = Offset(x % step, y % step)
        return IntOffset((x / step).toInt().coerceIn(-4, 4), (y / step).toInt().coerceIn(-4, 4))
    }
}

internal suspend fun PointerInputScope.detectDesktopMotion(
    zoom: () -> Float,
    allowScroll: () -> Boolean,
    move: (Offset, Offset) -> Unit,
    transform: (Offset, Offset, Float) -> Unit,
    wheel: (Offset, IntOffset) -> Unit
) = awaitEachGesture {
    val first = awaitFirstDown(requireUnconsumed = false)
    if (first.type == PointerType.Mouse) return@awaitEachGesture
    var dragging = false
    var anchor: Offset? = null
    var hadMultipleFingers = false
    var pinchFocus = Offset.Zero
    var scaleAtFocus = 1f
    var scaling = false
    var scale = 1f
    val scrollStep = 32.dp.toPx()
    var scroll = TouchWheel(scrollStep)

    do {
        val event = awaitPointerEvent()
        val pressed = event.changes.count { it.pressed }
        if (pressed >= 2) {
            if (anchor == null) {
                // A replacement finger starts a new pair even while the first stays down.
                val pair = event.changes.filter { it.pressed }
                anchor = (pair[0].position + pair[1].position) / 2f
                pinchFocus = anchor
                scaleAtFocus = 1f
                hadMultipleFingers = true
                scaling = zoom() > 1f || pressed != 2
                scale = 1f
                scroll = TouchWheel(scrollStep)
                event.changes.forEach { it.consume() }
                continue
            }
            val ratio = event.calculateZoom()
            scale *= ratio
            val beginPinch = !scaling && scale !in .96f..1.04f
            if (beginPinch || pressed != 2) scaling = true
            val movement = event.calculatePan()
            if (scaling) {
                if (beginPinch) {
                    // Include travel since the pair began or last scrolled the remote desktop.
                    transform(pinchFocus, event.calculateCentroid() - pinchFocus, scale / scaleAtFocus)
                } else {
                    transform(event.calculateCentroid(useCurrent = false), movement, ratio)
                }
            } else if (allowScroll()) {
                val ticks = scroll.advance(movement)
                if (ticks != IntOffset.Zero) {
                    wheel(anchor, ticks)
                    pinchFocus = event.calculateCentroid()
                    scaleAtFocus = scale
                }
            }
            event.changes.forEach { it.consume() }
        } else if (hadMultipleFingers) {
            // A lifted finger ends the pair. Do not reuse its anchor for a replacement finger.
            anchor = null
        } else if (event.changes.size == 1) {
            val change = event.changes.first()
            if (change.pressed && change.position != change.previousPosition &&
                (dragging || (change.position - first.position).getDistance() > viewConfiguration.touchSlop)) {
                val previous = if (dragging) change.previousPosition else first.position
                dragging = true
                change.consume()
                move(change.position, change.position - previous)
            }
        }
    } while (event.changes.any { it.pressed })
}
