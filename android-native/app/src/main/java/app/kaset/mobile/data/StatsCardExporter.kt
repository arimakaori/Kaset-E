package app.kaset.mobile.data

import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import java.io.File
import java.io.FileOutputStream

/**
 * Menulis PNG statistik hasil `kaset-core` ke cache aplikasi lalu membagikannya
 * lewat Android Share Sheet (tanpa izin penyimpanan tambahan). Nama berkas
 * mengikuti `Kaset-Stats-<rentang>-<tanggal>.png` dari core (slug mengikuti
 * bahasa aplikasi).
 *
 * Cache `cache/stats` dibersihkan setiap ekspor baru supaya berkas lama tidak
 * menumpuk. Semua kegagalan I/O, FileProvider, atau Share Sheet dibungkus
 * `Result` sehingga pemanggil bisa menampilkan pesan galat tanpa crash; bila
 * penulisan gagal di tengah jalan, berkas parsial dihapus.
 */
object StatsCardExporter {
    private fun dirStats(context: Context): File = File(context.cacheDir, "stats")

    /** Hapus semua berkas ekspor statistik lama dari cache. Tidak pernah melempar. */
    fun bersihkanCache(context: Context) {
        runCatching {
            val dir = dirStats(context)
            if (dir.isDirectory) {
                dir.listFiles()?.forEach { it.delete() }
            }
        }
    }

    fun share(
        context: Context,
        fileName: String,
        bytes: ByteArray,
        chooserTitle: String,
    ): Result<File> = runCatching {
        require(fileName.endsWith(".png") && !fileName.contains('/') && !fileName.contains('\\')) {
            "nama berkas statistik tidak valid"
        }
        require(
            bytes.size > 8 &&
                bytes[0] == 0x89.toByte() &&
                bytes[1] == 0x50.toByte() &&
                bytes[2] == 0x4E.toByte() &&
                bytes[3] == 0x47.toByte(),
        ) { "data gambar statistik tidak valid" }

        val dir = dirStats(context)
        if (!dir.isDirectory && !dir.mkdirs() && !dir.isDirectory) {
            error("gagal membuat folder cache statistik")
        }
        // Ekspor baru menggantikan berkas lama; tidak ada penumpukan cache.
        bersihkanCache(context)

        val file = File(dir, fileName)
        try {
            FileOutputStream(file).use { it.write(bytes) }
        } catch (t: Throwable) {
            runCatching { file.delete() }
            throw t
        }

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
