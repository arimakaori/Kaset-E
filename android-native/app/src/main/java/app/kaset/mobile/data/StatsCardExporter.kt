package app.kaset.mobile.data

import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import java.io.File
import java.io.FileOutputStream

/**
 * Menulis PNG statistik hasil `kaset-core` ke cache aplikasi lalu membagikannya
 * lewat Android Share Sheet (tanpa izin penyimpanan tambahan). Nama berkas
 * mengikuti `Kaset-Stats-<rentang>-<tanggal>.png` dari core.
 */
object StatsCardExporter {
    fun share(
        context: Context,
        fileName: String,
        bytes: ByteArray,
        chooserTitle: String,
    ): Result<File> = runCatching {
        require(fileName.endsWith(".png") && !fileName.contains('/') && !fileName.contains('\\')) {
            "nama berkas statistik tidak valid"
        }
        val dir = File(context.cacheDir, "stats").apply { mkdirs() }
        val file = File(dir, fileName)
        FileOutputStream(file).use { it.write(bytes) }
        val uri = FileProvider.getUriForFile(
            context,
            "${context.packageName}.fileprovider",
            file,
        )
        val shareIntent = Intent(Intent.ACTION_SEND).apply {
            type = "image/png"
            putExtra(Intent.EXTRA_STREAM, uri)
            putExtra(Intent.EXTRA_SUBJECT, fileName.removeSuffix(".png"))
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        val chooser = Intent.createChooser(shareIntent, chooserTitle).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(chooser)
        file
    }
}
