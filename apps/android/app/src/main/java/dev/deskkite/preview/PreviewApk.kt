package dev.deskkite.preview

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.SystemClock
import android.provider.Settings
import androidx.core.content.FileProvider
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.URI
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.HttpsURLConnection

class PreviewUpdateProvider : FileProvider()

internal class UpdateFailure(message: String) : IOException(message)

internal class PreviewApk private constructor(val version: String) {
    private val tag = "v$version"
    private val assetUrl = "https://github.com/$repo/releases/download/$tag/$filename"
    private val infoUrl = "https://api.github.com/repos/$repo/releases/tags/$tag"

    companion object {
        private const val repo = "syczk301/DeskKite"
        private const val filename = "DeskKite-Android-arm64.apk"
        private const val limit = 512L * 1024 * 1024
        private val lock = Mutex()
        private val versionPattern = Regex("""2\.(0|[1-9]\d*)\.(0|[1-9]\d*)""")
        fun fromRelease(link: String): PreviewApk? {
            val prefix = "https://github.com/$repo/releases/tag/v"
            if (!link.startsWith(prefix)) return null
            val v = link.removePrefix(prefix)
            return if (v.length <= 80 && versionPattern.matches(v)) PreviewApk(v) else null
        }
        internal fun redirect(origin: URI, location: String): URI {
            val uri = origin.resolve(location)
            if (uri.scheme != "https" || uri.userInfo != null || uri.port !in listOf(-1,443) ||
                uri.fragment != null || uri.host !in setOf("release-assets.githubusercontent.com", "objects.githubusercontent.com"))
                throw UpdateFailure("安装包下载地址不受支持")
            return uri
        }
    }

    internal data class Asset(val size: Long, val sha256: String)

    internal fun metadata(body: JSONObject): Asset {
        if (body.getString("tag_name") != tag || body.getBoolean("draft") || body.getBoolean("prerelease"))
            throw UpdateFailure("发行信息已变化，请重新检查更新")
        val assets = body.getJSONArray("assets")
        val entry = (0 until assets.length()).map { assets.getJSONObject(it) }.singleOrNull {
            it.optString("name") == filename && it.optString("state") == "uploaded" &&
                it.optString("browser_download_url") == assetUrl
        } ?: throw UpdateFailure("此版本缺少 Android 安装包")
        val digest = entry.optString("digest")
        val size = entry.optLong("size")
        if (size !in 1..limit || !Regex("sha256:[0-9a-f]{64}").matches(digest))
            throw UpdateFailure("发行页缺少有效的安装包大小或 SHA-256")
        return Asset(size,digest.removePrefix("sha256:"))
    }

    private suspend fun <T> readHttp(address: String, followAssets: Boolean,
        open: (URI) -> java.net.HttpURLConnection, read: suspend (InputStream) -> T): T = coroutineScope {
        var uri = URI(address)
        repeat(4) {
            currentCoroutineContext().ensureActive()
            val http = open(uri)
            // responseCode and InputStream.read can block between cancellation
            // checks. A sibling on IO can disconnect without blocking Compose.
            val closed = AtomicBoolean()
            fun disconnect() {
                if (closed.compareAndSet(false, true)) http.disconnect()
            }
            val watcher = launch(Dispatchers.IO, start = CoroutineStart.UNDISPATCHED) {
                try { awaitCancellation() } finally { disconnect() }
            }
            try {
                currentCoroutineContext().ensureActive()
                http.instanceFollowRedirects = false
                http.connectTimeout = 15000
                http.readTimeout = 15000
                http.setRequestProperty("User-Agent", "DeskKite")
                http.setRequestProperty("Accept-Encoding", "identity")
                if (!followAssets) http.setRequestProperty("Accept", "application/vnd.github+json")
                when (http.responseCode) {
                    200 -> return@coroutineScope http.inputStream.use { read(it) }
                    301,302,303,307,308 -> {
                        if (!followAssets) throw UpdateFailure("发行信息地址已更改")
                        uri = redirect(uri, http.getHeaderField("Location") ?: throw UpdateFailure("下载地址无效"))
                    }
                    403,429 -> throw UpdateFailure("GitHub 暂时限制了请求，请稍后重试")
                    else -> throw UpdateFailure("未能获取更新，请重新检查发行信息")
                }
            } finally {
                try { disconnect() } finally { watcher.cancel() }
            }
        }
        throw UpdateFailure("下载重定向过多")
    }

    internal fun legacyFile(context: Context) = File(context.cacheDir, "preview-updates/ready/$tag.apk")
    private val cacheName = Regex(Regex.escape(tag) + """--([1-9][0-9]{0,8})-([0-9a-f]{64})\.apk""")
    private fun destination(context: Context, asset: Asset) =
        File(legacyFile(context).parentFile, "$tag--${asset.size}-${asset.sha256}.apk")

    internal fun cached(context: Context) = legacyFile(context).parentFile?.listFiles()?.singleOrNull {
        it.isFile && cacheName.matches(it.name)
    }

    private suspend fun matches(file: File, asset: Asset): Boolean {
        if (!file.isFile || file.length() != asset.size || asset.size !in 1..limit) return false
        val sha = MessageDigest.getInstance("SHA-256")
        file.inputStream().buffered().use { input ->
            val buf = ByteArray(64 * 1024)
            while (true) {
                currentCoroutineContext().ensureActive()
                val n = input.read(buf)
                if (n < 0) break
                sha.update(buf, 0, n)
            }
        }
        return sha.digest().joinToString("") { "%02x".format(it) } == asset.sha256
    }

    private fun publish(candidate: File, ready: File): File {
        if (candidate != ready && !candidate.renameTo(ready)) throw UpdateFailure("无法保存已校验的安装包")
        ready.parentFile?.listFiles()?.filter { it != ready && it.isFile && it.name.endsWith(".apk") }
            ?.forEach { it.delete() }
        return ready
    }

    @Suppress("DEPRECATION")
    internal fun verifyPackage(context: Context, apk: File) {
        val pm = context.packageManager
        val incoming = pm.getPackageArchiveInfo(apk.absolutePath, PackageManager.GET_SIGNING_CERTIFICATES)
            ?: throw UpdateFailure("无法识别下载的 APK")
        val current = pm.getPackageInfo(context.packageName, PackageManager.GET_SIGNING_CERTIFICATES)
        if (incoming.packageName != current.packageName || incoming.versionName != version ||
            incoming.longVersionCode <= current.longVersionCode)
            throw UpdateFailure("安装包的应用标识或版本不匹配")
        val expected = current.signingInfo?.apkContentsSigners?.toSet().orEmpty()
        if (expected.isEmpty() || incoming.signingInfo?.apkContentsSigners?.toSet() != expected)
            throw UpdateFailure("安装包签名与当前 DeskKite 不一致")
    }

    internal suspend fun stage(context: Context, asset: Asset, stream: InputStream, progress: suspend (Int) -> Unit): File =
        lock.withLock {
            val ready = destination(context, asset)
            val directory = ready.parentFile!!
            if (!directory.isDirectory && !directory.mkdirs()) throw UpdateFailure("无法创建更新缓存")
            val scratch = directory.parentFile!!
            // A killed process can leave a partial download outside the shared provider path.
            scratch.listFiles()?.filter { it.isFile && it.name.startsWith("apk-") && it.name.endsWith(".apk") }?.forEach { it.delete() }
            val temp = File.createTempFile("apk-", ".apk", scratch)
            try {
                val sha = MessageDigest.getInstance("SHA-256")
                var total = 0L
                var lastPercent = -1
                val deadline = SystemClock.elapsedRealtime() + 10 * 60 * 1000
                temp.outputStream().buffered().use { out ->
                    val buf = ByteArray(64 * 1024)
                    while (true) {
                        currentCoroutineContext().ensureActive()
                        if (SystemClock.elapsedRealtime() > deadline) throw UpdateFailure("下载超时，请重试")
                        val n = stream.read(buf)
                        if (n < 0) break
                        total += n
                        if (total > asset.size || total > limit) throw UpdateFailure("安装包大小不匹配")
                        sha.update(buf, 0, n)
                        out.write(buf, 0, n)
                        val percent = (100 * total / asset.size).toInt()
                        if (percent != lastPercent) { lastPercent = percent; progress(percent) }
                    }
                }
                if (total != asset.size || sha.digest().joinToString("") { "%02x".format(it) } != asset.sha256)
                    throw UpdateFailure("安装包完整性校验失败，请重新下载")
                verifyPackage(context, temp)
                currentCoroutineContext().ensureActive()
                publish(temp, ready)
            } finally { temp.delete() }
        }

    suspend fun download(context: Context, progress: suspend (Int) -> Unit,
        open: (URI) -> java.net.HttpURLConnection = { it.toURL().openConnection() as HttpsURLConnection }
    ) = withContext(Dispatchers.IO) {
        val asset = readHttp(infoUrl, false, open) {
            val buf = ByteArray(256 * 1024)
            var count = 0
            while (count < buf.size) {
                currentCoroutineContext().ensureActive()
                val n = it.read(buf, count, buf.size-count)
                if (n < 0) break
                count += n
            }
            if (count == buf.size) throw UpdateFailure("发行信息过大")
            metadata(JSONObject(String(buf, 0, count, Charsets.UTF_8)))
        }
        val reusable = lock.withLock {
            val ready = destination(context, asset)
            val existing = listOf(ready, legacyFile(context)).firstOrNull { matches(it, asset) }
            existing?.let {
                verifyPackage(context, it)
                currentCoroutineContext().ensureActive()
                publish(it, ready)
            }
        }
        if (reusable != null) { progress(100); reusable }
        else readHttp(assetUrl, true, open) { stage(context, asset, it, progress) }
    }

    @Suppress("DEPRECATION")
    suspend fun installer(context: Context): Intent = withContext(Dispatchers.IO) {
        lock.withLock {
            val file = cached(context) ?: throw UpdateFailure("已下载的安装包不可用，请重新下载")
            val record = cacheName.matchEntire(file.name)!!.groupValues
            if (!matches(file, Asset(record[1].toLong(), record[2]))) {
                file.delete()
                throw UpdateFailure("安装包完整性校验失败，请重新下载")
            }
            verifyPackage(context, file)
            installerIntent(context, file)
        }
    }

    private fun installerIntent(context: Context, file: File): Intent {
        if (!context.packageManager.canRequestPackageInstalls())
            return Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
        val uri = FileProvider.getUriForFile(context, context.packageName + ".updates", file)
        val intent = Intent(Intent.ACTION_INSTALL_PACKAGE, uri).apply {
            clipData = ClipData.newRawUri("DeskKite", uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        val systemHandler = context.packageManager.queryIntentActivities(intent,
            PackageManager.MATCH_DEFAULT_ONLY or PackageManager.MATCH_SYSTEM_ONLY).firstOrNull()?.activityInfo
            ?: throw android.content.ActivityNotFoundException()
        return intent.setClassName(systemHandler.packageName, systemHandler.name)
    }
}
