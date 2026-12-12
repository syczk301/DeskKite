package dev.deskkite.preview

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import java.io.File
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

/** Publish only the completed, verified staging file into the user-selected document tree. */
internal suspend fun publishToSelectedFolder(context: Context, source: File, tree: Uri): SavedDownload {
    require(tree.scheme == "content" && DocumentsContract.isTreeUri(tree))
    val resolver = context.contentResolver
    val parent = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
    currentCoroutineContext().ensureActive()
    // createDocument allocates a new item, including when the provider disambiguates its name.
    val target = requireNotNull(DocumentsContract.createDocument(resolver, parent, "application/octet-stream", source.name))
    try {
        requireNotNull(resolver.openOutputStream(target, "w")).use { output -> writeFile(source, output) }
        currentCoroutineContext().ensureActive()
    } catch (failure: Throwable) {
        runCatching { DocumentsContract.deleteDocument(resolver, target) }
        throw failure
    }
    val actualName = try {
        resolver.query(target, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) cursor.getString(0)?.takeIf { it.isNotBlank() } else null
        }
    } catch (failure: RuntimeException) {
        android.util.Log.w("DeskKite", "Saved document name unavailable", failure)
        null
    }
    return SavedDownload(actualName, "已保存到所选文件夹")
}
