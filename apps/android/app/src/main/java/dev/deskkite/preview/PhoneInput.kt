package dev.deskkite.preview

import android.accessibilityservice.AccessibilityService
import android.app.KeyguardManager
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.view.ViewConfiguration
import android.view.Display
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo as Node
import android.view.accessibility.AccessibilityWindowInfo as Window
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONObject

internal object PhoneActions { external fun take(): String? }

internal fun Context.controlApps(): List<Pair<String,String>> {
    val launcher = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
    return packageManager.queryIntentActivities(launcher, 0).mapNotNull {
        val info = it.activityInfo.applicationInfo
        if (info.packageName == packageName || info.flags and ApplicationInfo.FLAG_SYSTEM != 0) null
        else info.packageName to info.loadLabel(packageManager).toString()
    }.distinctBy { it.first }.sortedBy { it.second }
}

@Composable
internal fun PhoneControlPicker(context: Context, target: String?, enabled: Boolean, select: (String?) -> Unit) {
    var open by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf("") }
    if (!PhoneInputService.ready) {
        TextButton(enabled = enabled, onClick = {
            runCatching { context.startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
                .onFailure { problem = "请在系统无障碍设置中打开 DeskKite 指定应用控制" }
        }) { Text("设置触控与文字输入权限") }
        if (problem.isNotEmpty()) Text(problem)
    } else {
        val apps = remember(open) { context.controlApps() }
        val label = apps.firstOrNull { it.first == target }?.second
        TextButton(enabled = enabled, onClick = { open = true }) { Text("本次控制：" + (label ?: "仅观看")) }
        if (open) AlertDialog(onDismissRequest = { open = false }, title = { Text("选择允许这台电脑操作的应用") },
            text = {
                LazyColumn(Modifier.heightIn(max = 320.dp)) {
                    item { TextButton(onClick = { select(null); open = false }) { Text("仅观看") } }
                    items(apps.size, key = { apps[it].first }) { i ->
                        val (id, name) = apps[i]
                        TextButton(onClick = { select(id); open = false }) { Text("$name · $id") }
                    }
                    if (apps.isEmpty()) item { Text("没有可选择的已安装应用") }
                }
            }, confirmButton = { TextButton(onClick = { open = false }) { Text("取消") } })
    }
}

// Resolve the foremost visible child first. A disabled or private child blocks
// fallback to a clickable/scrollable parent or a sibling behind it.
internal fun phoneHitPath(root: Node, target: String, window: Int, x: Int, y: Int): List<Node> {
    val path = mutableListOf<Node>()
    var node = root
    var remaining = 512
    while (path.size < 32) {
        if (!permitted(node, target, window) || !Rect().also(node::getBoundsInScreen).contains(x, y))
            return emptyList()
        path.add(node)
        var next: Node? = null
        for (i in node.childCount - 1 downTo 0) {
            if (--remaining < 0) return emptyList()
            val child = node.getChild(i) ?: continue
            if (child.isVisibleToUser && Rect().also(child::getBoundsInScreen).contains(x, y)) {
                next = child
                break
            }
        }
        node = next ?: return path.asReversed()
    }
    return emptyList()
}

private fun permitted(node: Node, target: String, window: Int) =
    node.windowId == window && node.packageName?.toString() == target && node.isVisibleToUser &&
        node.isEnabled && !node.isPassword && (Build.VERSION.SDK_INT < 34 || !node.isAccessibilityDataSensitive)

// A native accessibility drag is scoped to a source and release target. The
// receiving app advertises drop actions only after the drag has started.
@android.annotation.TargetApi(32)
internal fun handlePhoneDrop(sourcePath: List<Node>, releasePath: () -> List<Node>): Boolean {
    val start = Node.AccessibilityAction.ACTION_DRAG_START
    val drop = Node.AccessibilityAction.ACTION_DRAG_DROP
    val source = sourcePath.firstOrNull { start in it.actionList } ?: return false
    val targetPackage = source.packageName?.toString() ?: return true
    val windowId = source.windowId
    if (releasePath().isEmpty() || !source.refresh() || !permitted(source, targetPackage, windowId) ||
        !source.performAction(start.id)) return true
    var dropped = false
    try {
        val path = releasePath()
        if (path.any { !it.refresh() || !permitted(it, targetPackage, windowId) }) return true
        val target = path.firstOrNull { drop in it.actionList }
        dropped = target?.performAction(drop.id) == true
    } finally {
        if (!dropped) source.performAction(Node.AccessibilityAction.ACTION_DRAG_CANCEL.id)
    }
    return true
}

class PhoneInputService : AccessibilityService() {
    companion object {
        internal var instance: PhoneInputService? by mutableStateOf(null)
            private set
        val ready get() = instance != null
    }
    override fun onServiceConnected() { instance = this }
    override fun onAccessibilityEvent(event: AccessibilityEvent?) {}
    override fun onInterrupt() { if (AccountShare.controlPackage != null) AccountShare.stop() }
    override fun onDestroy() {
        if (instance === this) {
            instance = null
            if (AccountShare.controlPackage != null) AccountShare.stop()
        }
        super.onDestroy()
    }

    // Resolve each operation against the currently focused application window.
    // Node actions remain addressed to that window even if Android brings a dialog forward.
    internal fun applyInput(target: String, packet: JSONObject) {
        if (getSystemService(KeyguardManager::class.java).isKeyguardLocked ||
            !getSystemService(PowerManager::class.java).isInteractive) return
        val windows = windows.filter { Build.VERSION.SDK_INT < 30 || it.displayId == Display.DEFAULT_DISPLAY }
        val window = windows.singleOrNull { it.isActive && it.isFocused && it.type == Window.TYPE_APPLICATION } ?: return
        val root = window.root ?: return
        if (root.packageName?.toString() != target) return
        val (w,h) = packet.getInt("width") to packet.getInt("height")
        @Suppress("DEPRECATION")
        val size = android.graphics.Point().also {
            getSystemService(android.hardware.display.DisplayManager::class.java)
                .getDisplay(Display.DEFAULT_DISPLAY)?.getRealSize(it)
        }
        if (size.x != w || size.y != h) return
        if (packet.has("text") || packet.has("edit")) {
            val node = root.findFocus(Node.FOCUS_INPUT) ?: return
            if (!node.refresh() || !node.isFocused || !node.isEditable || !permitted(node, target, window.id)) return
            editField(node, packet)
        } else {
            val x = packet.getInt("x")
            val y = packet.getInt("y")
            val endX = packet.optInt("endX", x)
            val endY = packet.optInt("endY", y)
            val bounds = Rect()
            root.getBoundsInScreen(bounds)
            if (!bounds.contains(x, y) || !bounds.contains(endX, endY) ||
                endX !in 0 until w || endY !in 0 until h || x !in 0 until w || y !in 0 until h) return
            fun covered(layers: List<Window>) = layers.any {
                it.layer > window.layer && Rect().also(it::getBoundsInScreen).let { r ->
                    r.contains(x, y) || r.contains(endX, endY)
                }
            }
            if (covered(windows)) return
            val down = phoneHitPath(root, target, window.id, x, y)
            if (down.isEmpty()) return

            var scroll = packet.optString("scroll")
            if (packet.has("maxDistanceSquared")) {
                val slop = ViewConfiguration.get(this).scaledTouchSlop.toLong()
                if (packet.getLong("maxDistanceSquared") > slop * slop) {
                    val dx = endX.toLong() - x
                    val dy = endY.toLong() - y
                    // Moving back to the origin after a drag cancels the interaction.
                    if (dx * dx + dy * dy <= slop * slop) return
                    fun releasePath(): List<Node> {
                        val layers = this.windows.filter {
                            Build.VERSION.SDK_INT < 30 || it.displayId == Display.DEFAULT_DISPLAY
                        }
                        val current = layers.singleOrNull {
                            it.isActive && it.isFocused && it.type == Window.TYPE_APPLICATION
                        } ?: return emptyList()
                        if (current.id != window.id || covered(layers)) return emptyList()
                        val tree = current.root ?: return emptyList()
                        if (!tree.refresh()) return emptyList()
                        return phoneHitPath(tree, target, window.id, endX, endY)
                    }
                    if (Build.VERSION.SDK_INT >= 32 && handlePhoneDrop(down, ::releasePath)) return
                    if (releasePath().isEmpty()) return
                    scroll = if (kotlin.math.abs(dx) > kotlin.math.abs(dy)) {
                        if (dx < 0) "right" else "left"
                    } else {
                        if (dy < 0) "down" else "up"
                    }
                }
            }
            val direction = when (scroll) {
                "" -> null
                "down" -> Node.AccessibilityAction.ACTION_SCROLL_DOWN
                "up" -> Node.AccessibilityAction.ACTION_SCROLL_UP
                "right" -> Node.AccessibilityAction.ACTION_SCROLL_RIGHT
                "left" -> Node.AccessibilityAction.ACTION_SCROLL_LEFT
                else -> return
            }
            fun action(node: Node): Int? {
                if (direction != null) {
                    // The framework caches nodes, including the directions available at a list boundary.
                    if (node.isScrollable && (!node.refresh() || !permitted(node, target, window.id) ||
                            !Rect().also(node::getBoundsInScreen).contains(x, y))) return null
                    if (direction in node.actionList) return direction.id
                    // Older native lists sometimes advertise only forward/back.
                    val vertical = node.className?.toString() in setOf(
                        "android.widget.ListView", "android.widget.GridView", "android.widget.ScrollView")
                    val horizontal = node.className?.toString() == "android.widget.HorizontalScrollView"
                    val fallback = when (direction) {
                        Node.AccessibilityAction.ACTION_SCROLL_DOWN -> if (vertical) Node.ACTION_SCROLL_FORWARD else null
                        Node.AccessibilityAction.ACTION_SCROLL_UP -> if (vertical) Node.ACTION_SCROLL_BACKWARD else null
                        Node.AccessibilityAction.ACTION_SCROLL_RIGHT -> if (horizontal) Node.ACTION_SCROLL_FORWARD else null
                        Node.AccessibilityAction.ACTION_SCROLL_LEFT -> if (horizontal) Node.ACTION_SCROLL_BACKWARD else null
                        else -> null
                    }
                    return fallback?.takeIf { id -> node.actionList.any { it.id == id } }
                }
                return when {
                    node.isClickable -> Node.ACTION_CLICK
                    node.isEditable -> Node.ACTION_FOCUS
                    else -> null
                }
            }
            fun actionable(path: List<Node>) = path.firstNotNullOfOrNull { node ->
                action(node)?.let { node to it }
            }
            val (node, operation) = actionable(down) ?: return
            if (direction == null && (x != endX || y != endY) &&
                actionable(phoneHitPath(root, target, window.id, endX, endY))?.first != node) return
            node.performAction(operation)
        }
    }
    private fun editField(node: Node, packet: JSONObject) {
        val text = if (node.isShowingHintText) "" else node.text?.toString().orEmpty()
        if (text.length > 65536) return

        fun select(start: Int, end: Int) = node.performAction(Node.ACTION_SET_SELECTION, Bundle().apply {
            putInt(Node.ACTION_ARGUMENT_SELECTION_START_INT, start)
            putInt(Node.ACTION_ARGUMENT_SELECTION_END_INT, end)
        })
        fun replace(start: Int, end: Int, value: String) {
            if (node.performAction(Node.ACTION_SET_TEXT, Bundle().apply {
                    putCharSequence(Node.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text.replaceRange(start, end, value))
                })) select(start + value.length, start + value.length)
        }

        val start = node.textSelectionStart
        val end = node.textSelectionEnd
        val first = minOf(start, end)
        val last = maxOf(start, end)
        if (packet.has("text")) {
            val value = packet.getString("text")
            if (value.isEmpty() || value.length > 4096) return
            val a = start.takeIf { it in 0..text.length } ?: text.length
            val b = end.takeIf { it in 0..text.length } ?: a
            replace(minOf(a, b), maxOf(a, b), value)
            return
        }

        val edit = packet.getString("edit")
        if (edit == "all") {
            select(0, text.length)
            return
        }
        if (first < 0 || last > text.length) return
        val graphemes = android.icu.text.BreakIterator.getCharacterInstance(java.util.Locale.ROOT)
        graphemes.setText(text)
        fun previous(position: Int) = if (position == 0) 0 else graphemes.preceding(position)
        fun next(position: Int) = if (position == text.length) position else graphemes.following(position)
        if (edit == "backspace" || edit == "delete") {
            var a = if (graphemes.isBoundary(first)) first else previous(first)
            var b = if (graphemes.isBoundary(last)) last else next(last)
            if (a == b) {
                if (edit == "backspace") a = previous(a) else b = next(b)
            }
            if (a < b) replace(a, b, "")
            return
        }

        val extend = packet.optBoolean("extend")
        val collapse = !extend && first != last
        val caret = when (edit) {
            "left" -> if (collapse) first else previous(end)
            "right" -> if (collapse) last else next(end)
            "home" -> text.lastIndexOf('\n', end - 1) + 1
            "end" -> text.indexOf('\n', end).let { if (it < 0) text.length else it }
            else -> return
        }
        if (extend && caret < start) {
            if (caret == end) return
            val granularity = if (edit == "home" || edit == "end") Node.MOVEMENT_GRANULARITY_LINE
                else Node.MOVEMENT_GRANULARITY_CHARACTER
            val movement = if (caret < end) Node.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY
                else Node.ACTION_NEXT_AT_MOVEMENT_GRANULARITY
            // TextView requires ordered endpoints for SET_SELECTION. Native extended
            // movement preserves which end is active when selecting toward the left.
            if (node.performAction(movement, Bundle().apply {
                    putInt(Node.ACTION_ARGUMENT_MOVEMENT_GRANULARITY_INT, granularity)
                    putBoolean(Node.ACTION_ARGUMENT_EXTEND_SELECTION_BOOLEAN, true)
                })) return
        }
        select(if (extend) start else caret, caret)
    }

}
