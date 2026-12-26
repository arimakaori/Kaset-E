package app.kaset.mobile.data

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import androidx.core.content.FileProvider
import app.kaset.mobile.ui.I18n
import java.io.File
import java.io.FileOutputStream

/**
 * Menulis PNG statistik hasil `kaset-core` ke Galeri (MediaStore, API 29+)
 * atau cache aplikasi untuk Android Share Sheet. Nama berkas persis
 * `Kaset-Stats-<rentang>-<tanggal>.png` dari core (slug mengikuti bahasa
 * aplikasi) tanpa awalan tambahan; bila nama sudah ada, MediaStore yang
 * menangani penamaan unik.
 *
 * Simpan ke Galeri memakai `RELATIVE_PATH = Pictures/Kaset`, `DISPLAY_NAME`,
 * `MIME image/png`, dan pola `IS_PENDING` sehingga tidak butuh izin
 * penyimpanan di API 29+. Di bawah API 29 simpan galeri tidak didukung
 * (tidak menambah izin lama); UI menawarkan Bagikan sebagai cadangan.
 *
 * Cache `cache/stats` dibersihkan setiap ekspor baru dan setelah simpan ke
 * Galeri berhasil supaya berkas lama tidak menumpuk. Semua kegagalan I/O,
 * FileProvider, MediaStore, atau Share Sheet dibungkus `Result` sehingga
 * pemanggil bisa menampilkan pesan galat tanpa crash; bila penulisan gagal di
 * tengah jalan, berkas/entri parsial dihapus.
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

    private fun validasiBerkas(fileName: String, bytes: ByteArray) {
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
    }

    /**
     * Simpan PNG ke Galeri lewat MediaStore tanpa izin tambahan (API 29+).
     * `DISPLAY_NAME` memakai nama berkas dari core apa adanya; duplikat
     * diserahkan ke MediaStore. Mengembalikan nama berkas yang diminta.
     */
    fun simpanKeGaleri(context: Context, fileName: String, bytes: ByteArray): Result<String> =
        runCatching {
            validasiBerkas(fileName, bytes)
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
                throw IllegalStateException(I18n.t("StatGambarGaleriTakDidukung"))
            }

            val resolver = context.contentResolver
            val values = ContentValues().apply {
                put(MediaStore.Images.Media.DISPLAY_NAME, fileName)
                put(MediaStore.Images.Media.MIME_TYPE, "image/png")
                put(
                    MediaStore.Images.Media.RELATIVE_PATH,
                    "${Environment.DIRECTORY_PICTURES}/Kaset",
                )
                put(MediaStore.Images.Media.IS_PENDING, 1)
            }
            val uri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)
                ?: throw IllegalStateException()
            try {
                val keluaran = resolver.openOutputStream(uri) ?: throw IllegalStateException()
                keluaran.use { it.write(bytes) }
                val selesai = ContentValues().apply {
                    put(MediaStore.Images.Media.IS_PENDING, 0)
                }
                resolver.update(uri, selesai, null, null)
            } catch (t: Throwable) {
                // Jangan tinggalkan entri setengah jadi di Galeri.
                runCatching { resolver.delete(uri, null, null) }
                throw t
            }
            // Gambar sudah permanen di Galeri; cache lama tidak dipakai lagi.
            bersihkanCache(context)
            fileName
        }

    fun share(
        context: Context,
        fileName: String,
        bytes: ByteArray,
        chooserTitle: String,
    ): Result<File> = runCatching {
        validasiBerkas(fileName, bytes)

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
