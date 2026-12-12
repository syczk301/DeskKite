package dev.deskkite.preview

import android.content.Context
import android.os.Build
import android.provider.Settings

// Reserve ten of the directory's 100 Unicode code points for " · Preview".
internal fun deviceLabel(raw: String?): String {
    if (raw == null) return ""
    val result = StringBuilder()
    var count = 0
    var space = false
    val points = raw.codePoints().iterator()
    while (points.hasNext() && count < 90) {
        val cp = points.nextInt()
        if (Character.isWhitespace(cp) || Character.isSpaceChar(cp)) {
            space = result.isNotEmpty()
            continue
        }
        when (Character.getType(cp)) {
            Character.CONTROL.toInt(), Character.FORMAT.toInt(), Character.SURROGATE.toInt(),
            Character.PRIVATE_USE.toInt(), Character.UNASSIGNED.toInt() -> continue
        }
        if (space) {
            if (count + 1 >= 90) break
            result.append(' ')
            count++
            space = false
        }
        result.appendCodePoint(cp)
        count++
    }
    return result.toString()
}

internal fun systemDeviceName(context: Context): String {
    val setting = try {
        Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)
    } catch (_: SecurityException) { null }
    return deviceLabel(setting).ifEmpty { deviceLabel(Build.MODEL).ifEmpty { "Android" } }
}
