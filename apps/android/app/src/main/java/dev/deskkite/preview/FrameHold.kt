package dev.deskkite.preview

/** The owner serializes frame and sample calls on the same monotonic clock. */
internal class FrameHold {
    private var hasFrame = false
    private var start = Long.MIN_VALUE
    private var last = 0L
    private var longest = 0L

    fun reset() {
        hasFrame = false
        start = Long.MIN_VALUE
        longest = 0L
    }

    fun frame(now: Long) {
        hasFrame = true
        if (start != Long.MIN_VALUE) {
            longest = maxOf(longest, now - last)
            last = now
        }
    }

    /** Close the current window, including its static tail, and begin the next. */
    fun sample(now: Long): Long? {
        if (!hasFrame) return null
        val result = if (start != Long.MIN_VALUE && now - start in 1L..3_000_000_000L) {
            maxOf(longest, now - last)
        } else null
        start = now
        last = now
        longest = 0L
        return result
    }
}
