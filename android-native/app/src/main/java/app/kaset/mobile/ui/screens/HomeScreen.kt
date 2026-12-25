package app.kaset.mobile.ui.screens

import androidx.compose.animation.core.Animatable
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.kaset.mobile.audio.PlaybackUiState
import app.kaset.mobile.kasetcore.AndroidPlaylist
import app.kaset.mobile.kasetcore.AndroidTrack
import app.kaset.mobile.ui.AccentHairline
import app.kaset.mobile.ui.Body12
import app.kaset.mobile.ui.Body13
import app.kaset.mobile.ui.ChamferShape
import app.kaset.mobile.ui.CoverArt
import app.kaset.mobile.ui.Display20
import app.kaset.mobile.ui.Display26
import app.kaset.mobile.ui.EmptyState
import app.kaset.mobile.ui.I18n
import app.kaset.mobile.ui.IconBtn
import app.kaset.mobile.ui.KasetAppModel
import app.kaset.mobile.ui.KasetButton
import app.kaset.mobile.ui.KasetChip
import app.kaset.mobile.ui.KasetIcons
import app.kaset.mobile.ui.KasetMotion
import app.kaset.mobile.ui.LepaskanFokus
import app.kaset.mobile.ui.Mono10
import app.kaset.mobile.ui.Mono11
import app.kaset.mobile.ui.PilihPlaylistDialog
import app.kaset.mobile.ui.PlaylistArt
import app.kaset.mobile.ui.ScreenFrame
import app.kaset.mobile.ui.SysHead
import app.kaset.mobile.ui.Tampilan
import app.kaset.mobile.ui.TrackMenuSheet
import app.kaset.mobile.ui.TrackRow
import app.kaset.mobile.ui.labelModeCover
import app.kaset.mobile.ui.pasangMenu
import app.kaset.mobile.ui.tactilePress
import app.kaset.mobile.ui.theme.KasetAccent
import app.kaset.mobile.ui.theme.KasetAccentInk
import app.kaset.mobile.ui.theme.KasetAccentSoft
import app.kaset.mobile.ui.theme.KasetAccentText
import app.kaset.mobile.ui.theme.KasetHuruf
import app.kaset.mobile.ui.theme.KasetInk
import app.kaset.mobile.ui.theme.KasetInkDim
import app.kaset.mobile.ui.theme.KasetInkMuted
import app.kaset.mobile.ui.theme.KasetLine
import app.kaset.mobile.ui.theme.KasetPanel
import app.kaset.mobile.ui.theme.KasetSudut
import app.kaset.mobile.ui.theme.KasetTepi

@Composable
fun HomeScreen(
    model: KasetAppModel,
    state: PlaybackUiState,
    onOpenPlaylist: (AndroidPlaylist) -> Unit,
    onOpenPlayer: () -> Unit,
    onGoLibrary: () -> Unit,
    onOpenRelated: (AndroidTrack) -> Unit,
) {
    val context = LocalContext.current
    var menuTrack by remember { mutableStateOf<AndroidTrack?>(null) }
    var pilihUntuk by remember { mutableStateOf<AndroidTrack?>(null) }
    var showProfileSheet by remember { mutableStateOf(false) }
    var rewardsTick by remember { mutableStateOf(0) }
    val profileRewards = remember(rewardsTick, model.auth?.email) {
        app.kaset.mobile.ui.loadAndroidProfileRewards(context, model.auth?.email)
    }

    val login = model.auth?.loggedIn == true
    val sumber = model.recents

    ScreenFrame(
        header = {
            Spacer(Modifier.height(10.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                val initials = (model.profil?.name ?: "K")
                    .split(" ")
                    .mapNotNull { it.firstOrNull()?.uppercaseChar() }
                    .take(2)
                    .joinToString("")
                    .ifBlank { "K" }
                app.kaset.mobile.ui.AvatarWithBorder(
                    initials = initials,
                    equippedBorder = profileRewards.equippedBorder,
                    size = 52.dp,
                    photoUrl = model.profil?.avatarUrl,
                    animated = true,
                    modifier = Modifier.clickable { showProfileSheet = true },
                )
                Spacer(Modifier.width(10.dp))
                Column(Modifier.weight(1f)) {
                    Text("KASET", style = Display20.copy(fontSize = KasetHuruf.Sub, letterSpacing = 1.sp), color = KasetInk)
                    Text(
                        when {
                            login -> I18n.p("Tersinkron · ${model.playlists.size} playlist lokal", "Synced · ${model.playlists.size} local playlists")
                            else -> I18n.p("Offline · ${model.playlists.size} playlist lokal", "Offline · ${model.playlists.size} local playlists")
                        },
                        style = Mono10,
                        color = KasetInkMuted,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                val btnShape = ChamferShape(KasetSudut.Sedang)
                Box(
                    Modifier
                        .size(40.dp)
                        .clip(btnShape)
                        .background(KasetPanel)
                        .border(1.dp, KasetLine, btnShape),
                    contentAlignment = Alignment.Center,
                ) {
                    IconBtn(KasetIcons.Queue, "Antrean", onOpenPlayer, tint = KasetInkMuted, size = 40.dp, iconSize = 18.dp)
                }
            }
            Spacer(Modifier.height(12.dp))
        },
    ) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = KasetTepi.Layar),
        ) {
            val rilis = model.pembaruan
            if (rilis != null && rilis.available && app.kaset.mobile.ui.isNewerSemver(rilis.latestVersion, model.versiApp)) {
                val ringkasan = app.kaset.mobile.ui.cleanReleaseNotes(rilis.notes)
                Column(
                    Modifier
                        .fillMaxWidth()
                        .background(KasetPanel)
                        .border(1.dp, KasetAccent, ChamferShape(KasetSudut.Kecil))
                        .padding(10.dp),
                ) {
                    Text("UPDATE ${rilis.latestVersion} · ANDROID", style = Mono10.copy(fontWeight = FontWeight.Bold), color = KasetAccentText)
                    if (ringkasan.isNotBlank()) {
                        Text(
                            ringkasan,
                            style = Body12,
                            color = KasetInkMuted,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Text(
                        "SHA-256: ${if (rilis.checksumAvailable) "TERSEDIA" else "TIDAK ADA"}",
                        style = Mono10,
                        color = KasetInkMuted,
                    )
                    Spacer(Modifier.height(6.dp))
                    KasetButton("BUKA RILIS", {
                        runCatching {
                            context.startActivity(
                                android.content.Intent(
                                    android.content.Intent.ACTION_VIEW,
                                    android.net.Uri.parse(rilis.releaseUrl),
                                ),
                            )
                        }
                    }, kecil = true, aksen = true)
                }
                Spacer(Modifier.height(12.dp))
            }
            val sapaan = model.profil?.name?.takeIf { it.isNotBlank() }?.let { nama ->
                I18n.p("Selamat Mendengar, $nama", "Good Session, $nama")
            } ?: I18n.p("Selamat Mendengar.", "Happy Listening.")
            AccentHairline()
            Text(sapaan, style = Display26, color = KasetInk)
            Spacer(Modifier.height(4.dp))
            Text(
                if (login) {
                    I18n.p("Siap lanjutkan sesi mendengarmu hari ini.", "Ready to pick up your listening session.")
                } else {
                    I18n.p("Pustaka & riwayat tersimpan aman di perangkat.", "Library & history saved locally on-device.")
                },
                style = Body13,
                color = KasetInkMuted,
            )
            Spacer(Modifier.height(14.dp))

            val seasonalEvent = remember(model.recents.size, model.playlists.size, rewardsTick) {
                app.kaset.mobile.ui.resolveLocalSeasonalEventUi(
                    context = context,
                    recentTracksCount = model.recents.size,
                    hasPlaylistOrLike = model.playlists.isNotEmpty(),
                )
            }
            if (seasonalEvent != null) {
                app.kaset.mobile.ui.SeasonalEventCard(
                    event = seasonalEvent,
                    modifier = Modifier.clickable { showProfileSheet = true },
                )
                Spacer(Modifier.height(14.dp))
            }
            if (showProfileSheet) {
                app.kaset.mobile.ui.ProfileSettingsSheetHost(
                    model = model,
                    onDismiss = { showProfileSheet = false },
                    onRewardsChanged = { rewardsTick++ },
                )
            }

            // Quick Resume 2x2 Grid (1:1 mockup)
            val quickPlaylists = model.playlists.take(3)
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                    val p0 = quickPlaylists.getOrNull(0)
                    if (p0 != null) {
                        QuickResumeTile(
                            judul = p0.name,
                            sub = "${p0.trackCount} ${I18n.p("lagu", "tracks")}",
                            onClick = { onOpenPlaylist(p0) },
                            modifier = Modifier.weight(1f),
                        ) { PlaylistArt(p0, 44.dp) }
                    }
                    val p1 = quickPlaylists.getOrNull(1)
                    if (p1 != null) {
                        QuickResumeTile(
                            judul = p1.name,
                            sub = "${p1.trackCount} ${I18n.p("lagu", "tracks")}",
                            onClick = { onOpenPlaylist(p1) },
                            modifier = Modifier.weight(1f),
                        ) { PlaylistArt(p1, 44.dp) }
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                    val p2 = quickPlaylists.getOrNull(2)
                    if (p2 != null) {
                        QuickResumeTile(
                            judul = p2.name,
                            sub = "${p2.trackCount} ${I18n.p("lagu", "tracks")}",
                            onClick = { onOpenPlaylist(p2) },
                            modifier = Modifier.weight(1f),
                        ) { PlaylistArt(p2, 44.dp) }
                    }
                    QuickResumeTile(
                        judul = I18n.p("Lagu Disukai", "Liked Songs"),
                        sub = "${model.likedTracks.size} ${I18n.p("lagu", "tracks")}",
                        onClick = onGoLibrary,
                        modifier = Modifier.weight(1f),
                    ) {
                        CoverArt(model.likedTracks.firstOrNull()?.coverUrl, "Liked", 44.dp, radius = 9.dp)
                    }
                }
            }

            Spacer(Modifier.height(22.dp))
            LaunchedEffect(Unit) { model.muatSaranHome() }
            if (model.saranHome.isNotEmpty()) {
                SysHead(I18n.t("Rekomendasi", "Saran Untukmu"), nomor = "01", meta = "${model.saranHome.size} ${I18n.p("LAGU", "TRACKS")}")
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    model.saranHome.take(6).forEachIndexed { i, t ->
                        val isLiked = model.likedIds.contains(t.videoId)
                        val heartScale = remember(t.videoId) { Animatable(1f) }
                        LaunchedEffect(isLiked) {
                            if (Tampilan.animasi && isLiked) {
                                heartScale.snapTo(1f)
                                heartScale.animateTo(1.22f, KasetMotion.tweenSpec(90))
                                heartScale.animateTo(1f, KasetMotion.tweenSpec(KasetMotion.FAST_MS))
                            } else {
                                heartScale.snapTo(1f)
                            }
                        }
                        TrackRow(
                            index = i,
                            track = t,
                            aktif = state.videoId == t.videoId,
                            isPlaying = state.isPlaying,
                            onClick = { model.putar(model.saranHome, i) },
                                offline = t.videoId in model.offline.offlineIds,
                                mengunduh = t.videoId in model.offline.downloadingIds || t.videoId in model.offline.queuedDownloadIds,

                            modifier = Modifier.fillMaxWidth(),
                            aksi = {
                                Box(Modifier.graphicsLayer { scaleX = heartScale.value; scaleY = heartScale.value }) {
                                    IconBtn(
                                        if (isLiked) KasetIcons.HeartFilled else KasetIcons.HeartOutline,
                                        "Suka",
                                        { model.toggleSuka(t) },
                                        tint = if (isLiked) KasetAccentText else KasetInkMuted,
                                        size = 40.dp,
                                        iconSize = 16.dp,
                                    )
                                }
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
                Spacer(Modifier.height(20.dp))
            }

            SysHead(I18n.t("Terbaru", "Baru Diputar"), nomor = "02", meta = I18n.p("GESER →", "SCROLL →"))
            if (sumber.isEmpty()) {
                EmptyState(I18n.p("BELUM ADA RIWAYAT", "NO HISTORY YET"), I18n.p("Lagu yang kamu putar akan tercatat di sini.", "Tracks you play will appear here."))
            } else {
                LazyRow(
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    itemsIndexed(sumber.take(10), key = { i, t -> "home_rec_${i}_${t.videoId}" }) { i, t ->
                        Column(
                            Modifier
                                .width(122.dp)
                                .clickable { model.putar(sumber, i) },
                        ) {
                            CoverArt(t.coverUrl, t.title, 122.dp, radius = 13.dp, videoId = t.videoId)
                            Spacer(Modifier.height(8.dp))
                            Text(
                                t.title,
                                style = Body13.copy(fontWeight = FontWeight.SemiBold),
                                color = if (state.videoId == t.videoId) KasetAccentText else KasetInk,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                t.artist.ifBlank { "—" },
                                style = Body12.copy(fontSize = KasetHuruf.Label),
                                color = KasetInkMuted,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }

            Spacer(Modifier.height(24.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) { SysHead(I18n.p("Playlist Lokal", "Local Playlists"), nomor = "02") }
                KasetChip(I18n.p("SEMUA", "ALL"), onGoLibrary)
            }
            if (model.playlists.isEmpty()) {
                EmptyState(I18n.p("BELUM ADA PLAYLIST", "NO PLAYLISTS YET"), I18n.p("Buat playlist pertamamu di tab Pustaka.", "Create your first playlist in the Library tab."))
            } else {
                model.playlists.take(4).forEach { pl ->
                    PlaylistCard(pl, onOpen = { onOpenPlaylist(pl) })
                }
            }

            Spacer(Modifier.height(24.dp))
            SysHead(I18n.p("Lagu Disukai", "Liked Tracks"), nomor = "03", meta = "${model.likedTracks.size} ${I18n.p("LAGU", "TRACKS")}")
            if (model.likedTracks.isEmpty()) {
                EmptyState(I18n.p("BELUM ADA FAVORIT", "NO FAVORITES YET"), I18n.p("Tekuk hati pada lagu untuk menyimpannya di sini.", "Tap the heart on a track to save it here."))
            } else {
                model.likedTracks.take(6).forEachIndexed { i, t ->
                    TrackRow(
                        index = i,
                        track = t,
                        aktif = state.videoId == t.videoId,
                        isPlaying = state.isPlaying,
                        onClick = { model.putar(model.likedTracks, i) },
                                offline = t.videoId in model.offline.offlineIds,
                                mengunduh = t.videoId in model.offline.downloadingIds || t.videoId in model.offline.queuedDownloadIds,

                    )
                }
            }
            Spacer(Modifier.height(28.dp))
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
            onRelated = { onOpenRelated(menu) },
            onArtis = { model.bukaArtis(menu.artist) },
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
private fun QuickResumeTile(
    judul: String,
    sub: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    art: @Composable () -> Unit,
) {
    val shape = ChamferShape(KasetSudut.Sedang)
    Row(
        modifier = modifier
            .tactilePress()
            .clip(shape)
            .background(KasetPanel)
            .border(1.dp, KasetLine, shape)
            .clickable(onClick = onClick)
            .padding(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(44.dp).clip(ChamferShape(KasetSudut.Kecil))) { art() }
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Text(
                judul,
                style = Body13.copy(fontWeight = FontWeight.SemiBold),
                color = KasetInk,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                sub,
                style = Mono10,
                color = KasetInkMuted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
fun PlaylistCard(pl: AndroidPlaylist, onOpen: () -> Unit, onPlay: (() -> Unit)? = null) {
    val shape = ChamferShape(KasetSudut.Besar)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 4.dp)
            .clip(shape)
            .background(KasetPanel)
            .border(1.dp, KasetLine, shape)
            .clickable(onClick = onOpen)
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        PlaylistArt(pl, 50.dp)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(pl.name, style = Body13.copy(fontSize = KasetHuruf.Sub, fontWeight = FontWeight.SemiBold), color = KasetInk, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Spacer(Modifier.height(2.dp))
            Text(
                "${pl.trackCount} ${I18n.p("LAGU", "TRACKS")} · ${labelModeCover(pl.coverMode)}",
                style = Mono10,
                color = KasetInkMuted,
            )
        }
        if (onPlay != null) {
            IconBtn(KasetIcons.Play, "Putar ${pl.name}", onPlay, tint = KasetAccentText, size = 40.dp, iconSize = 16.dp)
        } else {
            Text("›", style = Display26, color = KasetInkDim)
        }
    }
}
