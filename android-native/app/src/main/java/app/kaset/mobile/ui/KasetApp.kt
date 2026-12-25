package app.kaset.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import app.kaset.mobile.audio.DeckSfx
import app.kaset.mobile.audio.PlaybackController
import app.kaset.mobile.audio.PlaybackStateHolder
import app.kaset.mobile.audio.PlaybackUiState
import app.kaset.mobile.data.AuthCallbackBus
import app.kaset.mobile.data.KasetPrefs
import app.kaset.mobile.data.KasetRepository
import app.kaset.mobile.kasetcore.AndroidAudioSettings
import app.kaset.mobile.kasetcore.AndroidPlaylist
import app.kaset.mobile.kasetcore.AndroidTrack
import app.kaset.mobile.kasetcore.umpanBalikMenu
import app.kaset.mobile.ui.player.LyricsPanel
import app.kaset.mobile.ui.player.QueueSheet
import app.kaset.mobile.ui.player.RelatedSheet
import app.kaset.mobile.ui.player.WalkmanSheet
import app.kaset.mobile.ui.screens.HomeScreen
import app.kaset.mobile.ui.screens.LibraryScreen
import app.kaset.mobile.ui.screens.PlaylistDetailScreen
import app.kaset.mobile.ui.screens.SearchScreen
import app.kaset.mobile.ui.screens.SettingsScreen
import app.kaset.mobile.ui.screens.StatsScreen
import app.kaset.mobile.ui.theme.KasetBg
import kotlinx.coroutines.launch

@Composable
fun KasetApp() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val playback = remember { PlaybackController(context) }
    DisposableEffect(Unit) { onDispose { playback.release() } }

    val versi = remember {
        app.kaset.mobile.BuildConfig.VERSION_NAME
            .takeIf { it.isNotBlank() }
            ?: runCatching {
                context.packageManager.getPackageInfo(context.packageName, 0).versionName
            }.getOrNull()?.takeIf { it.isNotBlank() }
            ?: "0.1.0"
    }
    val prefs = remember { KasetPrefs(context) }
    remember {
        Tampilan.grid = prefs.gridEnabled
        Tampilan.aksen = prefs.accentEnabled
        Tampilan.animasi = prefs.animationsEnabled
        Tampilan.sudutCover = prefs.coverCorners
        Tampilan.darkTheme = prefs.darkTheme
        true
    }
    val model = remember { KasetAppModel(KasetRepository(context), playback, scope, versi, prefs) }
    LaunchedEffect(Unit) {
        model.muatAwal()
        model.muatAudio()
        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
            AndroidTrustedClock.syncFromServer(context)
        }
        val ev = resolveLocalSeasonalEventUi(context = context)
        syncSeasonalLauncherIcon(context, ev?.kind)
    }

    // Auto-pull saat aplikasi kembali ke foreground (cooldown 60 dtk).
    val lifecycleOwner = androidx.lifecycle.compose.LocalLifecycleOwner.current
    androidx.compose.runtime.DisposableEffect(lifecycleOwner) {
        val observer = androidx.lifecycle.LifecycleEventObserver { _, event ->
            if (event == androidx.lifecycle.Lifecycle.Event.ON_RESUME) {
                model.sinkronSaatResume()
            }
            if (event == androidx.lifecycle.Lifecycle.Event.ON_PAUSE ||
                event == androidx.lifecycle.Lifecycle.Event.ON_STOP
            ) {
                playback.simpanPosisi()
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    // Deep link `kaset://auth/callback` dari MainActivity (singleTask).
    LaunchedEffect(Unit) {
        AuthCallbackBus.callback.collect { url -> model.prosesCallback(url) }
    }

    val state by PlaybackStateHolder.state.collectAsState()

    // Potongan waktu dengar baru tertulis service → sync senyap ter-debounce.
    val listenTick by PlaybackStateHolder.listenTick.collectAsState()
    LaunchedEffect(listenTick) {
        if (listenTick > 0) model.syncSetelahDengar()
    }

    // Riwayat + kartu Beranda/Pustaka ikut segar tiap lagu mulai diputar.
    // `record_play` ditulis service di latar; jeda kecil menunggu commit DB.
    LaunchedEffect(state.videoId) {
        if (state.videoId != null) {
            kotlinx.coroutines.delay(700)
            model.catatPutarBaru()
        }
    }

    // URUNGKAN untuk hapus/kosongkan antrean (POLISH-UIUX B4). Snapshot-nya
    // dipegang KasetMediaService; UI hanya menawarkan & mengirim perintah.
    val snackbar = remember { SnackbarHostState() }
    fun tawarkanUrungkan(pesan: String) {
        snackbar.currentSnackbarData?.dismiss()
        scope.launch {
            val hasil = snackbar.showSnackbar(
                message = pesan,
                actionLabel = I18n.p("URUNGKAN", "UNDO"),
                duration = SnackbarDuration.Long,
            )
            if (hasil == SnackbarResult.ActionPerformed) playback.urungkanAntrean()
        }
    }

    // Umpan balik singkat aksi menu Walkman (Fitur 4). Teks berasal dari
    // kaset-core lewat `umpanBalikMenu` supaya ID/EN tetap satu sumber.
    fun beriUmpan(pesan: String) {
        if (pesan.isBlank()) return
        scope.launch {
            snackbar.currentSnackbarData?.dismiss()
            snackbar.showSnackbar(message = pesan, duration = SnackbarDuration.Short)
        }
    }
    fun umpanMenu(aksi: String, pelengkap: String? = null): String {
        val dasar = umpanBalikMenu(I18n.code, aksi)
        return when {
            dasar.isBlank() -> ""
            pelengkap.isNullOrBlank() -> dasar
            else -> "$dasar: $pelengkap"
        }
    }

    var tab by remember { mutableStateOf("HOME") }
    var walkman by remember { mutableStateOf(false) }
    var antrean by remember { mutableStateOf(false) }
    var lirik by remember { mutableStateOf(false) }
    var detail by remember { mutableStateOf<AndroidPlaylist?>(null) }
    var terkait by remember { mutableStateOf<AndroidTrack?>(null) }
    var audioEngine by remember { mutableStateOf(false) }
    // Menu aksi lagu dari Walkman (Fitur 4) + pemilih playlist-nya.
    var menuWalkman by remember { mutableStateOf<AndroidTrack?>(null) }
    var pilihUntukWalkman by remember { mutableStateOf<AndroidTrack?>(null) }

    // Suara mekanik dek (opsional, default mati): hanya untuk ketukan pengguna
    // di dalam aplikasi, bukan auto-next.
    val putarJeda: () -> Unit = {
        if (state.videoId != null) DeckSfx.mainkan(DeckSfx.PUTAR)
        playback.playPause()
    }
    val lompatBerikut: () -> Unit = {
        DeckSfx.mainkan(DeckSfx.GANTI)
        playback.next()
    }
    val lompatSebelum: () -> Unit = {
        DeckSfx.mainkan(DeckSfx.GANTI)
        playback.previous()
    }
    // Latch/eject mengikuti apakah Dek Kaset sedang terlihat di Walkman.
    var tabWalkman by remember { mutableStateOf(prefs.walkmanTab) }
    var dekTadiTerbuka by remember { mutableStateOf(false) }
    val dekTerbuka = walkman && tabWalkman == "KASET"
    LaunchedEffect(dekTerbuka) {
        if (dekTerbuka != dekTadiTerbuka) {
            dekTadiTerbuka = dekTerbuka
            DeckSfx.mainkan(if (dekTerbuka) DeckSfx.BUKA else DeckSfx.TUTUP)
        }
    }

    // URUNGKAN "Bersihkan Non-Musik" (v1.3.0): snapshot entri dipegang model
    // selama snackbar tampil; ketuk URUNGKAN → entri kembali ke posisi aslinya.
    val hasilBersih = model.hasilBersih
    LaunchedEffect(hasilBersih) {
        if (hasilBersih != null) {
            snackbar.currentSnackbarData?.dismiss()
            val jumlah = hasilBersih.removed.size
            val hasil = snackbar.showSnackbar(
                message = I18n.p(
                    "$jumlah ENTRI NON-MUSIK DIHAPUS",
                    "$jumlah NON-MUSIC ENTRIES REMOVED",
                ),
                actionLabel = I18n.p("URUNGKAN", "UNDO"),
                duration = SnackbarDuration.Long,
            )
            if (hasil == SnackbarResult.ActionPerformed) {
                model.urungkanBersihNonMusik()
            } else {
                model.lupakanBersihNonMusik()
            }
        }
    }

    // Ganti tab atau buka/tutup overlay → lepas fokus field di belakangnya.
    LepaskanFokus(
        listOf(
            tab, detail?.id, walkman, antrean, terkait?.videoId, lirik, audioEngine, model.artisDibuka,
            menuWalkman?.videoId, pilihUntukWalkman?.videoId,
        ),
    )

    // Back sistem: tutup lapisan paling atas dulu, baru keluar aplikasi.
    BackHandler(
        enabled = model.artisDibuka != null || audioEngine || pilihUntukWalkman != null ||
            menuWalkman != null || terkait != null || lirik || antrean || walkman ||
            detail != null || tab != "HOME",
    ) {
        when {
            pilihUntukWalkman != null -> pilihUntukWalkman = null
            menuWalkman != null -> menuWalkman = null
            model.artisDibuka != null -> model.tutupArtis()
            audioEngine -> audioEngine = false
            terkait != null -> {
                terkait = null
                model.bersihkanTerkait()
            }
            lirik -> lirik = false
            antrean -> antrean = false
            walkman -> walkman = false
            detail != null -> detail = null
            else -> tab = "HOME"
        }
    }

    val track = state.sebagaiTrack()
    val liked = track != null && model.likedIds.contains(track.videoId)

    val bgColor by animateColorAsState(
        targetValue = KasetBg,
        animationSpec = KasetMotion.colorSpec(KasetMotion.SHEET_MS),
        label = "themeBg",
    )

    Box(Modifier.fillMaxSize().background(bgColor)) {
        Column(Modifier.fillMaxSize()) {
            Box(Modifier.weight(1f)) {
                val routeKey = detail?.let { "DETAIL_${it.id}" } ?: tab
                AnimatedContent(
                    targetState = routeKey,
                    transitionSpec = {
                        (fadeIn(KasetMotion.tweenSpec(KasetMotion.MED_MS)) +
                            slideInVertically(KasetMotion.tweenSpec(KasetMotion.MED_MS)) { it / 30 })
                            .togetherWith(fadeOut(KasetMotion.tweenSpec(KasetMotion.FAST_MS)))
                    },
                    label = "tabTransition",
                ) { key ->
                    val buka = detail
                    when {
                        key.startsWith("DETAIL_") && buka != null -> PlaylistDetailScreen(
                            model = model,
                            state = state,
                            playlist = buka,
                            onBack = { detail = null },
                        )

                        key == "HOME" -> HomeScreen(
                            model = model,
                            state = state,
                            onOpenPlaylist = { detail = it },
                            onOpenPlayer = { antrean = true },
                            onGoLibrary = { tab = "LIBRARY" },
                            onOpenRelated = { terkait = it },
                        )

                        key == "STATS" -> StatsScreen(
                            model = model,
                            state = state,
                        )

                        key == "SEARCH" -> SearchScreen(
                            model = model,
                            state = state,
                            onOpenPlaylist = { detail = it },
                            onOpenRelated = { terkait = it },
                        )

                        key == "LIBRARY" -> LibraryScreen(
                            model = model,
                            state = state,
                            onOpenPlaylist = { detail = it },
                        )

                        else -> SettingsScreen(
                            model = model,
                            state = state,
                            onAudio = { audioEngine = true },
                        )
                    }
                }
            }

            AnimatedVisibility(
                visible = state.videoId != null,
                enter = slideInVertically(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)) { it } +
                    fadeIn(KasetMotion.tweenSpec(KasetMotion.MED_MS)),
                exit = slideOutVertically(KasetMotion.tweenSpec(KasetMotion.FAST_MS)) { it } +
                    fadeOut(KasetMotion.tweenSpec(KasetMotion.FAST_MS)),
            ) {
                MiniPlayerBar(
                    state = state,
                    onOpen = { walkman = true },
                    onToggle = putarJeda,
                    onNext = lompatBerikut,
                )
            }

            KasetBottomNav(tab) {
                tab = it
                detail = null
            }
        }

        AnimatedVisibility(
            visible = walkman,
            enter = slideInVertically(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)) { it / 4 } +
                fadeIn(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)),
            exit = slideOutVertically(KasetMotion.tweenSpec(KasetMotion.FAST_MS)) { it / 4 } +
                fadeOut(KasetMotion.tweenSpec(KasetMotion.FAST_MS)),
        ) {
            Box(Modifier.fillMaxSize()) {
                // Perisai sentuh: `.clickable(indication = null, onClick = {})` tetap menyerap
                // ketukan yang tidak diambil sheet (anti klik-tembus). B5: lapisan SAUDARA di
                // bawah sheet + `clearAndSetSemantics {}` SEBELUM `.clickable` → TalkBack tidak
                // mengumumkan perisai, isi sheet tetap terbaca utuh.
                Box(
                    Modifier
                        .matchParentSize()
                        .clearAndSetSemantics {}
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClick = {},
                        ),
                )
                WalkmanSheet(
                    state = state,
                    liked = liked,
                    onClose = { walkman = false; menuWalkman = null },
                    onToggle = putarJeda,
                    onNext = lompatBerikut,
                    onPrev = lompatSebelum,
                    onSeek = { playback.seekTo(it) },
                    onShuffleMode = { playback.setShuffleMode(it) },
                    onRepeat = { playback.setRepeat(it) },
                    onLike = { track?.let { model.toggleSuka(it) } },
                    onMenu = { state.sebagaiTrack()?.let { menuWalkman = it } },
                    onQueue = { antrean = true },
                    onLyrics = { lirik = true },
                    onSleep = { playback.setSleepTimer(it) },
                    tabAwal = prefs.walkmanTab,
                    onTabChange = {
                        prefs.walkmanTab = it
                        tabWalkman = it
                    },
                    tiltEnabled = prefs.tiltEnabled,
                    onTiltToggle = { prefs.tiltEnabled = !prefs.tiltEnabled },
                    labelCover = prefs.cassetteLabelCover,
                    onLabelCoverChange = { prefs.cassetteLabelCover = it },
                    onArtist = { model.bukaArtis(it) },
                    onAudio = { audioEngine = true },
                    eqAktif = model.audio?.eqEnabled == true,
                    indikator = indikatorKaset(model.audio),
                )
            }
        }

        AnimatedVisibility(
            visible = antrean,
            enter = slideInVertically(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)) { it / 4 } +
                fadeIn(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)),
            exit = slideOutVertically(KasetMotion.tweenSpec(KasetMotion.FAST_MS)) { it / 4 } +
                fadeOut(KasetMotion.tweenSpec(KasetMotion.FAST_MS)),
        ) {
            Box(Modifier.fillMaxSize()) {
                Box(
                    Modifier
                        .matchParentSize()
                        .clearAndSetSemantics {}
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClick = {},
                        ),
                )
                QueueSheet(
                    state = state,
                    onClose = { antrean = false },
                    onJump = { playback.jumpTo(it) },
                    onRemove = { i ->
                        // Lagu aktif yang dihapus langsung diganti lagu lain →
                        // service tidak menyimpan snapshot, jadi tanpa URUNGKAN.
                        val aktif = i == state.index
                        playback.removeAt(i)
                        if (!aktif) tawarkanUrungkan(I18n.p("LAGU DIHAPUS DARI ANTREAN", "REMOVED FROM QUEUE"))
                    },
                    onMove = { a, b -> playback.move(a, b) },
                    onShuffleMode = { playback.setShuffleMode(it) },
                    onRepeat = { playback.setRepeat(it) },
                    onClear = {
                        model.bersihkanAntrean()
                        tawarkanUrungkan(I18n.p("ANTREAN DIKOSONGKAN", "QUEUE CLEARED"))
                    },
                    onClearPriority = {
                        model.bersihkanAntreanSpesial()
                        tawarkanUrungkan(I18n.p("ANTREAN SPESIAL DIKOSONGKAN", "PRIORITY QUEUE CLEARED"))
                    },
                )
            }
        }

        val asalTerkait = terkait
        AnimatedVisibility(
            visible = asalTerkait != null,
            enter = slideInVertically(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)) { it / 4 } +
                fadeIn(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)),
            exit = slideOutVertically(KasetMotion.tweenSpec(KasetMotion.FAST_MS)) { it / 4 } +
                fadeOut(KasetMotion.tweenSpec(KasetMotion.FAST_MS)),
        ) {
            if (asalTerkait != null) {
                Box(Modifier.fillMaxSize()) {
                    Box(
                        Modifier
                            .matchParentSize()
                            .clearAndSetSemantics {}
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                onClick = {},
                            ),
                    )
                    RelatedSheet(
                        model = model,
                        state = state,
                        asal = asalTerkait,
                        onClose = {
                            terkait = null
                            model.bersihkanTerkait()
                        },
                    )
                }
            }
        }

        AnimatedVisibility(
            visible = lirik,
            enter = slideInVertically(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)) { it / 4 } +
                fadeIn(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)),
            exit = slideOutVertically(KasetMotion.tweenSpec(KasetMotion.FAST_MS)) { it / 4 } +
                fadeOut(KasetMotion.tweenSpec(KasetMotion.FAST_MS)),
        ) {
            Box(Modifier.fillMaxSize()) {
                Box(
                    Modifier
                        .matchParentSize()
                        .clearAndSetSemantics {}
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClick = {},
                        ),
                )
                LyricsPanel(
                    state = state,
                    model = model,
                    onClose = { lirik = false },
                    onSeek = { playback.seekTo(it) },
                    onToggle = putarJeda,
                    onPrev = { playback.previous() },
                    onNext = { playback.next() },
                )
            }
        }

        // AUDIO ENGINE (v1.3.0): bisa dibuka dari Walkman maupun Setelan.
        AnimatedVisibility(
            visible = audioEngine,
            enter = slideInVertically(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)) { it / 4 } +
                fadeIn(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)),
            exit = slideOutVertically(KasetMotion.tweenSpec(KasetMotion.FAST_MS)) { it / 4 } +
                fadeOut(KasetMotion.tweenSpec(KasetMotion.FAST_MS)),
        ) {
            Box(Modifier.fillMaxSize()) {
                Box(
                    Modifier
                        .matchParentSize()
                        .clearAndSetSemantics {}
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClick = {},
                        ),
                )
                AudioEngineSheet(model = model, state = state, onClose = { audioEngine = false })
            }
        }

        // Profil Artis (v1.3.0): lapisan paling atas di antara sheet, jadi bisa
        // dibuka dari Walkman/menu lagu dan menutup dengan Back lebih dulu.
        val namaArtis = model.artisDibuka
        AnimatedVisibility(
            visible = namaArtis != null,
            enter = slideInVertically(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)) { it / 4 } +
                fadeIn(KasetMotion.tweenSpec(KasetMotion.SHEET_MS)),
            exit = slideOutVertically(KasetMotion.tweenSpec(KasetMotion.FAST_MS)) { it / 4 } +
                fadeOut(KasetMotion.tweenSpec(KasetMotion.FAST_MS)),
        ) {
            if (namaArtis != null) {
                Box(Modifier.fillMaxSize()) {
                    Box(
                        Modifier
                            .matchParentSize()
                            .clearAndSetSemantics {}
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                onClick = {},
                            ),
                    )
                    ArtistSheet(
                        model = model,
                        state = state,
                        nama = namaArtis,
                        onClose = { model.tutupArtis() },
                        onCariRilisan = { kata ->
                            // Rilisan → pencarian: tutup semua lapisan lalu buka tab CARI.
                            model.tutupArtis()
                            walkman = false
                            antrean = false
                            lirik = false
                            if (terkait != null) {
                                terkait = null
                                model.bersihkanTerkait()
                            }
                            detail = null
                            tab = "SEARCH"
                            model.cariDanSimpan(kata)
                        },
                    )
                }
            }
        }

        // Menu aksi lagu dari pemutar penuh Walkman (Fitur 4). Komponen yang
        // sama dengan menu Cari/Beranda/Pustaka/Profil Artis; urutan dan label
        // dihitung di kaset-core. "Lagu terkait"/"Lihat artis" menutup menu +
        // Walkman lalu membuka tujuan tanpa merusak tab/detail di belakangnya.
        val menuW = menuWalkman
        if (menuW != null) {
            val (statusOffline, aksiUnduh, aksiBatal) = model.offline.pasangMenu(menuW)
            TrackMenuSheet(
                track = menuW,
                liked = model.likedIds.contains(menuW.videoId),
                onDismiss = { menuWalkman = null },
                onPlayNext = {
                    model.putarBerikutnya(menuW)
                    beriUmpan(umpanMenu("putar_berikutnya"))
                },
                onQueue = {
                    model.tambahKeAntrean(menuW)
                    beriUmpan(umpanMenu("tambah_ke_antrean"))
                },
                onPlaylist = {
                    pilihUntukWalkman = menuW
                    menuWalkman = null
                },
                onLike = {
                    val tadiSuka = model.likedIds.contains(menuW.videoId)
                    model.toggleSuka(menuW)
                    beriUmpan(umpanMenu(if (tadiSuka) "hapus_dari_suka" else "suka"))
                },
                offlineStatus = statusOffline,
                onUnduh = {
                    aksiUnduh()
                    beriUmpan(umpanMenu("unduh_offline"))
                },
                onBatalUnduh = {
                    aksiBatal()
                    beriUmpan(umpanMenu("batalkan_unduhan"))
                },
                onHapusUnduhan = {
                    aksiBatal()
                    beriUmpan(umpanMenu("hapus_unduhan"))
                },
                onRelated = {
                    menuWalkman = null
                    walkman = false
                    terkait = menuW
                },
                onArtis = {
                    menuWalkman = null
                    walkman = false
                    model.bukaArtis(menuW.artist)
                },
                laguAktif = state.videoId == menuW.videoId,
            )
        }
        val untukWalkman = pilihUntukWalkman
        if (untukWalkman != null) {
            PilihPlaylistDialog(
                playlists = model.playlists,
                onPick = { pl ->
                    model.tambahLaguKePlaylist(pl.id, untukWalkman)
                    pilihUntukWalkman = null
                    beriUmpan(umpanMenu("tambah_ke_playlist", pl.name))
                },
                onDismiss = { pilihUntukWalkman = null },
                onBuatBaru = {
                    model.buatPlaylist("Playlist ${model.playlists.size + 1}") { hasil ->
                        hasil.onSuccess { pl ->
                            model.tambahLaguKePlaylist(pl.id, untukWalkman)
                            beriUmpan(umpanMenu("tambah_ke_playlist", pl.name))
                        }
                    }
                    pilihUntukWalkman = null
                },
            )
        }

        // Konfirmasi "Bersihkan Non-Musik": pratinjau entri sebelum dihapus.
        model.pindaianNonMusik?.let { scan ->
            BersihkanNonMusikDialog(
                scan = scan,
                onBatal = { model.batalBersihNonMusik() },
                onKonfirmasi = { model.konfirmasiBersihNonMusik() },
            )
        }

        // Lapisan paling atas: tampil di atas sheet antrean juga.
        KasetSnackbarHost(
            snackbar,
            Modifier
                .align(Alignment.BottomCenter)
                .navigationBarsPadding()
                .padding(bottom = 72.dp),
        )
    }
}

/** Chip status untuk label Dek Kaset, dari preferensi Audio Engine. */
private fun indikatorKaset(audio: AndroidAudioSettings?): List<String> {
    if (audio == null) return emptyList()
    return buildList {
        if (audio.eqEnabled) add(if (audio.preset == "tape_warmth") "TAPE WARMTH" else "EQ")
        if (audio.normalize) add("-14 LUFS")
        when (audio.transitionMode) {
            "gapless" -> add("GAPLESS")
            "crossfade" -> add("XFADE ${audio.crossfadeSecs}s")
        }
    }
}

/** Salinan state playback → record yang dipakai API pustaka. */
fun PlaybackUiState.sebagaiTrack(): AndroidTrack? {
    val id = videoId ?: return null
    return AndroidTrack(
        videoId = id,
        title = title,
        artist = artist,
        album = null,
        durationMs = durationMs.takeIf { it > 0 },
        coverKey = "v:$id",
        coverUrl = coverUrl.orEmpty(),
    )
}
