package app.kaset.mobile.ui.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.Crossfade
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Text
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import app.kaset.mobile.audio.PlaybackUiState
import app.kaset.mobile.data.bacaTeks
import app.kaset.mobile.data.namaBerkas
import app.kaset.mobile.kasetcore.AndroidPlaylist
import app.kaset.mobile.kasetcore.AndroidTrack
import app.kaset.mobile.ui.AccentHairline
import app.kaset.mobile.ui.Body12
import app.kaset.mobile.ui.Body13
import app.kaset.mobile.ui.ChamferShape
import app.kaset.mobile.ui.Display20
import app.kaset.mobile.ui.Display26
import app.kaset.mobile.ui.Divider
import app.kaset.mobile.ui.EmptyState
import app.kaset.mobile.ui.ErrorBanner
import app.kaset.mobile.ui.I18n
import app.kaset.mobile.ui.IconBtn
import app.kaset.mobile.ui.ImportSheet
import app.kaset.mobile.ui.KasetAppModel
import app.kaset.mobile.ui.KasetButton
import app.kaset.mobile.ui.KasetChip
import app.kaset.mobile.ui.KasetIcons
import app.kaset.mobile.ui.KasetTextField
import app.kaset.mobile.ui.KonfirmasiDialog
import app.kaset.mobile.ui.LepaskanFokus
import app.kaset.mobile.ui.LikedFilterPanel
import app.kaset.mobile.ui.LoadingDot
import app.kaset.mobile.ui.MixPlaylistSheet
import app.kaset.mobile.ui.Mono10
import app.kaset.mobile.ui.Mono11
import app.kaset.mobile.ui.PilihPlaylistDialog
import app.kaset.mobile.ui.PlaylistArt
import app.kaset.mobile.ui.PlaylistEditDialog
import app.kaset.mobile.ui.ScreenFrame
import app.kaset.mobile.ui.SegTab
import app.kaset.mobile.ui.TeksInputDialog
import app.kaset.mobile.ui.TrackMenuSheet
import app.kaset.mobile.ui.TrackRow
import app.kaset.mobile.ui.labelModeCover
import app.kaset.mobile.ui.pasangMenu
import app.kaset.mobile.ui.theme.KasetAccent
import app.kaset.mobile.ui.theme.KasetAccentSoft
import app.kaset.mobile.ui.theme.KasetAccentText
import app.kaset.mobile.ui.theme.KasetBg
import app.kaset.mobile.ui.theme.KasetHuruf
import app.kaset.mobile.ui.theme.KasetInk
import app.kaset.mobile.ui.theme.KasetInkMuted
import app.kaset.mobile.ui.theme.KasetLine
import app.kaset.mobile.ui.theme.KasetPanel
import app.kaset.mobile.ui.theme.KasetPanel2
import app.kaset.mobile.ui.theme.KasetSudut
import app.kaset.mobile.ui.theme.KasetTepi

private const val SORT_TERBARU = "TERBARU"
private const val SORT_NAMA = "NAMA A-Z"
private const val SORT_JUMLAH = "JUMLAH LAGU"

@Composable
fun LibraryScreen(
    model: KasetAppModel,
    state: PlaybackUiState,
    onOpenPlaylist: (AndroidPlaylist) -> Unit,
) {
    var tab by remember { mutableStateOf("PLAYLIST") }
    var buatBaru by remember { mutableStateOf(false) }
    var menuUntuk by remember { mutableStateOf<AndroidPlaylist?>(null) }
    var gantiNama by remember { mutableStateOf<AndroidPlaylist?>(null) }
    var edit by remember { mutableStateOf<AndroidPlaylist?>(null) }
    var mixBuka by remember { mutableStateOf(false) }
    var imporBuka by remember { mutableStateOf(false) }
    var hapus by remember { mutableStateOf<AndroidPlaylist?>(null) }
    var hapusRiwayat by remember { mutableStateOf(false) }
    var sortir by remember { mutableStateOf(SORT_TERBARU) }
    var filter by remember { mutableStateOf("") }

    val context = LocalContext.current
    val pemilihCsv = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        val nama = namaBerkas(context, uri).substringBeforeLast('.').ifBlank { "Impor CSV" }
        bacaTeks(context, uri)
            .onSuccess { model.imporCsv(nama, it) }
            .onFailure { model.laporGalat(it.message ?: "berkas CSV tidak bisa dibaca") }
    }

    val daftarPlaylist = remember(model.playlists, sortir, filter) {
        val q = filter.trim().lowercase()
        val dasar = model.playlists.filter { q.isEmpty() || it.name.lowercase().contains(q) }
        when (sortir) {
            SORT_NAMA -> dasar.sortedBy { it.name.lowercase() }
            SORT_JUMLAH -> dasar.sortedByDescending { it.trackCount }
            else -> dasar
        }
    }

    ScreenFrame(
        header = {
            Spacer(Modifier.height(10.dp))
            AccentHairline()
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    "03 / ${I18n.t("Pustaka", "PUSTAKA").uppercase()}",
                    style = Display20,
                    color = KasetInk,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Spacer(Modifier.width(8.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    KasetButton("MIX", { mixBuka = true }, kecil = true)
                    KasetButton(I18n.p("IMPOR", "IMPORT"), { imporBuka = true }, kecil = true)
                    KasetButton(I18n.p("+ BARU", "+ NEW"), { buatBaru = true }, kecil = true, aksen = true)
                }
            }
            Text(
                "${model.playlists.size} PLAYLIST · ${model.likedTracks.size} ${I18n.p("SUKA", "LIKES")}",
                style = Mono10,
                color = KasetInkMuted,
                maxLines = 1,
            )
            val galat = model.galatAksi
            if (galat != null) {
                Spacer(Modifier.height(10.dp))
                ErrorBanner(galat, onDismiss = { model.bersihkanGalatAksi() })
            }
            Spacer(Modifier.height(14.dp))
            // Sleek Segmented Control (1:1 mockup)
            val segShape = ChamferShape(KasetSudut.Sedang)
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(segShape)
                    .background(KasetPanel2)
                    .border(1.dp, KasetLine, segShape)
                    .padding(4.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                listOf(
                    "PLAYLIST" to I18n.p("Playlist", "Playlists"),
                    "DISUKAI" to I18n.p("Disukai", "Liked"),
                    "RIWAYAT" to I18n.p("Riwayat", "History"),
                    "UNDUHAN" to I18n.p("Unduhan", "Offline"),
                ).forEach { (id, label) ->
                    val aktif = tab == id
                    val tabShape = ChamferShape(KasetSudut.Kecil)
                    Box(
                        Modifier
                            .weight(1f)
                            .minimumInteractiveComponentSize()
                            .height(34.dp)
                            .clip(tabShape)
                            .background(if (aktif) KasetPanel else Color.Transparent)
                            .clickable { tab = id },
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            label,
                            style = Mono10.copy(fontWeight = FontWeight.SemiBold),
                            color = if (aktif) KasetInk else KasetInkMuted,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
            Spacer(Modifier.height(12.dp))
        },
    ) {
        when (tab) {
            "PLAYLIST" -> Column(Modifier.fillMaxSize().padding(horizontal = KasetTepi.Layar)) {
                KasetTextField(
                    nilai = filter,
                    onNilai = { filter = it },
                    placeholder = "Filter playlist…",
                    modifier = Modifier.fillMaxWidth(),
                    onIme = {},
                )
                Spacer(Modifier.height(8.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    SegTab(SORT_TERBARU, sortir == SORT_TERBARU, { sortir = SORT_TERBARU })
                    SegTab(SORT_NAMA, sortir == SORT_NAMA, { sortir = SORT_NAMA })
                    SegTab(SORT_JUMLAH, sortir == SORT_JUMLAH, { sortir = SORT_JUMLAH })
                }
                Spacer(Modifier.height(8.dp))
                if (daftarPlaylist.isEmpty()) {
                    EmptyState(
                        if (model.playlists.isEmpty()) "BELUM ADA PLAYLIST" else "TIDAK ADA YANG COCOK",
                        if (model.playlists.isEmpty()) "Tekan + BARU untuk membuat playlist pertama." else "Coba kata kunci lain.",
                    )
                } else {
                    LazyColumn(Modifier.fillMaxSize()) {
                        itemsIndexed(daftarPlaylist, key = { _, pl -> pl.id }) { _, pl ->
                            PlaylistRow(
                                pl = pl,
                                onOpen = { onOpenPlaylist(pl) },
                                onMenu = { menuUntuk = pl },
                            )
                        }
                    }
                }
            }

            "DISUKAI" -> if (model.likedTracks.isEmpty()) {
                EmptyState("BELUM ADA FAVORIT", "Tandai hati pada lagu untuk mengumpulkannya di sini.")
            } else {
                Column(Modifier.fillMaxSize().padding(horizontal = KasetTepi.Layar)) {
                    KasetChip("PUTAR SEMUA", { model.putar(model.likedTracks, 0) })
                    Spacer(Modifier.height(6.dp))
                    LazyColumn(Modifier.fillMaxSize()) {
                        itemsIndexed(model.likedTracks, key = { i, t -> "like_${i}_${t.videoId}" }) { i, t ->
                            TrackRow(
                                index = i,
                                track = t,
                                aktif = state.videoId == t.videoId,
                                onClick = { model.putar(model.likedTracks, i) },
                                offline = t.videoId in model.offline.offlineIds,
                                mengunduh = t.videoId in model.offline.downloadingIds || t.videoId in model.offline.queuedDownloadIds,

                                aksi = {
                                    IconBtn(
                                        KasetIcons.HeartFilled,
                                        "Hapus dari suka",
                                        { model.toggleSuka(t) },
                                        tint = KasetAccentText,
                                        size = 36.dp,
                                        iconSize = 17.dp,
                                    )
                                },
                            )
                        }
                    }
                }
            }

            "UNDUHAN" -> OfflineLibraryTab(model, state)

            else -> if (model.recents.isEmpty()) {
                EmptyState("BELUM ADA RIWAYAT", "Putar lagu untuk mengisi riwayat.")
            } else {
                Column(Modifier.fillMaxSize().padding(horizontal = KasetTepi.Layar)) {
                    KasetButton("HAPUS RIWAYAT", { hapusRiwayat = true }, kecil = true)
                    Spacer(Modifier.height(6.dp))
                    LazyColumn(Modifier.fillMaxSize()) {
                        itemsIndexed(model.recents, key = { i, t -> "rec_${i}_${t.videoId}" }) { i, t ->
                            TrackRow(
                                index = i,
                                track = t,
                                aktif = state.videoId == t.videoId,
                                onClick = { model.putar(model.recents, i) },
                                offline = t.videoId in model.offline.offlineIds,
                                mengunduh = t.videoId in model.offline.downloadingIds || t.videoId in model.offline.queuedDownloadIds,

                            )
                        }
                    }
                }
            }
        }
    }

    val menu = menuUntuk
    if (menu != null) {
        Dialog(onDismissRequest = { menuUntuk = null }) {
            Column(
                Modifier
                    .fillMaxWidth()
                    .background(KasetPanel)
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(menu.name.uppercase(), style = Mono11.copy(fontWeight = FontWeight.Bold), color = KasetInk, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text("${menu.trackCount} LAGU · ${labelModeCover(menu.coverMode)}", style = Mono10, color = KasetInkMuted)
                Spacer(Modifier.height(4.dp))
                KasetButton("EDIT DETAIL & COVER", { edit = menu; menuUntuk = null }, kecil = true, aksen = true)
                KasetButton("GANTI NAMA", { gantiNama = menu; menuUntuk = null }, kecil = true)
                KasetButton("HAPUS PLAYLIST", { hapus = menu; menuUntuk = null }, kecil = true)
                KasetButton("TUTUP", { menuUntuk = null }, kecil = true, aksen = true)
            }
        }
    }

    val untukEdit = edit
    if (untukEdit != null) {
        LepaskanFokus()
        PlaylistEditDialog(model, untukEdit) { edit = null }
    }

    if (mixBuka) {
        LepaskanFokus()
        MixPlaylistSheet(model) { mixBuka = false }
    }

    if (imporBuka) {
        LepaskanFokus()
        ImportSheet(model) { imporBuka = false }
    }

    if (buatBaru) {
        TeksInputDialog(
            judul = "Playlist Baru",
            label = "Nama playlist",
            onSimpan = { nama ->
                model.buatPlaylist(nama)
                buatBaru = false
            },
            onDismiss = { buatBaru = false },
        )
    }

    val ganti = gantiNama
    if (ganti != null) {
        TeksInputDialog(
            judul = "Ganti Nama",
            label = ganti.name,
            awal = ganti.name,
            onSimpan = { nama ->
                model.gantiNamaPlaylist(ganti.id, nama)
                gantiNama = null
            },
            onDismiss = { gantiNama = null },
        )
    }

    val untukHapus = hapus
    if (untukHapus != null) {
        KonfirmasiDialog(
            judul = "Hapus Playlist",
            pesan = "Hapus \"${untukHapus.name}\"? Lagu di dalamnya tidak terhapus.",
            onKonfirmasi = {
                model.hapusPlaylist(untukHapus.id)
                hapus = null
            },
            onDismiss = { hapus = null },
        )
    }

    if (hapusRiwayat) {
        KonfirmasiDialog(
            judul = "Hapus Riwayat",
            pesan = "Kosongkan riwayat putar di perangkat ini?",
            labelAksi = "KOSONGKAN",
            onKonfirmasi = {
                model.hapusRiwayat()
                hapusRiwayat = false
            },
            onDismiss = { hapusRiwayat = false },
        )
    }
}

@Composable
private fun PlaylistRow(pl: AndroidPlaylist, onOpen: () -> Unit, onMenu: () -> Unit) {
    val cardShape = ChamferShape(KasetSudut.Besar)
    val isCustom = pl.coverMode.equals("custom", ignoreCase = true)
    Row(
        Modifier
            .fillMaxWidth()
            .padding(vertical = 4.dp)
            .clip(cardShape)
            .background(KasetPanel)
            .border(1.dp, KasetLine, cardShape)
            .clickable(onClick = onOpen)
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        PlaylistArt(pl, 54.dp)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(
                pl.name,
                style = Body13.copy(fontSize = KasetHuruf.Sub, fontWeight = FontWeight.SemiBold),
                color = KasetInk,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(4.dp))
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("${pl.trackCount} ${I18n.p("lagu", "tracks")}", style = Mono10, color = KasetInkMuted)
                Box(
                    Modifier
                        .clip(ChamferShape(KasetSudut.Kecil))
                        .background(if (isCustom) KasetAccentSoft else KasetPanel2)
                        .padding(horizontal = 6.dp, vertical = 2.dp),
                ) {
                    Text(
                        labelModeCover(pl.coverMode),
                        style = Mono10,
                        color = if (isCustom) KasetAccentText else KasetInkMuted,
                    )
                }
            }
        }
        IconBtn(KasetIcons.More, "Menu playlist ${pl.name}", onMenu, tint = KasetInkMuted, size = 40.dp, iconSize = 18.dp)
    }
}

@Composable
fun PlaylistDetailScreen(
    model: KasetAppModel,
    state: PlaybackUiState,
    playlist: AndroidPlaylist,
    onBack: () -> Unit,
) {
    var tracks by remember { mutableStateOf<List<AndroidTrack>>(emptyList()) }
    var memuat by remember { mutableStateOf(true) }
    var versi by remember { mutableIntStateOf(0) }
    var gantiNama by remember { mutableStateOf(false) }
    var hapus by remember { mutableStateOf(false) }
    var menuPlaylist by remember { mutableStateOf(false) }
    var editDetail by remember { mutableStateOf(false) }
    var filter by remember { mutableStateOf("") }
    var sortir by remember(playlist.id) { mutableStateOf(model.prefs.sortPlaylist(playlist.id)) }
    var menuTrack by remember { mutableStateOf<AndroidTrack?>(null) }
    var pilihUntuk by remember { mutableStateOf<AndroidTrack?>(null) }

    // `model.versiDaftar` naik setelah Bersihkan Non-Musik / URUNGKAN / sync YT Liked.
    LaunchedEffect(playlist.id, versi, model.versiDaftar) {
        memuat = true
        tracks = model.isiPlaylist(playlist.id)
        memuat = false
    }

    // Daftar penuh (seluruh lagu playlist, sudah disortir) — sumber antrean.
    val penuh = remember(tracks, sortir) {
        when (sortir) {
            "JUDUL" -> tracks.sortedBy { it.title.lowercase() }
            "ARTIS" -> tracks.sortedBy { it.artist.lowercase() }
            "DURASI" -> tracks.sortedBy { it.durationMs ?: Long.MAX_VALUE }
            else -> tracks
        }
    }

    // Tampilan hasil filter tetap membawa indeks asli terhadap `penuh`, supaya
    // memutar lagu dari hasil filter mengisi antrean dengan SEMUA lagu playlist.
    val tampil = remember(penuh, filter) {
        val q = filter.trim().lowercase()
        val berindeks = penuh.withIndex()
        if (q.isEmpty()) {
            berindeks.toList()
        } else {
            berindeks.filter {
                it.value.title.lowercase().contains(q) || it.value.artist.lowercase().contains(q)
            }
        }
    }

    val listState = rememberLazyListState()
    val tampilJudulAtas by remember {
        derivedStateOf { listState.firstVisibleItemIndex > 0 || listState.firstVisibleItemScrollOffset > 220 }
    }
    val totalDurasiMs = remember(tracks) {
        tracks.sumOf { (it.durationMs ?: 0L).coerceAtLeast(0L) }
    }
    val creator = model.profil?.name?.takeIf { it.isNotBlank() }
        ?: model.auth?.name?.takeIf { it.isNotBlank() }
        ?: "Kaset"

    Box(Modifier.fillMaxSize().background(KasetBg)) {
        // Atmospheric tint wash behind hero cover (1:1 mockup)
        Box(
            Modifier
                .fillMaxWidth()
                .height(260.dp)
                .background(
                    Brush.verticalGradient(
                        0f to KasetAccent.copy(alpha = 0.08f),
                        1f to Color.Transparent,
                    ),
                ),
        )
        Column(Modifier.fillMaxSize()) {
            PlaylistDetailHeader(
                judul = playlist.name,
                tampilJudul = tampilJudulAtas,
                onBack = onBack,
                onMenu = { menuPlaylist = true },
            )

            LazyColumn(
                state = listState,
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 4.dp),
                modifier = Modifier.fillMaxSize(),
            ) {
                item(key = "detail_hero") {
                    Column(Modifier.fillMaxWidth()) {
                        Column(
                            Modifier.fillMaxWidth(),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            PlaylistArt(playlist, 128.dp)
                            Spacer(Modifier.height(12.dp))
                            Text(
                                playlist.name,
                                style = Display26.copy(fontSize = KasetHuruf.Tajuk),
                                color = KasetInk,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                textAlign = TextAlign.Center,
                            )
                            Spacer(Modifier.height(4.dp))
                            val durasiTeks = formatDurasiPlaylist(totalDurasiMs)
                            Text(
                                buildString {
                                    append(creator)
                                    append(" · ")
                                    append("${tracks.size} ${I18n.p("lagu", "tracks")}")
                                    if (durasiTeks != null) {
                                        append(" · ")
                                        append(durasiTeks)
                                    }
                                },
                                style = Mono10,
                                color = KasetInkMuted,
                                textAlign = TextAlign.Center,
                            )
                            val bio = playlist.description.orEmpty().trim()
                            if (bio.isNotEmpty()) {
                                Spacer(Modifier.height(4.dp))
                                Text(
                                    bio,
                                    style = Body12,
                                    color = KasetInkMuted,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                    textAlign = TextAlign.Center,
                                )
                            }
                        }

                        // v1.3.0: header playlist YouTube Liked menampilkan status filter
                        // (ON/OFF + mode) dan tombol Bersihkan Non-Musik.
                        if (model.filterLiked?.playlistId == playlist.id) {
                            Spacer(Modifier.height(12.dp))
                            LikedFilterPanel(model, ringkas = true)
                        }

                        Spacer(Modifier.height(14.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                            KasetButton(
                                I18n.p("PUTAR SEMUA", "PLAY ALL"),
                                { if (penuh.isNotEmpty()) model.putar(penuh, 0) },
                                aksen = true,
                                enabled = penuh.isNotEmpty(),
                                modifier = Modifier.weight(1f),
                            )
                            KasetButton(
                                I18n.p("ACAK", "SHUFFLE"),
                                {
                                    if (penuh.isNotEmpty()) {
                                        model.putar(penuh.shuffled(), 0)
                                    }
                                },
                                enabled = penuh.isNotEmpty(),
                                modifier = Modifier.weight(1f),
                            )
                        }

                        Spacer(Modifier.height(8.dp))
                        run {
                            val p = model.offline.progresPlaylist(penuh)
                            val label = when {
                                p.total == 0 -> I18n.p("TIDAK ADA LAGU", "NO TRACKS")
                                p.aktif > 0 -> I18n.p("MENGUNDUH", "DOWNLOADING") + " ${p.terunduh}/${p.total}"
                                p.selesai -> I18n.p("TERUNDUH", "DOWNLOADED")
                                p.terunduh > 0 -> I18n.p("TERUNDUH", "DOWNLOADED") + " ${p.terunduh}/${p.total}"
                                else -> I18n.p("UNDUH", "DOWNLOAD") + " (${p.total})"
                            }
                            KasetButton(
                                label,
                                {
                                    if (p.aktif > 0) model.offline.batalPlaylist(penuh)
                                    else model.offline.unduhPlaylist(penuh)
                                },
                                kecil = true,
                                enabled = p.total > 0,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }

                        Spacer(Modifier.height(14.dp))
                        KasetTextField(
                            nilai = filter,
                            onNilai = { filter = it },
                            placeholder = I18n.p("Cari di playlist ini…", "Search in this playlist…"),
                            modifier = Modifier.fillMaxWidth(),
                            onIme = {},
                        )
                        Spacer(Modifier.height(8.dp))
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                            modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                        ) {
                            listOf("URUTAN", "JUDUL", "ARTIS", "DURASI").forEach { s ->
                                SegTab(s, sortir == s, {
                                    sortir = s
                                    model.prefs.setSortPlaylist(playlist.id, s)
                                })
                            }
                        }
                        Spacer(Modifier.height(10.dp))
                    }
                }

                when {
                    memuat -> item(key = "detail_loading") {
                        Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                            LoadingDot()
                            Spacer(Modifier.width(10.dp))
                            Text("MEMUAT…", style = Mono10, color = KasetInkMuted)
                        }
                    }

                    tracks.isEmpty() -> item(key = "detail_empty") {
                        EmptyState("PLAYLIST KOSONG", "Cari lagu lalu simpan ke playlist ini.")
                    }

                    tampil.isEmpty() -> item(key = "detail_no_match") {
                        EmptyState("TIDAK ADA HASIL", "Tidak ada lagu yang cocok dengan filter.")
                    }

                    else -> itemsIndexed(tampil, key = { _, item -> "pl_${item.index}_${item.value.videoId}" }) { _, item ->
                        val t = item.value
                        TrackRow(
                            index = item.index,
                            track = t,
                            aktif = state.videoId == t.videoId,
                            isPlaying = state.isPlaying,
                            onClick = { model.putar(penuh, item.index) },
                                offline = t.videoId in model.offline.offlineIds,
                                mengunduh = t.videoId in model.offline.downloadingIds || t.videoId in model.offline.queuedDownloadIds,

                            aksi = {
                                IconBtn(
                                    KasetIcons.More,
                                    I18n.t("AksiLagu"),
                                    { menuTrack = t },
                                    tint = KasetInkMuted,
                                    size = 40.dp,
                                    iconSize = 16.dp,
                                )
                            },
                        )
                    }
                }
                item(key = "detail_bottom_pad") { Spacer(Modifier.height(16.dp)) }
            }
        }
    }

    val menu = menuTrack
    if (menu != null) {
        val (statusOffline, aksiUnduh, aksiBatal) = model.offline.pasangMenu(menu)
        LepaskanFokus()
        TrackMenuSheet(
            track = menu,
            liked = model.likedIds.contains(menu.videoId),
            onDismiss = { menuTrack = null },
            onPlayNext = { model.putarBerikutnya(menu) },
            onQueue = { model.tambahKeAntrean(menu) },
            onPlaylist = { pilihUntuk = menu },
            onLike = { model.toggleSuka(menu) },
            offlineStatus = statusOffline,
            onUnduh = aksiUnduh,
            onBatalUnduh = aksiBatal,
            onHapusUnduhan = aksiBatal,
            onArtis = { model.bukaArtis(menu.artist) },
            onRemoveFromPlaylist = {
                // Hapus di akhir: track yang sedang tampil tidak lagi valid.
                model.hapusLaguDariPlaylist(playlist.id, menu.videoId)
                versi++
            },
            laguAktif = state.videoId == menu.videoId,
        )
    }

    val untuk = pilihUntuk
    if (untuk != null) {
        PilihPlaylistDialog(
            playlists = model.playlists,
            onPick = { pl ->
                model.tambahLaguKePlaylist(pl.id, untuk)
                pilihUntuk = null
            },
            onDismiss = { pilihUntuk = null },
            onBuatBaru = {
                model.buatPlaylist("Playlist ${model.playlists.size + 1}") { hasil ->
                    hasil.onSuccess { pl -> model.tambahLaguKePlaylist(pl.id, untuk) }
                }
                pilihUntuk = null
            },
        )
    }

    if (menuPlaylist) {
        Dialog(onDismissRequest = { menuPlaylist = false }) {
            Column(
                Modifier.fillMaxWidth().background(KasetPanel).padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(playlist.name.uppercase(), style = Mono11.copy(fontWeight = FontWeight.Bold), color = KasetInk, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text("${tracks.size} LAGU · MODE COVER ${labelModeCover(playlist.coverMode)}", style = Mono10, color = KasetInkMuted)
                Spacer(Modifier.height(4.dp))
                KasetButton("EDIT DETAIL & COVER", { editDetail = true; menuPlaylist = false }, kecil = true, aksen = true)
                KasetButton("GANTI NAMA", { gantiNama = true; menuPlaylist = false }, kecil = true)
                KasetButton("HAPUS PLAYLIST", { hapus = true; menuPlaylist = false }, kecil = true)
                KasetButton("TUTUP", { menuPlaylist = false }, kecil = true, aksen = true)
            }
        }
    }

    if (editDetail) {
        LepaskanFokus()
        PlaylistEditDialog(model, playlist) { editDetail = false }
    }

    if (gantiNama) {
        TeksInputDialog(
            judul = "Ganti Nama",
            label = playlist.name,
            awal = playlist.name,
            onSimpan = { nama ->
                model.gantiNamaPlaylist(playlist.id, nama)
                gantiNama = false
            },
            onDismiss = { gantiNama = false },
        )
    }

    if (hapus) {
        KonfirmasiDialog(
            judul = "Hapus Playlist",
            pesan = "Hapus \"${playlist.name}\"? Tindakan ini tidak bisa dibatalkan.",
            onKonfirmasi = {
                model.hapusPlaylist(playlist.id)
                hapus = false
                onBack()
            },
            onDismiss = { hapus = false },
        )
    }
}

@Composable
private fun PlaylistDetailHeader(
    judul: String,
    tampilJudul: Boolean,
    onBack: () -> Unit,
    onMenu: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .statusBarsPadding()
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconBtn(KasetIcons.ArrowBack, "Kembali", onBack, size = 40.dp)
        Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
            Crossfade(
                targetState = tampilJudul,
                animationSpec = app.kaset.mobile.ui.KasetMotion.tweenSpec(app.kaset.mobile.ui.KasetMotion.FAST_MS),
                label = "detailHeaderTitle",
            ) { showTitle ->
                if (showTitle) {
                    Text(
                        judul,
                        style = Body13.copy(fontWeight = FontWeight.Bold),
                        color = KasetInk,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                } else {
                    Text(
                        I18n.p("DETAIL PLAYLIST", "PLAYLIST DETAIL"),
                        style = Mono10.copy(letterSpacing = 1.2.sp),
                        color = KasetInkMuted,
                    )
                }
            }
        }
        IconBtn(KasetIcons.More, "Menu playlist", onMenu, tint = KasetInkMuted, size = 40.dp, iconSize = 18.dp)
    }
}

private fun formatDurasiPlaylist(totalMs: Long): String? {
    if (totalMs <= 0L) return null
    val totalMin = totalMs / 60_000L
    if (totalMin <= 0L) return null
    val jam = totalMin / 60L
    val menit = totalMin % 60L
    val jLabel = I18n.p("j", "h")
    return if (jam > 0) "${jam}$jLabel ${menit}m" else "${menit}m"
}

/** Tab UNDUHAN: daftar dari SQLite lokal, 100% bisa diputar tanpa internet. */
@Composable
private fun OfflineLibraryTab(model: KasetAppModel, state: PlaybackUiState) {
    val tracks = model.offline.offlineTracks
    if (tracks.isEmpty()) {
        EmptyState(
            "BELUM ADA UNDUHAN",
            "Unduh lagu dari menu aksi agar bisa diputar tanpa internet.",
        )
        return
    }
    val daftar = tracks.map { info ->
        AndroidTrack(
            videoId = info.videoId,
            title = info.title,
            artist = info.artist,
            album = info.album.ifBlank { null },
            durationMs = info.durationSecs * 1000L,
            coverKey = "v:${info.videoId}",
            coverUrl = info.coverUrl,
        )
    }
    Column(Modifier.fillMaxSize().padding(horizontal = KasetTepi.Layar)) {
        Text(
            "${tracks.size} ${I18n.p("LAGU", "TRACKS")} · ${formatBytes(model.offline.stats.totalBytes)}",
            style = Mono10,
            color = KasetInkMuted,
        )
        Spacer(Modifier.height(6.dp))
        KasetChip("PUTAR SEMUA", { model.putar(daftar, 0) })
        Spacer(Modifier.height(6.dp))
        LazyColumn(Modifier.fillMaxSize()) {
            itemsIndexed(tracks, key = { _, info -> "off_${info.videoId}" }) { i, info ->
                TrackRow(
                    index = i,
                    track = daftar[i],
                    aktif = state.videoId == info.videoId,
                    offline = true,
                    onClick = { model.putar(daftar, i) },
                    aksi = {
                        IconBtn(
                            KasetIcons.Trash,
                            "Hapus unduhan",
                            { model.offline.hapusUnduhan(info.videoId) },
                            tint = KasetInkMuted,
                            size = 36.dp,
                            iconSize = 16.dp,
                        )
                    },
                )
            }
        }
    }
}

/** "42,5 MB" gaya Indonesia. */
fun formatBytes(bytes: Long): String {
    if (bytes < 1024L) return "$bytes B"
    val kb = bytes / 1024.0
    if (kb < 1024.0) return String.format("%.1f KB", kb).replace('.', ',')
    val mb = kb / 1024.0
    if (mb < 1024.0) return String.format("%.1f MB", mb).replace('.', ',')
    return String.format("%.2f GB", mb / 1024.0).replace('.', ',')
}
