package app.kaset.mobile.data

import android.content.Context
import app.kaset.mobile.audio.CoreProvider
import app.kaset.mobile.audio.DeckSfx
import app.kaset.mobile.kasetcore.AndroidAudioSettings
import app.kaset.mobile.kasetcore.AndroidEqPreset
import app.kaset.mobile.kasetcore.AndroidArtistProfile
import app.kaset.mobile.kasetcore.AndroidAuthStatus
import app.kaset.mobile.kasetcore.AndroidBackupImportResult
import app.kaset.mobile.kasetcore.AndroidImportCandidate
import app.kaset.mobile.kasetcore.AndroidImportMatchRow
import app.kaset.mobile.kasetcore.AndroidImportResult
import app.kaset.mobile.kasetcore.AndroidLikedFilterStatus
import app.kaset.mobile.kasetcore.AndroidLyrics
import app.kaset.mobile.kasetcore.AndroidNonMusicCleanResult
import app.kaset.mobile.kasetcore.AndroidNonMusicScan
import app.kaset.mobile.kasetcore.AndroidLrclibCandidate
import app.kaset.mobile.kasetcore.AndroidPlaylist
import app.kaset.mobile.kasetcore.AndroidSyncResult
import app.kaset.mobile.kasetcore.AndroidDiagnostics
import app.kaset.mobile.kasetcore.AndroidListeningStats
import app.kaset.mobile.kasetcore.AndroidStatsPng
import app.kaset.mobile.kasetcore.MonthlyRecapDto
import app.kaset.mobile.kasetcore.RecapRemoteConfigDto
import app.kaset.mobile.kasetcore.AndroidProfileInfo
import app.kaset.mobile.kasetcore.AndroidReleaseCheck
import app.kaset.mobile.kasetcore.AndroidRemovedEntry
import app.kaset.mobile.kasetcore.AndroidTrack
import app.kaset.mobile.kasetcore.FfiYouTubeLikedSyncReport
import app.kaset.mobile.kasetcore.KasetCoreHandle
import app.kaset.mobile.kasetcore.OfflineStorageStats
import app.kaset.mobile.kasetcore.OfflineTrackInfo
import android.graphics.Bitmap
import androidx.core.graphics.drawable.toBitmap
import app.kaset.mobile.audio.coverUrlAman
import app.kaset.mobile.audio.coverUrlHd
import app.kaset.mobile.audio.coverUrlHq
import app.kaset.mobile.ui.clearAndroidSeasonalAccountPrefs
import app.kaset.mobile.ui.recordAndroidSeasonalInteraction
import coil.imageLoader
import coil.request.ImageRequest
import coil.request.SuccessResult
import java.io.File
import java.io.FileOutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Satu pintu ke `kaset-core`.
 *
 * Semua panggilan UniFFI blocking, jadi selalu lewat `Dispatchers.IO`.
 * Handle dipakai bersama `KasetMediaService` (satu SQLite) via [CoreProvider].
 */
class KasetRepository(context: Context) {

    private val appContext = context.applicationContext

    private fun handle(): KasetCoreHandle =
        CoreProvider.get(appContext.filesDir.absolutePath)

    fun recordSeasonalInteraction() {
        recordAndroidSeasonalInteraction(appContext)
    }

    private suspend fun <T> io(blok: (KasetCoreHandle) -> T): Result<T> =
        withContext(Dispatchers.IO) { runCatching { blok(handle()) } }

    suspend fun ping(): String = io { it.ping() }.getOrDefault("kaset-core tidak tersedia")

    suspend fun playlists(): List<AndroidPlaylist> =
        io { it.listPlaylists() }.getOrElse { emptyList() }

    suspend fun playlistTracks(id: String): List<AndroidTrack> =
        io { it.getPlaylistTracks(id) }.getOrElse { emptyList() }

    suspend fun recents(limit: Int = 20): List<AndroidTrack> =
        io { it.getRecentTracks(limit.toUInt()) }.getOrElse { emptyList() }

    suspend fun liked(): List<AndroidTrack> =
        io { it.listLikedTracks() }.getOrElse { emptyList() }

    suspend fun clearHistory(): Long =
        io { it.clearHistory().toLong() }.getOrElse { 0L }

    suspend fun isLiked(videoId: String): Boolean =
        io { it.isLiked(videoId) }.getOrElse { false }

    suspend fun toggleLike(track: AndroidTrack): Boolean? =
        io { it.toggleLike(track) }.getOrNull()

    suspend fun search(query: String): Result<List<AndroidTrack>> =
        io { it.searchTracks(query) }

    suspend fun createPlaylist(name: String): Result<AndroidPlaylist> =
        io { it.createPlaylist(name) }

    suspend fun renamePlaylist(id: String, name: String): Result<AndroidPlaylist> =
        io { it.renamePlaylist(id, name) }

    suspend fun deletePlaylist(id: String): Result<Unit> =
        io { it.deletePlaylist(id) }

    suspend fun addToPlaylist(id: String, track: AndroidTrack): Result<Unit> =
        io { it.addTrackToPlaylist(id, track) }

    suspend fun removeFromPlaylist(id: String, videoId: String): Result<Boolean> =
        io { it.removeTrackFromPlaylist(id, videoId) }

    // ------------------------------------------------------ audio engine v1.3.0

    suspend fun audioSettings(): Result<AndroidAudioSettings> =
        io {
            it.audioSettings().also { s -> if (s.deckSfx) DeckSfx.siapkan(it) }
        }

    suspend fun audioPresets(): List<AndroidEqPreset> =
        io { it.audioEqPresets() }.getOrElse { emptyList() }

    /** `blok` memanggil salah satu FFI `audio*` yang mengembalikan setelan baru. */
    suspend fun ubahAudio(
        blok: (KasetCoreHandle) -> AndroidAudioSettings,
    ): Result<AndroidAudioSettings> =
        io {
            blok(it).also { s -> if (s.deckSfx) DeckSfx.siapkan(it) }
        }

    // ---------------------------------------------------------- offline 4B-2

    suspend fun offlineTracks(): List<OfflineTrackInfo> =
        io { it.daftarUnduhanOffline() }.getOrElse { emptyList() }

    suspend fun offlineIds(): List<String> =
        io { it.daftarIdUnduhanOffline() }.getOrElse { emptyList() }

    suspend fun offlineStats(): OfflineStorageStats =
        io { it.statistikUnduhanOffline() }
            .getOrElse { OfflineStorageStats(trackCount = 0L, totalBytes = 0L) }

    suspend fun cekOffline(videoId: String): OfflineTrackInfo? =
        io { it.cekFileOffline(videoId) }.getOrNull()

    suspend fun unduhOffline(track: AndroidTrack): Result<OfflineTrackInfo> = io {
        it.unduhLaguOffline(
            videoId = track.videoId,
            title = track.title,
            artist = track.artist,
            album = track.album.orEmpty(),
            durationSecs = (track.durationMs ?: 0L) / 1000L,
            coverUrl = track.coverUrl,
        )
    }

    suspend fun batalUnduh(videoId: String): Boolean =
        io { it.batalUnduhOffline(videoId) }.getOrElse { false }

    suspend fun hapusUnduhan(videoId: String): Result<Unit> =
        io { it.hapusUnduhanOffline(videoId) }

    suspend fun hapusSemuaUnduhan(): Long =
        io { it.hapusSemuaUnduhanOffline() }.getOrElse { 0L }

    // ------------------------------------------------- cover offline permanen

    private val coverDir: File
        get() = File(appContext.filesDir, "offline_covers").also { it.mkdirs() }

    /** File cover permanen, atau null bila belum ada. */
    fun coverLokal(videoId: String): File? {
        if (videoId.isBlank()) return null
        val f = File(coverDir, "$videoId.jpg")
        return f.takeIf { it.exists() && it.length() > 0L }
    }

    fun coverLokalPath(videoId: String): String? = coverLokal(videoId)?.absolutePath

    /**
     * Simpan cover ke `filesDir/offline_covers/<video_id>.jpg` (JPEG 85, maks
     * 512 px, tulis `.tmp` → rename). Best-effort: gagal cover tidak pernah
     * menggagalkan unduhan audio.
     */
    suspend fun simpanCoverOffline(videoId: String, urls: List<String>) = withContext(Dispatchers.IO) {
        if (videoId.isBlank() || coverLokal(videoId) != null) return@withContext
        val unik = urls.mapNotNull { it.trim().takeIf(String::isNotBlank) }.distinct()
        for (u in unik) {
            val drawable = runCatching {
                (appContext.imageLoader.execute(
                    ImageRequest.Builder(appContext)
                        .data(u)
                        .size(512, 512)
                        .allowHardware(false)
                        .build(),
                ) as? SuccessResult)?.drawable
            }.getOrNull() ?: continue
            val bitmap = runCatching { drawable.toBitmap() }.getOrNull() ?: continue
            val sisi = maxOf(bitmap.width, bitmap.height).coerceAtLeast(1)
            val kotak = if (sisi > 512) {
                val skala = 512f / sisi
                Bitmap.createScaledBitmap(
                    bitmap,
                    (bitmap.width * skala).toInt().coerceAtLeast(1),
                    (bitmap.height * skala).toInt().coerceAtLeast(1),
                    true,
                )
            } else {
                bitmap
            }
            val tmp = File(coverDir, "$videoId.jpg.tmp")
            val ok = runCatching {
                FileOutputStream(tmp).use { out -> kotak.compress(Bitmap.CompressFormat.JPEG, 85, out) }
            }.isSuccess
            if (kotak !== bitmap) kotak.recycle()
            if (ok && tmp.renameTo(File(coverDir, "$videoId.jpg"))) return@withContext
            tmp.delete()
        }
    }

    fun hapusCoverOffline(videoId: String) {
        if (videoId.isBlank()) return
        File(coverDir, "$videoId.jpg").delete()
        File(coverDir, "$videoId.jpg.tmp").delete()
    }

    fun hapusSemuaCoverOffline() {
        coverDir.listFiles()?.forEach { it.delete() }
        coverDir.delete()
    }

    /** Isi cover yang hilang untuk lagu offline lama (saat online). */
    suspend fun backfillCovers(tracks: List<OfflineTrackInfo>) = withContext(Dispatchers.IO) {
        for (t in tracks) {
            if (coverLokal(t.videoId) != null) continue
            simpanCoverOffline(t.videoId, kandidatCoverUrl(t.coverUrl))
        }
    }

    fun kandidatCoverUrl(coverUrl: String?): List<String> =
        listOf(coverUrlAman(coverUrl), coverUrl, coverUrlHd(coverUrl), coverUrlHq(coverUrl))
            .mapNotNull { it?.trim()?.takeIf(String::isNotBlank) }
            .distinct()

    suspend fun lyrics(track: AndroidTrack): AndroidLyrics? = io {
        it.getOrFetchLyrics(
            track.videoId,
            track.title,
            track.artist,
            track.durationMs?.takeIf { d -> d > 0 }?.div(1000.0),
        )
    }.getOrNull()

    // ---------------------------------------------------------------- akun A4

    suspend fun authStatus(): Result<AndroidAuthStatus> = io { it.getAuthStatus() }

    suspend fun oauthUrl(redirectUri: String): Result<String> =
        io { it.buildGoogleOauthUrl(redirectUri) }

    suspend fun oauthUrlYoutubeLiked(redirectUri: String): Result<String> =
        io { it.buildGoogleOauthUrlYoutubeLiked(redirectUri) }

    suspend fun hasValidYoutubeToken(): Boolean =
        io { it.hasValidYoutubeToken() }.getOrElse { false }

    /**
     * Sync YouTube Liked dengan mode filter eksplisit (`off` | `balanced` |
     * `strict`); string kosong = mode yang tersimpan di core (v1.3.0).
     */
    suspend fun syncYoutubeLiked(mode: String): Result<FfiYouTubeLikedSyncReport> =
        io { it.syncYoutubeLikedWithMode(mode) }

    // ------------------------------------------------ v1.3.0 filter YT Liked

    suspend fun likedFilter(): AndroidLikedFilterStatus? =
        io { it.getYoutubeLikedFilter() }.getOrNull()

    suspend fun setLikedFilter(mode: String): Result<AndroidLikedFilterStatus> =
        io { it.setYoutubeLikedFilter(mode) }

    /** Pratinjau saja; tidak mengubah apa pun. Offline (memindai data tersimpan). */
    suspend fun scanNonMusic(mode: String): Result<AndroidNonMusicScan> =
        io { it.scanNonMusic(mode) }

    suspend fun cleanNonMusic(mode: String): Result<AndroidNonMusicCleanResult> =
        io { it.cleanNonMusic(mode) }

    suspend fun restoreNonMusic(
        playlistId: String,
        entries: List<AndroidRemovedEntry>,
    ): Result<UInt> = io { it.restoreNonMusic(playlistId, entries) }

    // ----------------------------------------------------- v1.3.0 profil artis

    /** Instan: hanya koleksi + statistik mendengar di perangkat. */
    suspend fun artistProfileLocal(nama: String): Result<AndroidArtistProfile> =
        io { it.getArtistProfileLocal(nama) }

    /** Online (timeout ±12 dtk di core) digabung data lokal; blocking → IO. */
    suspend fun artistProfile(nama: String): Result<AndroidArtistProfile> =
        io { it.getArtistProfile(nama) }

    fun isNeedsReauth(t: Throwable): Boolean {
        val mentah = (t as? app.kaset.mobile.kasetcore.FfiException.Core)?.detail
            ?: t.message
            ?: return false
        return mentah.trim().startsWith("NEEDS_REAUTH:")
    }

    suspend fun handleOauthCallback(url: String): Result<AndroidAuthStatus> =
        io { it.handleOauthCallback(url) }

    suspend fun refreshSession(): Result<AndroidAuthStatus> =
        io { it.refreshSessionIfNeeded() }

    suspend fun signOut(): Result<Unit> = io {
        clearAndroidSeasonalAccountPrefs(appContext)
        it.signOut()
    }

    fun clearSeasonalAccountPrefs() {
        clearAndroidSeasonalAccountPrefs(appContext)
    }

    suspend fun syncNow(): Result<AndroidSyncResult> = io { it.syncNow() }

    // --------------------------------------------------------------- impor A4

    suspend fun importCsv(name: String, isi: String): Result<AndroidImportResult> =
        io { it.importCsvPlaylist(name, isi) }

    suspend fun importLyrics(videoId: String, lrc: String): Result<AndroidLyrics> =
        io { it.importCustomLyrics(videoId, lrc) }

    // ------------------------------------------------------------- lirik A5

    suspend fun setLyricsOffset(videoId: String, offsetMs: Long): Result<AndroidLyrics> =
        io { it.setLyricsOffset(videoId, offsetMs) }

    suspend fun deleteLyrics(videoId: String): Result<Unit> =
        io { it.deleteLyrics(videoId) }

    suspend fun searchLrclib(query: String): Result<List<AndroidLrclibCandidate>> =
        io { it.searchLrclib(query) }

    suspend fun applyLrclib(
        videoId: String,
        synced: String?,
        plain: String?,
    ): Result<AndroidLyrics> = io { it.applyLrclibLyrics(videoId, synced, plain) }

    suspend fun translateLyrics(videoId: String, targetLang: String): Result<List<String>> =
        io { it.translateLyrics(videoId, targetLang) }

    // ---------------------------------------------------- pencarian & rekomendasi A5

    suspend fun searchHistory(): List<String> =
        io { it.listSearchHistory() }.getOrElse { emptyList() }

    suspend fun addSearchHistory(query: String) {
        io { it.addSearchHistory(query) }
    }

    suspend fun removeSearchHistory(query: String) {
        io { it.removeSearchHistory(query) }
    }

    suspend fun clearSearchHistory(): Long =
        io { it.clearSearchHistory().toLong() }.getOrElse { 0L }

    suspend fun searchSuggestions(query: String): List<String> =
        io { it.searchSuggestions(query) }.getOrElse { emptyList() }

    suspend fun relatedTracks(videoId: String): Result<List<AndroidTrack>> =
        io { it.fetchRelatedTracks(videoId) }

    suspend fun homeRecommendations(): List<AndroidTrack> =
        io { it.getHomeRecommendations() }.getOrElse { emptyList() }

    suspend fun smartShuffle(tracks: List<AndroidTrack>, activeIndex: Int): Result<List<AndroidTrack>> =
        io { it.smartShuffleTracks(tracks, activeIndex.toLong()) }


    // ------------------------------------------------------------- konto A6

    suspend fun sendEmailOtp(email: String): Result<Unit> =
        io { it.sendEmailOtp(email) }

    suspend fun verifyEmailOtp(email: String, token: String): Result<AndroidAuthStatus> =
        io { it.verifyEmailOtp(email, token) }

    // ------------------------------------------------ bio & cover 3 mode A6

    suspend fun updatePlaylistDetails(
        id: String,
        name: String,
        description: String,
    ): Result<AndroidPlaylist> = io { it.updatePlaylistDetails(id, name, description) }

    suspend fun setPlaylistCoverMode(id: String, mode: String): Result<AndroidPlaylist> =
        io { it.setPlaylistCoverMode(id, mode) }

    suspend fun setPlaylistCustomCover(
        id: String,
        bytes: ByteArray,
        ext: String,
    ): Result<String> = io { it.setPlaylistCustomCover(id, bytes, ext) }

    // ---------------------------------------------------------------- mix A6

    suspend fun buildMix(
        sourceIds: List<String>,
        includeFavorites: Boolean,
        mode: String,
        limit: Int,
    ): Result<List<AndroidTrack>> = io {
        it.buildMixTracks(sourceIds, includeFavorites, mode, limit.toUInt())
    }

    suspend fun saveMix(name: String, trackIds: List<String>): Result<AndroidPlaylist> =
        io { it.saveMixPlaylist(name, trackIds) }

    // -------------------------------------------------------------- impor A6

    suspend fun importYoutube(url: String, name: String?): Result<AndroidImportResult> =
        io { it.importYoutubeUrl(url, name) }

    suspend fun importParse(raw: String): Result<List<AndroidImportCandidate>> =
        io { it.importParseText(raw) }

    suspend fun importMatch(candidate: AndroidImportCandidate): Result<AndroidImportMatchRow> =
        io { it.importMatchCandidate(candidate) }

    suspend fun importCommit(name: String, tracks: List<AndroidTrack>): Result<AndroidPlaylist> =
        io { it.importCommitMatched(name, tracks) }

    suspend fun failedCsv(rows: List<AndroidImportMatchRow>): Result<String> =
        io { it.exportFailedImportCsv(rows) }

    // ------------------------------------------------------------- backup A6

    suspend fun exportLibraryJson(): Result<String> = io { it.exportLibraryJson() }

    suspend fun importLibraryJson(json: String): Result<AndroidBackupImportResult> =
        io { it.importLibraryJson(json) }

    /** Pesan error ringkas untuk UI (UniFFI membungkus detail dengan awalan). */

    // ------------------------------------------------------------- A7 lengkap

    suspend fun listeningStats(range: String): AndroidListeningStats? =
        io { it.getListeningStats(range) }.getOrNull()

    suspend fun daftarBulanArsip(): List<String> =
        io { it.daftarBulanArsip() }.getOrDefault(emptyList())

    suspend fun rekapBulanan(tahun: Int, bulan: UInt): MonthlyRecapDto? =
        io { it.rekapBulanan(tahun, bulan) }.getOrNull()

    suspend fun recapRemoteConfig(): RecapRemoteConfigDto? =
        io { it.getRecapRemoteConfig() }.getOrNull()

    suspend fun exportStatsPng(range: String, lang: String): Result<AndroidStatsPng> =
        io { it.exportStatsPng(range, lang) }

    suspend fun formatPesanStatsTersimpan(nama: String): String =
        io { it.formatPesanStatsTersimpan(nama) }.getOrElse {
            "${app.kaset.mobile.ui.I18n.t("StatGambarDisimpanGaleri")}: $nama"
        }

    suspend fun formatPesanStatsGagalSimpan(alasan: String): String =
        io { it.formatPesanStatsGagalSimpan(alasan) }.getOrElse {
            app.kaset.mobile.ui.I18n.t("StatGambarGagalGaleri")
        }

    suspend fun exportStatsJson(): Result<String> = io { it.exportStatsJson() }

    suspend fun importStatsJson(json: String): Result<UInt> = io { it.importStatsJson(json) }

    suspend fun resetListeningStats(): Result<UInt> = io { it.resetListeningStats() }

    suspend fun language(): String = io { it.getLanguage() }.getOrDefault("id")

    suspend fun setLanguage(code: String): String =
        io { it.setLanguage(code) }.getOrDefault("id")

    suspend fun i18nStrings(code: String): Map<String, String> =
        io { it.getI18nStrings(code) }.getOrDefault(emptyMap())

    suspend fun checkUpdate(currentVersion: String): Result<AndroidReleaseCheck> =
        io { it.checkAndroidUpdate(currentVersion) }

    suspend fun profileInfo(): AndroidProfileInfo? = io { it.getProfileInfo() }.getOrNull()

    suspend fun updateProfileName(name: String): Result<Unit> =
        io { it.updateProfileName(name) }

    suspend fun setProfileAvatar(bytes: ByteArray, ext: String): Result<String> =
        io { it.setProfileAvatar(bytes, ext) }

    suspend fun clearProfileAvatar(): Result<Unit> = io { it.clearProfileAvatar() }

    suspend fun diagnostics(): AndroidDiagnostics? = io { it.getDiagnostics() }.getOrNull()

    fun pesan(t: Throwable): String {
        val mentah = (t as? app.kaset.mobile.kasetcore.FfiException.Core)?.detail
            ?: t.message
            ?: "gagal memuat data"
        return mentah
            .removePrefix("detail=")
            .trim()
            .removePrefix("NEEDS_REAUTH:")
            .trim()
            .take(140)
    }
}
