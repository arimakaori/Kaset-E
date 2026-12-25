package app.kaset.mobile.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.kaset.mobile.audio.PlaybackUiState
import app.kaset.mobile.kasetcore.AndroidArtistProfile
import app.kaset.mobile.kasetcore.AndroidArtistRelease
import app.kaset.mobile.kasetcore.AndroidTrack
import app.kaset.mobile.ui.theme.KasetAccentText
import app.kaset.mobile.ui.theme.KasetHuruf
import app.kaset.mobile.ui.theme.KasetInk
import app.kaset.mobile.ui.theme.KasetInkMuted
import app.kaset.mobile.ui.theme.KasetLine
import app.kaset.mobile.ui.theme.KasetPanel2
import app.kaset.mobile.ui.theme.KasetSudut
import coil.compose.AsyncImage

/**
 * Profil Artis (v1.3.0, poin #5).
 *
 * Dibuka dari nama artis di Walkman dan menu aksi lagu. Data datang dari
 * `kaset-core` (`catalog::artist`) dalam dua tahap: koleksi + statistik lokal
 * (instan), lalu data online (halaman artis YouTube Music, cadangan: pencarian
 * lagu). Offline/timeout → bagian lokal tetap tampil + catatan.
 *
 * Pola sheet sama dengan `RelatedSheet`: [SheetPanel] membawa perisai sentuh
 * (anti klik-tembus) dan `KasetApp` memasang lapisan perisai saudara di bawahnya.
 */
@Composable
fun ArtistSheet(
    model: KasetAppModel,
    state: PlaybackUiState,
    nama: String,
    onClose: () -> Unit,
    onCariRilisan: (String) -> Unit,
) {
    val profil = model.profilArtis
    var tabPilihan by remember(nama) { mutableStateOf<String?>(null) }
    var deskripsiLuas by remember(nama) { mutableStateOf(false) }
    var menuTrack by remember { mutableStateOf<AndroidTrack?>(null) }
    var pilihUntuk by remember { mutableStateOf<AndroidTrack?>(null) }

    val populer = profil?.popularTracks.orEmpty()
    val koleksi = profil?.localTracks.orEmpty()
    val rilisan = profil?.releases.orEmpty()
    val tab = tabPilihan ?: when {
        populer.isNotEmpty() -> "POPULER"
        koleksi.isNotEmpty() -> "KOLEKSI"
        else -> "POPULER"
    }
    val daftar = if (tab == "KOLEKSI") koleksi else populer
    // Tab RILISAN bukan daftar lagu: PUTAR SEMUA / ACAK memakai daftar lagu terbaik.
    val daftarPutar = if (tab == "RILISAN") populer.ifEmpty { koleksi } else daftar

    SheetPanel(judul = I18n.p("Profil Artis", "Artist Profile"), onTutup = onClose, tanpaHeader = true) {
        Column(Modifier.fillMaxSize()) {
            // Kepala sama dengan Detail Playlist: panah kembali + judul mono di tengah.
            Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                IconBtn(KasetIcons.ArrowBack, I18n.p("Kembali", "Back"), onClose, size = 40.dp)
                Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                    Text(
                        I18n.p("PROFIL ARTIS", "ARTIST PROFILE"),
                        style = Mono10.copy(letterSpacing = 1.2.sp),
                        color = KasetInkMuted,
                        maxLines = 1,
                        modifier = Modifier.semantics { heading() },
                    )
                }
                Spacer(Modifier.width(MinTouchTarget))
            }
            LazyColumn(Modifier.weight(1f).fillMaxWidth()) {
                item(key = "artis_head") {
                    KepalaArtis(
                        nama = nama,
                        profil = profil,
                        memuat = model.memuatArtis,
                        deskripsiLuas = deskripsiLuas,
                        onToggleDeskripsi = { deskripsiLuas = !deskripsiLuas },
                    )
                }

                item(key = "artis_catatan") {
                    val catatan = profil?.note?.takeIf { it.isNotBlank() }
                    val galat = model.galatArtis
                    val perluCobaLagi = !model.memuatArtis && (galat != null || profil?.source == "local")
                    if (catatan != null || (galat != null && profil?.source != "catalog") || perluCobaLagi) {
                        Column(Modifier.fillMaxWidth().padding(top = 8.dp)) {
                            if (catatan != null) {
                                Text(catatan, style = Body12, color = KasetInkMuted)
                            }
                            if (galat != null && profil?.source != "catalog") {
                                Spacer(Modifier.height(6.dp))
                                ErrorBanner(galat)
                            }
                            if (perluCobaLagi) {
                                Spacer(Modifier.height(6.dp))
                                KasetButton(
                                    I18n.p("COBA LAGI", "RETRY"),
                                    { model.muatUlangArtis() },
                                    kecil = true,
                                )
                            }
                        }
                    }
                }

                item(key = "artis_aksi") {
                    Row(
                        Modifier.fillMaxWidth().padding(top = 12.dp),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        KasetButton(
                            I18n.p("PUTAR SEMUA", "PLAY ALL"),
                            { model.putar(daftarPutar, 0) },
                            modifier = Modifier.weight(1f),
                            aksen = true,
                            enabled = daftarPutar.isNotEmpty(),
                        )
                        KasetButton(
                            I18n.p("ACAK", "SHUFFLE"),
                            { model.putar(daftarPutar.shuffled(), 0) },
                            modifier = Modifier.weight(1f),
                            enabled = daftarPutar.isNotEmpty(),
                        )
                    }
                }

                item(key = "artis_tab") {
                    // Grup tab: TalkBack membacakan "tab, terpilih, n dari 3".
                    Row(
                        Modifier.fillMaxWidth().padding(top = 4.dp).selectableGroup(),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        SlotPilihan(
                            "${I18n.p("POPULER", "POPULAR")} ${populer.size}",
                            tab == "POPULER",
                            Modifier.weight(1f),
                            peran = Role.Tab,
                        ) { tabPilihan = "POPULER" }
                        SlotPilihan(
                            "${I18n.p("KOLEKSI", "LIBRARY")} ${koleksi.size}",
                            tab == "KOLEKSI",
                            Modifier.weight(1f),
                            peran = Role.Tab,
                        ) { tabPilihan = "KOLEKSI" }
                        SlotPilihan(
                            "${I18n.p("RILISAN", "RELEASES")} ${rilisan.size}",
                            tab == "RILISAN",
                            Modifier.weight(1f),
                            peran = Role.Tab,
                        ) { tabPilihan = "RILISAN" }
                    }
                }

                when {
                    tab == "RILISAN" && rilisan.isEmpty() -> item(key = "artis_kosong_rilisan") {
                        if (model.memuatArtis) {
                            SedangMemuat()
                        } else {
                            EmptyState(
                                I18n.p("TIDAK ADA RILISAN", "NO RELEASES"),
                                I18n.p(
                                    "Katalog tidak mengirim daftar album/single untuk artis ini.",
                                    "The catalog returned no albums/singles for this artist.",
                                ),
                            )
                        }
                    }

                    tab == "RILISAN" -> itemsIndexed(
                        rilisan,
                        key = { i, r -> "rilis_${i}_${r.id}_${r.title}" },
                    ) { _, r ->
                        BarisRilisan(r) { onCariRilisan("$nama ${r.title}") }
                    }

                    daftar.isEmpty() -> item(key = "artis_kosong_lagu") {
                        if (model.memuatArtis && tab == "POPULER") {
                            SedangMemuat()
                        } else if (tab == "KOLEKSI") {
                            EmptyState(
                                I18n.p("BELUM ADA DI KOLEKSI", "NOT IN YOUR LIBRARY YET"),
                                I18n.p(
                                    "Lagu artis ini akan muncul di sini setelah masuk Favorit, playlist, atau unduhan offline.",
                                    "Tracks by this artist show up here once they are in Favorites, a playlist or offline.",
                                ),
                            )
                        } else {
                            EmptyState(
                                I18n.p("TIDAK ADA LAGU POPULER", "NO POPULAR TRACKS"),
                                I18n.p(
                                    "Data online belum tersedia. Coba lagi saat tersambung.",
                                    "Online data is not available. Try again when connected.",
                                ),
                            )
                        }
                    }

                    else -> itemsIndexed(
                        daftar,
                        key = { i, t -> "artis_${tab}_${i}_${t.videoId}" },
                    ) { i, t ->
                        TrackRow(
                            index = i,
                            track = t,
                            aktif = state.videoId == t.videoId,
                            isPlaying = state.isPlaying,
                            onClick = { model.putar(daftar, i) },
                            offline = t.videoId in model.offline.offlineIds,
                            mengunduh = t.videoId in model.offline.downloadingIds ||
                                t.videoId in model.offline.queuedDownloadIds,
                            aksi = {
                                IconBtn(
                                    KasetIcons.More,
                                    "${I18n.t("AksiLagu")} ${t.title}",
                                    { menuTrack = t },
                                    tint = KasetInkMuted,
                                    size = 40.dp,
                                    iconSize = 16.dp,
                                )
                            },
                        )
                    }
                }

                item(key = "artis_bawah") {
                    Spacer(Modifier.navigationBarsPadding().height(24.dp))
                }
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
}

@Composable
private fun KepalaArtis(
    nama: String,
    profil: AndroidArtistProfile?,
    memuat: Boolean,
    deskripsiLuas: Boolean,
    onToggleDeskripsi: () -> Unit,
) {
    Column(Modifier.fillMaxWidth().padding(top = 4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            AvatarArtis(profil?.imageUrl, profil?.initials ?: inisialDari(nama), 96.dp)
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    profil?.name ?: nama,
                    style = Display26.copy(fontSize = KasetHuruf.Tajuk),
                    color = KasetInk,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.semantics { heading() },
                )
                profil?.subscribers?.takeIf { it.isNotBlank() }?.let {
                    Spacer(Modifier.height(2.dp))
                    Text(labelPelanggan(it), style = Mono10, color = KasetInkMuted, maxLines = 1)
                }
                Spacer(Modifier.height(6.dp))
                SumberChip(profil?.source, memuat)
            }
        }

        // Statistik lokal (selalu dari perangkat, juga saat offline).
        val statistik = barisStatistik(profil)
        if (statistik.isNotEmpty()) {
            Spacer(Modifier.height(10.dp))
            Text(statistik, style = Mono10, color = KasetAccentText)
        }

        val deskripsi = profil?.description?.takeIf { it.isNotBlank() }
        if (deskripsi != null) {
            Spacer(Modifier.height(8.dp))
            val panjang = deskripsi.length > 140
            Text(
                deskripsi,
                style = Body12,
                color = KasetInkMuted,
                maxLines = if (deskripsiLuas || !panjang) Int.MAX_VALUE else 3,
                overflow = TextOverflow.Ellipsis,
                modifier = if (panjang) {
                    Modifier.clickable(
                        role = Role.Button,
                        onClickLabel = if (deskripsiLuas) {
                            I18n.p("Ringkas deskripsi", "Collapse description")
                        } else {
                            I18n.p("Tampilkan deskripsi lengkap", "Show full description")
                        },
                        onClick = onToggleDeskripsi,
                    )
                } else {
                    Modifier
                },
            )
        }
    }
}

/** Badge sumber data + status memuat. Perubahan status dibacakan (live region). */
@Composable
private fun SumberChip(sumber: String?, memuat: Boolean) {
    val shape = ChamferShape(KasetSudut.Kecil)
    val teks = when {
        memuat -> I18n.p("MEMUAT DATA ONLINE…", "LOADING ONLINE DATA…")
        sumber == "catalog" -> "DATA: YOUTUBE MUSIC"
        sumber == "search" -> I18n.p("DATA: HASIL PENCARIAN", "DATA: SEARCH RESULTS")
        else -> I18n.p("DATA: LOKAL SAJA", "DATA: LOCAL ONLY")
    }
    Row(
        Modifier
            .clip(shape)
            .background(KasetPanel2)
            .border(1.dp, KasetLine, shape)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(horizontal = 8.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (memuat) {
            LoadingDot()
            Spacer(Modifier.width(6.dp))
        }
        Text(teks, style = Mono10.copy(fontWeight = FontWeight.Bold), color = KasetInkMuted, maxLines = 1)
    }
}

@Composable
private fun AvatarArtis(url: String?, inisial: String, ukuran: Dp) {
    val context = LocalContext.current
    val shape = ChamferShape(KasetSudut.Besar)
    Box(
        Modifier
            .size(ukuran)
            .clip(shape)
            .background(KasetPanel2)
            .border(1.dp, KasetLine, shape)
            // Dekoratif: nama artis dibacakan dari judul di sebelahnya.
            .clearAndSetSemantics {},
        contentAlignment = Alignment.Center,
    ) {
        // Inisial = pengganti saat foto belum ada/gagal; foto menutupinya bila termuat.
        Text(inisial, style = Display26.copy(fontSize = 30.sp), color = KasetAccentText, maxLines = 1)
        if (!url.isNullOrBlank()) {
            AsyncImage(
                model = coilModel(context, url, upgrade = false),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
}

@Composable
private fun BarisRilisan(r: AndroidArtistRelease, onClick: () -> Unit) {
    val context = LocalContext.current
    val shape = ChamferShape(KasetSudut.Sedang)
    val jenis = if (r.kind == "single") "SINGLE" else "ALBUM"
    val keterangan = listOfNotNull(jenis, r.year?.takeIf { it.isNotBlank() }).joinToString(" · ")
    val cover = r.coverUrl?.takeIf { it.isNotBlank() }
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = MinTouchTarget)
            .clip(shape)
            .clickable(
                role = Role.Button,
                onClickLabel = I18n.p("Cari lagu dari rilisan ini", "Search this release"),
                onClick = onClick,
            )
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier
                .size(46.dp)
                .clip(shape)
                .background(KasetPanel2)
                .border(1.dp, KasetLine, shape),
            contentAlignment = Alignment.Center,
        ) {
            if (cover != null) {
                AsyncImage(
                    model = coilModel(context, cover, upgrade = false),
                    contentDescription = null,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            } else {
                Icon(KasetIcons.Note, contentDescription = null, tint = KasetInkMuted, modifier = Modifier.size(18.dp))
            }
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(
                r.title.ifBlank { "—" },
                style = Body13.copy(fontWeight = FontWeight.SemiBold),
                color = KasetInk,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Text(keterangan, style = Mono10, color = KasetInkMuted, maxLines = 1)
        }
        Icon(KasetIcons.Search, contentDescription = null, tint = KasetInkMuted, modifier = Modifier.size(16.dp))
    }
}

@Composable
private fun SedangMemuat() {
    Row(
        Modifier.padding(top = 20.dp).semantics { liveRegion = LiveRegionMode.Polite },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LoadingDot()
        Spacer(Modifier.width(10.dp))
        Text(I18n.p("MEMUAT PROFIL…", "LOADING PROFILE…"), style = Mono10, color = KasetInkMuted)
    }
}

/** Dua huruf pengganti avatar sebelum profil dari core tiba (core punya versinya sendiri). */
private fun inisialDari(nama: String): String {
    val kata = nama.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }
    return when {
        kata.isEmpty() -> "?"
        kata.size == 1 -> kata[0].take(2).uppercase()
        else -> (kata[0].take(1) + kata[1].take(1)).uppercase()
    }
}

/** "12 putaran · 1 j 5 mnt · 4 lagu di pustaka · 2 favorit · 1 offline" (hanya yang > 0). */
private fun barisStatistik(profil: AndroidArtistProfile?): String {
    val st = profil?.stats ?: return ""
    val bagian = buildList {
        if (st.plays > 0L) add("${st.plays} ${I18n.p("putaran lokal", "local plays")}")
        if (st.listenedMs > 0L) add(formatDurasiDengar(st.listenedMs))
        if (st.savedTracks > 0u) add("${st.savedTracks} ${I18n.p("lagu di pustaka", "tracks in library")}")
        if (st.favorites > 0u) add("${st.favorites} ${I18n.p("favorit", "favorites")}")
        if (st.offline > 0u) add("${st.offline} offline")
    }
    return bagian.joinToString(" · ")
}

private fun formatDurasiDengar(ms: Long): String {
    val menit = ms / 60_000L
    return when {
        menit >= 60L -> "${menit / 60L} ${I18n.p("j", "h")} ${menit % 60L} ${I18n.p("mnt", "min")}"
        menit >= 1L -> "$menit ${I18n.p("mnt", "min")}"
        else -> "<1 ${I18n.p("mnt", "min")}"
    }
}

/** YouTube kadang hanya mengirim angkanya ("4.54M") — beri satuan supaya terbaca. */
private fun labelPelanggan(mentah: String): String {
    val t = mentah.trim()
    val cumaAngka = Regex("^\\d+([.,]\\d+)?\\s*([KMB]|rb|jt)?$", RegexOption.IGNORE_CASE).matches(t)
    return if (cumaAngka) "$t ${I18n.p("subscriber", "subscribers")}" else t
}
