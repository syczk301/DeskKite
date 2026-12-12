package dev.deskkite.preview

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.projection.MediaProjection
import android.os.Handler
import android.os.Looper
import android.os.Process
import androidx.annotation.RequiresApi

/** One recorder for the lifetime of the user's current screen-sharing grant. */
@RequiresApi(29)
internal class PlaybackCapture private constructor(
    private val recorder: AudioRecord,
    private val sink: (FloatArray) -> Unit,
    private val onFailure: () -> Unit,
) {
    @Volatile private var closed = false

    private val worker = Thread({
        val samples = FloatArray(960) // 10 ms, 48 kHz stereo; the encoder accepts complete packets.
        var filled = 0
        try {
            Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO)
            while (!closed) {
                val read = recorder.read(samples, filled, samples.size - filled, AudioRecord.READ_BLOCKING)
                if (read <= 0) break
                filled += read
                if (filled == samples.size) {
                    if (!closed) sink(samples)
                    filled = 0
                }
            }
        } catch (_: IllegalStateException) {
            // Permission revocation or the end of the projection can invalidate the recorder.
        } finally {
            synchronized(recorder) { recorder.release() }
            Handler(Looper.getMainLooper()).post { if (!closed) onFailure() }
        }
    }, "DeskKite playback")

    fun close() {
        closed = true
        synchronized(recorder) {
            if (recorder.state == AudioRecord.STATE_INITIALIZED)
                runCatching { recorder.stop() }
        }
    }

    companion object {
        @JvmStatic private external fun submit(samples: FloatArray)
        fun open(
            projection: MediaProjection,
            sink: (FloatArray) -> Unit = ::submit,
            onFailure: () -> Unit,
        ): PlaybackCapture {
            val channels = AudioFormat.CHANNEL_IN_STEREO
            val encoding = AudioFormat.ENCODING_PCM_FLOAT
            val minimum = AudioRecord.getMinBufferSize(48000, channels, encoding)
            check(minimum > 0)
            val configuration = AudioPlaybackCaptureConfiguration.Builder(projection)
                .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
                .addMatchingUsage(AudioAttributes.USAGE_GAME)
                .excludeUid(Process.myUid())
                .build()
            val format = AudioFormat.Builder().setSampleRate(48000)
                .setChannelMask(channels).setEncoding(encoding).build()
            val recorder = AudioRecord.Builder().setAudioPlaybackCaptureConfig(configuration)
                .setAudioFormat(format).setBufferSizeInBytes(maxOf(minimum, 960 * 4 * 4)).build()
            try {
                recorder.startRecording()
                check(recorder.recordingState == AudioRecord.RECORDSTATE_RECORDING)
                return PlaybackCapture(recorder, sink, onFailure).also { it.worker.start() }
            } catch (failure: Exception) {
                recorder.release()
                throw failure
            }
        }
    }
}
