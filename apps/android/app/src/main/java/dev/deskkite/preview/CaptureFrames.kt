package dev.deskkite.preview

import android.media.Image
import java.nio.ByteBuffer

/** Owns the current Android projection surface in the RustDesk capture backend. */
internal object CaptureFrames {
    @Volatile var generation = 0L
        private set

    private external fun begin(width: Int, height: Int): Long
    private external fun end(owner: Long)
    private external fun submit(owner: Long, data: ByteBuffer, length: Int, rowStride: Int): Boolean
    external fun sample(owner: Long): ByteArray?

    fun open(width: Int, height: Int): Long {
        check(Remote.available)
        return begin(width, height).also { check(it > 0); generation = it }
    }

    fun close() {
        val owner = generation
        generation = 0
        if (owner != 0L) end(owner)
    }

    fun publish(owner: Long, image: Image): Boolean {
        val plane = image.planes.singleOrNull() ?: return false
        if (image.cropRect.width() != image.width || image.cropRect.height() != image.height ||
            plane.pixelStride != 4 || owner != generation) return false
        val bytes = plane.buffer.slice()
        return bytes.isDirect && submit(owner, bytes, bytes.remaining(), plane.rowStride)
    }
}
