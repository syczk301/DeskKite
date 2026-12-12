package dev.deskkite.preview

import android.graphics.Bitmap
import java.io.File
import java.security.MessageDigest
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.withContext

// Queue all directory changes, including logout, across activity recreation.
internal class CoverStore(private val dir: File) {
    private companion object {
        val queue = java.util.concurrent.Executors.newSingleThreadExecutor().asCoroutineDispatcher()
        val allowed = mutableMapOf<File, Set<String>>()
        fun digest(value: String) = MessageDigest.getInstance("SHA-256").digest(value.toByteArray())
        fun name(token: String, id: String) = android.util.Base64.encodeToString(
            digest("cover-name-v1\u0000$token\u0000$id"), android.util.Base64.URL_SAFE or android.util.Base64.NO_WRAP or android.util.Base64.NO_PADDING)
        // The high-entropy session token itself is protected by Vault in AndroidKeyStore.
        fun key(token: String) = SecretKeySpec(digest("cover-key-v1\u0000$token"), "AES")
    }

    fun retain(token: String, ids: Set<String>) {
        queue.executor.execute {
            val keep = if (token.isBlank()) emptySet() else ids.filter { it.isNotBlank() }.map { name(token,it) }.toSet()
            if (keep.isEmpty()) allowed.remove(dir) else allowed[dir] = keep
            runCatching { dir.listFiles()?.filter { it.name !in keep }?.forEach { it.delete() } }
        }
    }

    fun clear() = retain("", emptySet())

    fun store(token: String, id: String, jpeg: ByteArray) {
        if (jpeg.size !in 1..262144) return
        queue.executor.execute {
            val n = name(token, id)
            if (n !in allowed[dir].orEmpty()) return@execute
            runCatching {
                val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                cipher.init(Cipher.ENCRYPT_MODE, key(token))
                check(cipher.iv.size == 12)
                cipher.updateAAD(n.toByteArray())
                val target = File(dir, n)
                dir.mkdirs()
                val tmp = File.createTempFile("cover", ".tmp", dir)
                try {
                    tmp.writeBytes(cipher.iv + cipher.doFinal(jpeg))
                    check(tmp.renameTo(target))
                } finally { tmp.delete() }
                dir.listFiles()?.filter { it != target }?.sortedByDescending { it.lastModified() }
                    ?.drop(7)?.forEach { it.delete() }
            }
        }
    }

    suspend fun load(token: String, id: String): Bitmap? = withContext(queue) {
        val n = name(token, id)
        if (n !in allowed[dir].orEmpty()) return@withContext null
        val file = File(dir, n)
        if (!file.isFile) return@withContext null
        runCatching {
            val size = file.length()
            check(size in 29L..262172L)
            val bytes = ByteArray(size.toInt())
            file.inputStream().use { java.io.DataInputStream(it).readFully(bytes) }
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, key(token), GCMParameterSpec(128,bytes,0,12))
            cipher.updateAAD(n.toByteArray())
            val bitmap = checkNotNull(decodeCover(cipher.doFinal(bytes,12,bytes.size-12)))
            file.setLastModified(System.currentTimeMillis())
            bitmap
        }.onFailure { file.delete() }.getOrNull()
    }
}
