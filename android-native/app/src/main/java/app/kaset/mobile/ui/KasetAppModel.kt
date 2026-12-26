package app.kaset.mobile.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.kaset.mobile.audio.PlaybackController
import app.kaset.mobile.data.KasetPrefs
import app.kaset.mobile.data.KasetRepository
import app.kaset.mobile.kasetcore.AndroidArtistProfile
import app.kaset.mobile.kasetcore.AndroidAuthStatus
import app.kaset.mobile.kasetcore.AndroidBackupImportResult
import app.kaset.mobile.kasetcore.AndroidImportCandidate
import app.kaset.mobile.kasetcore.AndroidImportMatchRow
import app.kaset.mobile.kasetcore.AndroidImportResult
import app.kaset.mobile.kasetcore.AndroidDiagnostics
import app.kaset.mobile.kasetcore.AndroidListeningStats
import app.kaset.mobile.kasetcore.AndroidStatsPng
import app.kaset.mobile.kasetcore.MonthlyRecapDto
import app.kaset.mobile.kasetcore.RecapRemoteConfigDto
import app.kaset.mobile.kasetcore.AndroidLrclibCandidate
import app.kaset.mobile.kasetcore.AndroidProfileInfo
import app.kaset.mobile.kasetcore.AndroidReleaseCheck
import app.kaset.mobile.kasetcore.AndroidLikedFilterStatus
import app.kaset.mobile.kasetcore.AndroidLyrics
import app.kaset.mobile.kasetcore.AndroidNonMusicCleanResult
import app.kaset.mobile.kasetcore.AndroidNonMusicScan
import app.kaset.mobile.kasetcore.AndroidPlaylist
import app.kaset.mobile.kasetcore.AndroidTrack
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import app.kaset.mobile.audio.DeckSfx
import app.kaset.mobile.audio.KasetAudioBus
import app.kaset.mobile.audio.terapkan
import app.kaset.mobile.kasetcore.AndroidAudioSettings
import app.kaset.mobile.kasetcore.AndroidEqPreset
import app.kaset.mobile.kasetcore.KasetCoreHandle
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** State aplikasi A3. Bukan ViewModel: dibuat sekali di `KasetApp` dengan `remember`. */
class KasetAppModel(
    private val repo: KasetRepository,
    val playback: PlaybackController,
    private val scope: CoroutineScope,
    val versiApp: String,
    val prefs: KasetPrefs,
) {
    /** Antrean unduhan offline + state reaktif untuk UI. */
    val offline = OfflineDownloadManager(repo, scope)

    var playlists by mutableStateOf<List<AndroidPlaylist>>(emptyList())
        private set
    var recents by mutableStateOf<List<AndroidTrack>>(emptyList())
        private set
    var likedTracks by mutableStateOf<List<AndroidTrack>>(emptyList())
        private set
    var likedIds by mutableStateOf<Set<String>>(emptySet())
        private set

    var query by mutableStateOf("")
    var hasilCari by mutableStateOf<List<AndroidTrack>>(emptyList())
        private set
    var sedangCari by mutableStateOf(false)
        private set
    var galatCari by mutableStateOf<String?>(null)
        private set
    var sudahCari by mutableStateOf(false)
        private set

    // ------------------------------------------ riwayat & saran pencarian A5

    var riwayatCari by mutableStateOf<List<String>>(emptyList())
        private set
    var saranCari by mutableStateOf<List<String>>(emptyList())
        private set
    var saranHome by mutableStateOf<List<AndroidTrack>>(emptyList())
        private set
    var laguTerkait by mutableStateOf<List<AndroidTrack>>(emptyList())
        private set
    var memuatTerkait by mutableStateOf(false)
        private set

    var statusCore by mutableStateOf("menghubungkan kaset-core…")
        private set
    var siap by mutableStateOf(false)
        private set

    // ------------------------------------------------------------- akun A4

    var auth by mutableStateOf<AndroidAuthStatus?>(null)
        private set
    var sibukAuth by mutableStateOf(false)
        private set
    var sibukSync by mutableStateOf(false)
        private set
    var isSyncingYouTubeLiked by mutableStateOf(false)
        private set
    /** Status filter YouTube Liked dari core (mode off/balanced/strict + id playlist). */
    var filterLiked by mutableStateOf<AndroidLikedFilterStatus?>(null)
        private set
    /** Hasil pindai "Bersihkan Non-Musik" menunggu konfirmasi (pratinjau). */
    var pindaianNonMusik by mutableStateOf<AndroidNonMusicScan?>(null)
        private set
    var sibukPindai by mutableStateOf(false)
        private set
    var sibukBersih by mutableStateOf(false)
        private set
    /** Pembersihan terakhir yang masih bisa di-URUNGKAN (snackbar di `KasetApp`). */
    var hasilBersih by mutableStateOf<AndroidNonMusicCleanResult?>(null)
        private set
    /** Naik tiap isi playlist berubah di luar layar detail (bersih/urungkan). */
    var versiDaftar by mutableIntStateOf(0)
        private set

    // ------------------------------------------------------ profil artis v1.3.0

    /** Nama artis pada sheet profil yang sedang terbuka; null = tertutup. */
    var artisDibuka by mutableStateOf<String?>(null)
        private set
    var profilArtis by mutableStateOf<AndroidArtistProfile?>(null)
        private set
    var memuatArtis by mutableStateOf(false)
        private set
    var galatArtis by mutableStateOf<String?>(null)
        private set
    var youtubeLikedStatus by mutableStateOf<String?>(null)
        private set
    var youtubeLikedError by mutableStateOf<String?>(null)
        private set
    /** Pesan sukses singkat (impor/sync/login). */
    var pesanAksi by mutableStateOf<String?>(null)
        private set
    /** Pesan gagal dengan detail asli dari Rust. */
    var galatAksi by mutableStateOf<String?>(null)
        private set

    // ------------------------------------------------------------ parity A7

    var stats by mutableStateOf<AndroidListeningStats?>(null)
        private set
    var statsRentang by mutableStateOf("all")
        private set
    var sibukStats by mutableStateOf(false)
        private set
    var bulanArsip by mutableStateOf<List<String>>(emptyList())
        private set
    var bulanArsipAktif by mutableStateOf<String?>(null)
        private set
    var rekapBulanan by mutableStateOf<MonthlyRecapDto?>(null)
        private set
    var recapRemoteConfig by mutableStateOf<RecapRemoteConfigDto?>(null)
        private set
    var profil by mutableStateOf<AndroidProfileInfo?>(null)
        private set
    var diagnostik by mutableStateOf<AndroidDiagnostics?>(null)
        private set
    var pembaruan by mutableStateOf<AndroidReleaseCheck?>(null)
        private set
    var sibukUpdate by mutableStateOf(false)
        private set
    var galatUpdate by mutableStateOf<String?>(null)
        private set

    private var callbackTerakhir: String? = null

    private var pendingYouTubeLikedSync = false
    private var youtubeLikedReauthAttempted = false

    private var cariJob: Job? = null
    private var artisJob: Job? = null
    private var saranJob: Job? = null
    private var autoSyncJob: Job? = null
    private var syncDengarJob: Job? = null
    private var pesanTimerJob: Job? = null
    private var pendingSync = false

    // ------------------------------------------------------ audio engine v1.3.0

    /** Preferensi audio; `null` sampai termuat dari core. */
    var audio by mutableStateOf<AndroidAudioSettings?>(null)
        private set
    var audioPresets by mutableStateOf<List<AndroidEqPreset>>(emptyList())
        private set
    /** Menjaga urutan tulis: FFI audio membaca-ubah-simpan tanpa lock. */
    private val kunciAudio = Mutex()

    fun muatAudio() {
        scope.launch {
            kunciAudio.withLock {
                if (audioPresets.isEmpty()) audioPresets = repo.audioPresets()
                repo.audioSettings().onSuccess { terapkanAudio(it) }
            }
        }
    }

    private fun terapkanAudio(s: AndroidAudioSettings) {
        audio = s
        KasetAudioBus.terapkan(s)
    }

    private fun ubahAudio(blok: (KasetCoreHandle) -> AndroidAudioSettings, sesudah: () -> Unit = {}) {
        scope.launch {
            kunciAudio.withLock {
                repo.ubahAudio(blok)
                    .onSuccess {
                        terapkanAudio(it)
                        sesudah()
                    }
                    .onFailure { laporGalat(pesanError(it)) }
            }
        }
    }

    fun setNormalisasi(aktif: Boolean) = ubahAudio({ it.audioSetNormalize(aktif) })

    fun setEqAktif(aktif: Boolean) = ubahAudio({ it.audioSetEqEnabled(aktif) })

    fun pilihPreset(kode: String) = ubahAudio({ it.audioSelectPreset(kode) })

    fun resetEq() = ubahAudio({ it.audioResetEq() })

    fun setDeckSfx(aktif: Boolean) =
        ubahAudio({ it.audioSetDeckSfx(aktif) }, sesudah = { DeckSfx.mainkan(DeckSfx.PUTAR) })

    fun setModeTransisi(kode: String) = ubahAudio({ it.audioSetTransitionMode(kode) })

    /** Selama diseret: hanya tampilan; disimpan saat dilepas. */
    fun geserCrossfade(detik: Int) {
        val kini = audio ?: return
        audio = kini.copy(crossfadeSecs = detik.toUInt())
    }

    fun simpanCrossfade(detik: Int) {
        geserCrossfade(detik)
        ubahAudio({ it.audioSetCrossfadeSecs(detik.toUInt()) })
    }

    /** Selama diseret: terapkan ke prosesor tanpa menulis DB. */
    fun geserBand(indeks: Int, db: Float) {
        val kini = audio ?: return
        val band = kini.bands.toMutableList()
        if (indeks !in band.indices || (kini.eqEnabled && band[indeks] == db)) return
        band[indeks] = db
        terapkanAudio(
            kini.copy(eqEnabled = true, preset = "custom", bands = band, effectiveBands = band),
        )
    }

    fun simpanBand(indeks: Int, db: Float) {
        geserBand(indeks, db)
        ubahAudio({ it.audioSetBand(indeks.toUInt(), db) })
    }

    fun muatAwal() {
        scope.launch {
            statusCore = repo.ping()
            muatPustaka()
            riwayatCari = repo.searchHistory()
            auth = repo.authStatus().getOrNull()
            filterLiked = repo.likedFilter()
            siap = true
            muatBahasa()
            muatProfil()
            muatDiagnostik()
            cekPembaruan(silent = true)
            muatSaranHome()
            // Auto-sync sopan: hanya kalau sudah login, dan tidak menghalangi
            // pemutaran offline (berjalan di coroutine terpisah).
            if (auth?.loggedIn == true) sinkron(manual = false)
        }
    }

    fun muatPustaka() {
        scope.launch {
            playlists = repo.playlists()
            recents = repo.recents(24)
            val suka = repo.liked()
            likedTracks = suka
            likedIds = suka.map { it.videoId }.toSet()
        }
    }

    /** Ping + pustaka: dipakai setelah sync/impor & setelah lagu mulai diputar. */
    fun segarkan() {
        scope.launch { statusCore = repo.ping() }
        muatPustaka()
    }

    fun hapusRiwayat() {
        scope.launch {
            repo.clearHistory()
            recents = repo.recents(24)
            pesanAksi = "Riwayat putar dikosongkan"
        }
    }

    fun cari(kata: String) {
        val q = kata.trim()
        query = kata
        cariJob?.cancel()
        if (q.isEmpty()) {
            hasilCari = emptyList()
            sudahCari = false
            galatCari = null
            return
        }
        cariJob = scope.launch {
            sedangCari = true
            galatCari = null
            sudahCari = true
            repo.search(q)
                .onSuccess { hasilCari = it }
                .onFailure { galatCari = repo.pesan(it); hasilCari = emptyList() }
            sedangCari = false
        }
    }

    /** Cari + simpan ke riwayat (tombol CARI, IME, atau tap saran). */
    fun cariDanSimpan(kata: String) {
        cari(kata)
        val q = kata.trim()
        if (q.isEmpty()) return
        scope.launch {
            repo.addSearchHistory(q)
            riwayatCari = repo.searchHistory()
        }
    }

    fun saranCariUntuk(kata: String) {
        val q = kata.trim()
        saranJob?.cancel()
        if (q.length < 2) {
            saranCari = emptyList()
            return
        }
        saranJob = scope.launch {
            // Debounce 250 ms; job dibatalkan saat ketikan berikutnya.
            kotlinx.coroutines.delay(250)
            saranCari = repo.searchSuggestions(q)
        }
    }

    fun hapusRiwayatCari(query: String) {
        scope.launch {
            repo.removeSearchHistory(query)
            riwayatCari = repo.searchHistory()
        }
    }

    fun hapusSemuaRiwayatCari() {
        scope.launch {
            repo.clearSearchHistory()
            riwayatCari = emptyList()
        }
    }

    /** Saran Beranda dari artis yang sering diputar (network, cache sesi). */
    fun muatSaranHome(paksa: Boolean = false) {
        if (!paksa && saranHome.isNotEmpty()) return
        scope.launch { saranHome = repo.homeRecommendations() }
    }

    /** Lagu lain dari artis yang sama; hasil disimpan di `laguTerkait`. */
    fun muatLaguTerkait(videoId: String) {
        memuatTerkait = true
        laguTerkait = emptyList()
        scope.launch {
            laguTerkait = repo.relatedTracks(videoId).getOrElse { emptyList() }
            memuatTerkait = false
        }
    }

    fun bersihkanTerkait() {
        laguTerkait = emptyList()
        memuatTerkait = false
    }

    fun bersihkanAntrean() {
        playback.clearQueue()
    }

    /** Kosongkan hanya Antrean Spesial; lagu aktif & antrean biasa tetap. */
    fun bersihkanAntreanSpesial() {
        playback.clearPriorityQueue()
    }

    fun putar(daftar: List<AndroidTrack>, mulai: Int) {
        playback.playQueue(daftar, mulai.coerceIn(0, (daftar.size - 1).coerceAtLeast(0)))
    }

    fun putarSekarang(track: AndroidTrack) {
        putar(listOf(track), 0)
    }

    fun tambahKeAntrean(track: AndroidTrack) {
        playback.addToQueue(track, playNow = false)
    }

    /** Sisipkan tepat setelah lagu aktif (parity "Play Next" desktop). */
    fun putarBerikutnya(track: AndroidTrack) {
        playback.playNext(track)
    }

    /** Dipanggil saat lagu mulai diputar: riwayat & statistik ikut menyegarkan. */
    fun catatPutarBaru() {
        muatPustaka()
        if (stats != null) {
            scope.launch { stats = repo.listeningStats(statsRentang) }
        }
    }

    fun toggleSuka(track: AndroidTrack) {
        val sebelum = track.videoId in likedIds
        // Optimis: ikon hati dan menu Suka/Hapus dari suka langsung sinkron.
        likedIds = if (sebelum) likedIds - track.videoId else likedIds + track.videoId
        scope.launch {
            val baru = repo.toggleLike(track)
            if (baru == null) {
                // Gagal simpan: kembalikan keadaan semula.
                likedIds = if (sebelum) likedIds + track.videoId else likedIds - track.videoId
                return@launch
            }
            if (baru) repo.recordSeasonalInteraction()
            val suka = repo.liked()
            likedTracks = suka
            likedIds = suka.map { it.videoId }.toSet()
            jadwalkanAutoSync()
        }
    }

    fun buatPlaylist(nama: String, selesai: (Result<AndroidPlaylist>) -> Unit = {}) {
        scope.launch {
            val hasil = repo.createPlaylist(nama)
            hasil.onSuccess { playlists = repo.playlists() }
            if (hasil.isSuccess) jadwalkanAutoSync()
            selesai(hasil)
        }
    }

    fun gantiNamaPlaylist(id: String, nama: String, selesai: (Result<AndroidPlaylist>) -> Unit = {}) {
        scope.launch {
            val hasil = repo.renamePlaylist(id, nama)
            hasil.onSuccess { playlists = repo.playlists() }
            if (hasil.isSuccess) jadwalkanAutoSync()
            selesai(hasil)
        }
    }

    fun hapusPlaylist(id: String) {
        scope.launch {
            repo.deletePlaylist(id)
            playlists = repo.playlists()
            jadwalkanAutoSync()
        }
    }

    fun tambahLaguKePlaylist(id: String, track: AndroidTrack) {
        scope.launch {
            repo.addToPlaylist(id, track)
            repo.recordSeasonalInteraction()
            playlists = repo.playlists()
            jadwalkanAutoSync()
        }
    }

    fun hapusLaguDariPlaylist(id: String, videoId: String) {
        scope.launch {
            repo.removeFromPlaylist(id, videoId)
            playlists = repo.playlists()
            jadwalkanAutoSync()
        }
    }

    suspend fun isiPlaylist(id: String): List<AndroidTrack> = repo.playlistTracks(id)

    suspend fun lirik(track: AndroidTrack) = repo.lyrics(track)

    // ------------------------------------------------------------- akun A6

    fun kirimOtp(email: String, selesai: (Result<Unit>) -> Unit) {
        if (sibukAuth) return
        scope.launch {
            sibukAuth = true
            galatAksi = null
            val hasil = repo.sendEmailOtp(email)
            hasil.onFailure { galatAksi = pesanError(it) }
            sibukAuth = false
            selesai(hasil)
        }
    }

    fun verifikasiOtp(email: String, kode: String, selesai: (Result<AndroidAuthStatus>) -> Unit) {
        if (sibukAuth) return
        scope.launch {
            sibukAuth = true
            galatAksi = null
            val hasil = repo.verifyEmailOtp(email, kode)
            hasil.onSuccess { status ->
                auth = status
                pesanAksi = "Masuk sebagai ${status.email ?: status.name ?: "akun Kaset"}"
                muatPustaka()
                sinkron(manual = false)
            }.onFailure { galatAksi = pesanError(it) }
            sibukAuth = false
            selesai(hasil)
        }
    }

    // ------------------------------------------- bio & cover playlist A6

    fun simpanDetailPlaylist(
        id: String,
        nama: String,
        deskripsi: String,
        selesai: (Result<AndroidPlaylist>) -> Unit = {},
    ) {
        scope.launch {
            val hasil = repo.updatePlaylistDetails(id, nama, deskripsi)
            hasil.onSuccess { playlists = repo.playlists() }
            if (hasil.isSuccess) jadwalkanAutoSync()
            selesai(hasil)
        }
    }

    fun gantiModeCover(id: String, mode: String, selesai: (Result<AndroidPlaylist>) -> Unit = {}) {
        scope.launch {
            val hasil = repo.setPlaylistCoverMode(id, mode)
            hasil.onSuccess {
                ImageCacheRev.cover++
                playlists = repo.playlists()
                pesanAksi = if (mode == "custom") "Cover playlist berhasil diperbarui" else "Cover playlist diperbarui"
            }
            if (hasil.isSuccess) jadwalkanAutoSync()
            selesai(hasil)
        }
    }

    fun gantiCoverKustom(
        id: String,
        bytes: ByteArray,
        ext: String,
        selesai: (Result<String>) -> Unit = {},
    ) {
        scope.launch {
            val hasil = repo.setPlaylistCustomCover(id, bytes, ext)
            if (hasil.isSuccess) {
                ImageCacheRev.cover++
                playlists = repo.playlists()
                pesanAksi = "Cover playlist berhasil diperbarui"
                jadwalkanAutoSync()
            } else {
                galatAksi = pesanError(hasil.exceptionOrNull()!!)
            }
            selesai(hasil)
        }
    }

    // -------------------------------------------------------------- mix A6

    suspend fun bangunMix(ids: List<String>, favorit: Boolean, mode: String, batas: Int) =
        repo.buildMix(ids, favorit, mode, batas)

    suspend fun simpanMix(nama: String, ids: List<String>): Result<AndroidPlaylist> {
        val hasil = repo.saveMix(nama, ids)
        if (hasil.isSuccess) {
            playlists = repo.playlists()
            jadwalkanAutoSync()
        }
        return hasil
    }

    // ------------------------------------------------------------ impor A6

    suspend fun imporYoutube(url: String, nama: String?) = repo.importYoutube(url, nama)

    suspend fun parseImpor(teks: String) = repo.importParse(teks)

    suspend fun cocokkanImpor(c: AndroidImportCandidate) = repo.importMatch(c)

    suspend fun simpanImpor(nama: String, tracks: List<AndroidTrack>): Result<AndroidPlaylist> {
        val hasil = repo.importCommit(nama, tracks)
        if (hasil.isSuccess) {
            playlists = repo.playlists()
            jadwalkanAutoSync()
        }
        return hasil
    }

    suspend fun csvGagal(rows: List<AndroidImportMatchRow>) = repo.failedCsv(rows)

    // ------------------------------------------------------------ backup A6

    suspend fun eksporJson() = repo.exportLibraryJson()

    suspend fun imporJson(teks: String): Result<AndroidBackupImportResult> {
        val hasil = repo.importLibraryJson(teks)
        if (hasil.isSuccess) {
            muatPustaka()
            jadwalkanAutoSync()
        }
        return hasil
    }


    // ------------------------------------------------------------ parity A7

    fun muatBahasa() {
        scope.launch {
            val aktif = repo.language()
            I18n.terapkan(aktif, repo.i18nStrings(aktif))
        }
    }

    fun gantiBahasa(kode: String) {
        scope.launch {
            val aktif = repo.setLanguage(kode)
            I18n.terapkan(aktif, repo.i18nStrings(aktif))
        }
    }

    fun muatProfil() {
        scope.launch { profil = repo.profileInfo() }
    }

    fun gantiNamaProfil(nama: String, selesai: (Result<Unit>) -> Unit = {}) {
        scope.launch {
            val r = repo.updateProfileName(nama)
            if (r.isSuccess) {
                muatProfil()
                jadwalkanSync()
            } else {
                galatAksi = pesanError(r.exceptionOrNull()!!)
            }
            selesai(r)
        }
    }

    fun gantiAvatar(bytes: ByteArray, ext: String) {
        scope.launch {
            repo.setProfileAvatar(bytes, ext)
                .onSuccess {
                    ImageCacheRev.avatar++
                    muatProfil()
                    pesanAksi = "Foto profil berhasil diperbarui"
                    jadwalkanSync()
                }
                .onFailure { galatAksi = pesanError(it) }
        }
    }

    fun hapusAvatar() {
        scope.launch {
            repo.clearProfileAvatar()
                .onSuccess {
                    ImageCacheRev.avatar++
                    muatProfil()
                    pesanAksi = "Foto profil dihapus"
                    jadwalkanSync()
                }
                .onFailure { galatAksi = pesanError(it) }
        }
    }

    fun muatStatistik(range: String = statsRentang) {
        statsRentang = range
        sibukStats = true
        scope.launch {
            stats = repo.listeningStats(range)
            recapRemoteConfig = repo.recapRemoteConfig()
            bulanArsip = repo.daftarBulanArsip()
            val pilihanMasihAda = bulanArsipAktif != null && bulanArsip.contains(bulanArsipAktif)
            if (!pilihanMasihAda) {
                val featured = recapRemoteConfig?.featuredMonth?.takeIf { bulanArsip.contains(it) }
                bulanArsipAktif = featured ?: bulanArsip.firstOrNull()
            }
            val aktif = bulanArsipAktif
            rekapBulanan = if (aktif != null) {
                parsePeriodeBulan(aktif)?.let { (y, m) -> repo.rekapBulanan(y, m.toUInt()) }
            } else {
                null
            }
            sibukStats = false
        }
    }

    fun pilihBulanArsip(periode: String) {
        bulanArsipAktif = periode
        scope.launch {
            rekapBulanan = parsePeriodeBulan(periode)?.let { (y, m) ->
                repo.rekapBulanan(y, m.toUInt())
            }
        }
    }

    fun putarTopArsip() {
        val top = rekapBulanan?.topLagu.orEmpty()
        if (top.isEmpty()) {
            laporGalat("Belum ada top lagu di bulan ini")
            return
        }
        val daftar = top.map { l ->
            AndroidTrack(
                videoId = l.videoId,
                title = l.title,
                artist = l.artist,
                album = null,
                durationMs = null,
                coverKey = "yt:${l.videoId}",
                coverUrl = "https://i.ytimg.com/vi/${l.videoId}/hqdefault.jpg",
            )
        }
        putar(daftar, 0)
    }

    fun simpanPlaylistArsip(nama: String) {
        val top = rekapBulanan?.topLagu.orEmpty()
        if (top.isEmpty()) {
            laporGalat("Belum ada top lagu untuk disimpan")
            return
        }
        scope.launch {
            repo.createPlaylist(nama)
                .onSuccess { pl ->
                    var masuk = 0
                    for (l in top) {
                        val trk = AndroidTrack(
                            videoId = l.videoId,
                            title = l.title,
                            artist = l.artist,
                            album = null,
                            durationMs = null,
                            coverKey = "yt:${l.videoId}",
                            coverUrl = "https://i.ytimg.com/vi/${l.videoId}/hqdefault.jpg",
                        )
                        if (repo.addToPlaylist(pl.id, trk).isSuccess) masuk++
                    }
                    playlists = repo.playlists()
                    jadwalkanAutoSync()
                    laporPesan("Playlist \"$nama\" disimpan ($masuk lagu)")
                }
                .onFailure { laporGalat(pesanError(it)) }
        }
    }

    private fun parsePeriodeBulan(periode: String): Pair<Int, Int>? {
        val parts = periode.split("-")
        if (parts.size != 2) return null
        val y = parts[0].toIntOrNull() ?: return null
        val m = parts[1].toIntOrNull() ?: return null
        return if (m in 1..12) y to m else null
    }

    fun eksporStatistik(selesai: (Result<String>) -> Unit) {
        scope.launch { selesai(repo.exportStatsJson()) }
    }

    /** Render gambar ringkasan statistik untuk rentang aktif (PNG 1080 px). */
    fun eksporStatistikPng(selesai: (Result<AndroidStatsPng>) -> Unit) {
        val lang = I18n.code
        scope.launch { selesai(repo.exportStatsPng(statsRentang, lang)) }
    }

    /** Pesan snackbar simpan Galeri, disusun di `kaset-core` sesuai bahasa DB. */
    suspend fun pesanStatistikTersimpan(nama: String): String =
        repo.formatPesanStatsTersimpan(nama)

    /** Pesan galat simpan Galeri, disusun di `kaset-core` sesuai bahasa DB. */
    suspend fun pesanStatistikGagalSimpan(alasan: String): String =
        repo.formatPesanStatsGagalSimpan(alasan)

    fun imporStatistik(json: String, selesai: (Result<UInt>) -> Unit = {}) {
        scope.launch {
            val r = repo.importStatsJson(json)
            if (r.isSuccess) muatStatistik() else galatAksi = pesanError(r.exceptionOrNull()!!)
            selesai(r)
        }
    }

    fun resetStatistik() {
        scope.launch {
            repo.resetListeningStats()
                .onSuccess { muatStatistik() }
                .onFailure { galatAksi = pesanError(it) }
        }
    }

    fun cekPembaruan(silent: Boolean = false) {
        if (sibukUpdate) return
        sibukUpdate = true
        galatUpdate = null
        scope.launch {
            repo.checkUpdate(versiApp)
                .onSuccess { info ->
                    val newer = info.available && isNewerSemver(info.latestVersion, versiApp)
                    pembaruan = if (newer) info else null
                }
                .onFailure { if (!silent) galatUpdate = pesanError(it) }
            sibukUpdate = false
        }
    }

    fun muatDiagnostik() {
        scope.launch { diagnostik = repo.diagnostics() }
    }

    fun pesanError(t: Throwable): String = repo.pesan(t)

    // ------------------------------------------------------------- akun A4

    fun muatAuth() {
        scope.launch { auth = repo.authStatus().getOrNull() }
    }

    fun mulaiLogin(redirectUri: String, buka: (String) -> Unit) {
        if (sibukAuth) return
        scope.launch {
            sibukAuth = true
            galatAksi = null
            pesanAksi = null
            repo.oauthUrl(redirectUri)
                .onSuccess(buka)
                .onFailure { galatAksi = pesanError(it) }
            sibukAuth = false
        }
    }

    /** Dipanggil dari `AuthCallbackBus`; URL yang sama tidak diproses dua kali. */
    fun prosesCallback(url: String) {
        if (url == callbackTerakhir) return
        callbackTerakhir = url
        val lanjutSyncYt = pendingYouTubeLikedSync
        pendingYouTubeLikedSync = false
        scope.launch {
            sibukAuth = true
            if (lanjutSyncYt) {
                isSyncingYouTubeLiked = true
                youtubeLikedError = null
                youtubeLikedStatus = "Menyelesaikan izin Google…"
            }
            galatAksi = null
            val prevUid = auth?.userId
            repo.handleOauthCallback(url)
                .onSuccess { status ->
                    if (prevUid != null && prevUid != status.userId) {
                        repo.clearSeasonalAccountPrefs()
                    }
                    auth = status
                    profil = repo.profileInfo()
                    ImageCacheRev.avatar++
                    pesanAksi = "Masuk sebagai ${status.email ?: status.name ?: "akun Google"}"
                    muatPustaka()
                    if (lanjutSyncYt) {
                        youtubeLikedReauthAttempted = true
                        if (repo.hasValidYoutubeToken()) {
                            jalankanSyncYoutubeLikedInternal("kaset://auth/callback") { }
                        } else {
                            isSyncingYouTubeLiked = false
                            youtubeLikedStatus = null
                            val msg = "Google tidak mengembalikan token YouTube. Pastikan izin YouTube dicentang."
                            youtubeLikedError = msg
                            galatAksi = msg
                        }
                    } else {
                        sinkron(manual = false)
                    }
                }
                .onFailure { err ->
                    val msg = pesanError(err)
                    galatAksi = msg
                    if (lanjutSyncYt) {
                        isSyncingYouTubeLiked = false
                        youtubeLikedStatus = null
                        youtubeLikedError = msg
                    }
                }
            sibukAuth = false
        }
    }

    /** Simpan mode filter YouTube Liked: `off` | `balanced` | `strict`. */
    fun aturModeFilterLiked(mode: String) {
        if (isSyncingYouTubeLiked || sibukBersih) return
        scope.launch {
            repo.setLikedFilter(mode)
                .onSuccess {
                    filterLiked = it
                    laporPesan(
                        "Filter YouTube Liked: ${it.label}. " + deskripsiModeFilter(it.mode),
                    )
                }
                .onFailure { galatAksi = pesanError(it) }
        }
    }

    /**
     * "Bersihkan Non-Musik", langkah 1: pindai ulang playlist YouTube Liked yang
     * SUDAH tersimpan (offline, tidak mengubah apa pun). Bila ada yang tertangkap,
     * hasilnya jadi pratinjau di `pindaianNonMusik` untuk dikonfirmasi pengguna.
     */
    fun pindaiNonMusik() {
        if (sibukPindai || sibukBersih || isSyncingYouTubeLiked) return
        scope.launch {
            sibukPindai = true
            repo.scanNonMusic("")
                .onSuccess { s ->
                    if (s.candidates.isEmpty()) {
                        laporPesan(
                            "Tidak ada entri non-musik di YouTube Liked " +
                                "(${s.total} entri dipindai, filter ${s.modeLabel}).",
                        )
                    } else {
                        pindaianNonMusik = s
                    }
                }
                .onFailure { galatAksi = pesanError(it) }
            sibukPindai = false
        }
    }

    fun batalBersihNonMusik() {
        pindaianNonMusik = null
    }

    /**
     * Langkah 2: hapus (soft-delete, hanya dari playlist ini) entri yang tadi
     * dipratinjau. Mode yang dipakai = mode pindai, jadi isinya sama dengan yang
     * dilihat pengguna. Hasilnya ditawarkan untuk di-URUNGKAN lewat snackbar.
     */
    fun konfirmasiBersihNonMusik() {
        val s = pindaianNonMusik ?: return
        pindaianNonMusik = null
        if (sibukBersih) return
        scope.launch {
            sibukBersih = true
            repo.cleanNonMusic(s.mode)
                .onSuccess { h ->
                    muatPustaka()
                    versiDaftar++
                    if (h.removed.isNotEmpty()) {
                        hasilBersih = h
                        jadwalkanAutoSync()
                    }
                    h.error?.let { galatAksi = it }
                    if (h.removed.isEmpty() && h.error == null) {
                        laporPesan("Tidak ada entri yang dihapus.")
                    }
                }
                .onFailure { galatAksi = pesanError(it) }
            sibukBersih = false
        }
    }

    /** URUNGKAN pembersihan terakhir: entri kembali ke posisi aslinya. */
    fun urungkanBersihNonMusik() {
        val h = hasilBersih ?: return
        hasilBersih = null
        scope.launch {
            repo.restoreNonMusic(h.playlistId, h.removed)
                .onSuccess { n ->
                    muatPustaka()
                    versiDaftar++
                    jadwalkanAutoSync()
                    laporPesan("$n entri dipulihkan ke YouTube Liked")
                }
                .onFailure { galatAksi = pesanError(it) }
        }
    }

    /** Snackbar URUNGKAN sudah hilang tanpa dipakai: lepaskan snapshot-nya. */
    fun lupakanBersihNonMusik() {
        hasilBersih = null
    }

    // ------------------------------------------------------------- profil artis

    /**
     * Buka sheet profil artis. Dua tahap: data lokal (instan) lalu data online
     * (maks ±12 dtk di core). Hasil basi (artis lain sudah dibuka) dibuang.
     */
    fun bukaArtis(nama: String) {
        val bersih = nama.trim()
        if (bersih.isEmpty() || bersih == "—") {
            laporPesan(I18n.p("Nama artis tidak diketahui", "Artist name unknown"))
            return
        }
        artisJob?.cancel()
        artisDibuka = bersih
        profilArtis = null
        galatArtis = null
        memuatArtis = true
        artisJob = scope.launch {
            repo.artistProfileLocal(bersih).onSuccess {
                if (artisDibuka == bersih) profilArtis = it
            }
            repo.artistProfile(bersih)
                .onSuccess { if (artisDibuka == bersih) profilArtis = it }
                .onFailure {
                    // Data lokal (bila ada) tetap tampil; galat hanya jadi catatan.
                    if (artisDibuka == bersih) galatArtis = pesanError(it)
                }
            if (artisDibuka == bersih) memuatArtis = false
        }
    }

    fun muatUlangArtis() {
        artisDibuka?.let { bukaArtis(it) }
    }

    fun tutupArtis() {
        artisJob?.cancel()
        artisJob = null
        artisDibuka = null
        profilArtis = null
        galatArtis = null
        memuatArtis = false
    }

    fun mulaiSyncYoutubeLiked(
        redirectUri: String = "kaset://auth/callback",
        bukaBrowser: (String) -> Unit,
    ) {
        if (isSyncingYouTubeLiked || sibukAuth) return
        scope.launch {
            isSyncingYouTubeLiked = true
            youtubeLikedReauthAttempted = false
            youtubeLikedError = null
            youtubeLikedStatus = null

            if (repo.hasValidYoutubeToken()) {
                jalankanSyncYoutubeLikedInternal(redirectUri, bukaBrowser)
            } else {
                luncurkanOauthYoutubeLiked(redirectUri, bukaBrowser)
            }
        }
    }

    private suspend fun luncurkanOauthYoutubeLiked(
        redirectUri: String,
        bukaBrowser: (String) -> Unit,
    ) {
        pendingYouTubeLikedSync = true
        repo.oauthUrlYoutubeLiked(redirectUri)
            .onSuccess { url ->
                youtubeLikedStatus = "Menunggu izin Google YouTube di browser…"
                isSyncingYouTubeLiked = false
                bukaBrowser(url)
            }
            .onFailure { err ->
                pendingYouTubeLikedSync = false
                isSyncingYouTubeLiked = false
                youtubeLikedStatus = null
                val msg = pesanError(err)
                youtubeLikedError = msg
                galatAksi = msg
            }
    }

    private suspend fun jalankanSyncYoutubeLikedInternal(
        redirectUri: String,
        bukaBrowser: (String) -> Unit,
    ) {
        youtubeLikedStatus = "Menarik daftar YouTube Liked…"
        val modeSync = filterLiked?.mode.orEmpty()
        repo.syncYoutubeLiked(modeSync)
            .onSuccess { r ->
                isSyncingYouTubeLiked = false
                youtubeLikedError = null
                playlists = repo.playlists()
                filterLiked = repo.likedFilter() ?: filterLiked
                versiDaftar++
                val ringkas = "+${r.added} lagu baru (${r.alreadyPresent} sudah ada, " +
                    "${r.skippedFiltered} dilewati · filter ${filterLiked?.label ?: "—"})"
                youtubeLikedStatus = ringkas
                laporPesan("YouTube Liked: $ringkas")
                if (auth?.loggedIn == true) sinkron(manual = false)
            }
            .onFailure { err ->
                if (repo.isNeedsReauth(err) && !youtubeLikedReauthAttempted) {
                    youtubeLikedReauthAttempted = true
                    luncurkanOauthYoutubeLiked(redirectUri, bukaBrowser)
                } else {
                    isSyncingYouTubeLiked = false
                    youtubeLikedStatus = null
                    val msg = pesanError(err)
                    youtubeLikedError = msg
                    galatAksi = msg
                }
            }
    }

    fun sinkron(manual: Boolean = true) {
        if (auth?.loggedIn != true) {
            if (manual) galatAksi = "Masuk dengan Google dulu untuk menyinkronkan"
            return
        }
        if (sibukSync) {
            // Jangan menumpuk request: tandai saja, dijalankan sekali setelah
            // sync aktif selesai (parity guard D1).
            pendingSync = true
            return
        }
        scope.launch {
            sibukSync = true
            if (manual) {
                galatAksi = null
                pesanAksi = null
            }
            repo.syncNow()
                .onSuccess { r ->
                    auth = repo.authStatus().getOrNull()
                    segarkan()
                    // Statistik ikut segar: event dengar dari Desktop langsung
                    // muncul tanpa user membuka ulang layar.
                    if (stats != null) stats = repo.listeningStats(statsRentang)
                    if (manual) {
                        val tarik = r.playlistsPulled + r.tracksPulled +
                            r.favoritesPulled + r.historyPulled + r.listenPulled
                        val kirim = r.playlistsPushed + r.tracksPushed +
                            r.favoritesPushed + r.historyPushed + r.listenPushed
                        val peringatan = r.warnings.firstOrNull()?.let { w -> " · $w" } ?: ""
                        pesanAksi = "Tarik $tarik • Kirim $kirim$peringatan"
                    }
                }
                .onFailure { if (manual) galatAksi = pesanError(it) }
            sibukSync = false
            if (pendingSync) {
                pendingSync = false
                sinkron(manual = false)
            }
        }
    }

    /**
     * Sesi dengar tercatat → sync senyap ~20 dtk sekali. Timer TIDAK direset
     * tiap flush 5 dtk (kalau direset, sync tak pernah jalan selama lagu
     * diputar); job hanya dijadwalkan bila belum ada yang aktif.
     * Gagal (offline) tidak menampilkan apa pun ke UI.
     */
    fun syncSetelahDengar() {
        if (auth?.loggedIn != true) return
        if (syncDengarJob?.isActive == true) return
        syncDengarJob = scope.launch {
            kotlinx.coroutines.delay(20_000)
            sinkron(manual = false)
        }
    }

    private var lastResumeSyncMs: Long = 0L

    /**
     * Auto-pull saat aplikasi kembali ke foreground (`ON_RESUME`) dengan
     * cooldown minimal 60 detik agar tidak membanjiri server.
     */
    fun sinkronSaatResume() {
        if (auth?.loggedIn != true) return
        val now = System.currentTimeMillis()
        if (now - lastResumeSyncMs < 60_000L) return
        lastResumeSyncMs = now
        sinkron(manual = false)
    }

    /**
     * Mutasi lokal → auto-sync tertunda 4 dtk. Timer direset setiap mutasi
     * baru; tidak ada request kalau sesi belum login.
     */
    fun jadwalkanSync() = jadwalkanAutoSync()

    private fun jadwalkanAutoSync() {
        if (auth?.loggedIn != true) return
        autoSyncJob?.cancel()
        autoSyncJob = scope.launch {
            kotlinx.coroutines.delay(4000)
            sinkron(manual = false)
        }
    }

    fun keluarAkun() {
        scope.launch {
            repo.signOut()
            auth = repo.authStatus().getOrNull()
            profil = repo.profileInfo()
            ImageCacheRev.avatar++
            pendingYouTubeLikedSync = false
            isSyncingYouTubeLiked = false
            youtubeLikedStatus = null
            youtubeLikedError = null
            pesanAksi = "Keluar dari akun Google"
        }
    }

    // --------------------------------------------------------------- impor A4

    fun imporCsv(nama: String, isi: String, selesai: (AndroidImportResult) -> Unit = {}) {
        scope.launch {
            galatAksi = null
            pesanAksi = null
            repo.importCsv(nama, isi)
                .onSuccess { r ->
                    playlists = repo.playlists()
                    val lewat = if (r.skipped > 0u) " (${r.skipped} dilewati)" else ""
                    pesanAksi = "Impor ${r.matched}/${r.total} lagu → ${r.playlistName}$lewat"
                    jadwalkanAutoSync()
                    selesai(r)
                }
                .onFailure { galatAksi = pesanError(it) }
        }
    }

    suspend fun imporLirik(videoId: String, lrc: String): Result<AndroidLyrics> =
        repo.importLyrics(videoId, lrc)

    suspend fun offsetLirik(videoId: String, offsetMs: Long): Result<AndroidLyrics> =
        repo.setLyricsOffset(videoId, offsetMs)

    suspend fun hapusLirik(videoId: String): Result<Unit> = repo.deleteLyrics(videoId)

    suspend fun cariLrclib(query: String): Result<List<AndroidLrclibCandidate>> =
        repo.searchLrclib(query)

    suspend fun pakaiLrclib(
        videoId: String,
        synced: String?,
        plain: String?,
    ): Result<AndroidLyrics> = repo.applyLrclib(videoId, synced, plain)

    suspend fun terjemahLirik(videoId: String, bahasa: String): Result<List<String>> =
        repo.translateLyrics(videoId, bahasa)

    fun laporPesan(pesan: String) {
        pesanAksi = pesan
        pesanTimerJob?.cancel()
        pesanTimerJob = scope.launch {
            kotlinx.coroutines.delay(4500)
            if (pesanAksi == pesan) pesanAksi = null
        }
    }

    fun laporGalat(pesan: String) {
        galatAksi = pesan
    }

    fun bersihkanPesanAksi() {
        pesanTimerJob?.cancel()
        pesanAksi = null
    }

    fun bersihkanGalatAksi() {
        galatAksi = null
    }
}

/**
 * Bandingkan semver numerik ketat (`latest > current`), menormalisasi awalan `v`/`V`.
 * Pre-release dianggap lebih rendah daripada rilis stabil dengan nomor sama.
 */
fun isNewerSemver(latest: String, current: String): Boolean {
    fun parse(v: String): Pair<IntArray, Boolean> {
        val clean = v.trim().trimStart('v', 'V')
        val isPre = clean.contains('-')
        val core = clean.substringBefore('-')
        val nums = IntArray(3)
        core.split('.').take(3).forEachIndexed { idx, part ->
            nums[idx] = part.toIntOrNull() ?: 0
        }
        return nums to isPre
    }
    val (l, lPre) = parse(latest)
    val (c, cPre) = parse(current)
    for (i in 0..2) {
        if (l[i] != c[i]) return l[i] > c[i]
    }
    return !lPre && cPre
}

/**
 * Bersihkan sintaks Markdown (`###`, `**`, `-`, dsb.) dan lewati judul generik
 * seperti `Unduhan & Instalasi` untuk ringkasan banner update.
 */
fun cleanReleaseNotes(raw: String): String {
    val lines = mutableListOf<String>()
    for (line in raw.lineSequence()) {
        var s = line.trim()
        if (s.isEmpty()) continue
        if (s.length >= 3 && s.all { it == '-' || it == '*' || it == '_' || it == '=' || it == ' ' }) continue
        while (s.startsWith("#") || s.startsWith(">") || s.startsWith("- ") || s.startsWith("* ") || s.startsWith("• ")) {
            s = when {
                s.startsWith("#") -> s.removePrefix("#").trimStart()
                s.startsWith(">") -> s.removePrefix(">").trimStart()
                s.startsWith("- ") -> s.removePrefix("- ").trimStart()
                s.startsWith("* ") -> s.removePrefix("* ").trimStart()
                else -> s.removePrefix("• ").trimStart()
            }
        }
        val cleaned = s.replace("**", "").replace("__", "").replace("`", "").trim()
        if (cleaned.isEmpty()) continue
        val lower = cleaned.lowercase()
        val generic = lower == "unduhan & instalasi" ||
            lower == "unduhan dan instalasi" ||
            lower == "download & installation" ||
            lower == "downloads" ||
            lower == "instalasi" ||
            lower == "installation" ||
            lower == "verifikasi checksum" ||
            lower == "checksum" ||
            lower == "catatan rilis" ||
            lower == "release notes" ||
            lower == "what's changed" ||
            lower.startsWith("full changelog:")
        if (generic) continue
        lines.add(cleaned)
        if (lines.size >= 3) break
    }
    return lines.joinToString(" · ")
}
