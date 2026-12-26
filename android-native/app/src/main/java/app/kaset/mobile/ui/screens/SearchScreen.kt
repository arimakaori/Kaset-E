package app.kaset.mobile.ui.screens

import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.kaset.mobile.audio.PlaybackUiState
import app.kaset.mobile.kasetcore.AndroidPlaylist
import app.kaset.mobile.kasetcore.AndroidTrack
import app.kaset.mobile.ui.AccentHairline
import app.kaset.mobile.ui.Body13
import app.kaset.mobile.ui.Display20
import app.kaset.mobile.ui.EmptyState
import app.kaset.mobile.ui.ErrorBanner
import app.kaset.mobile.ui.I18n
import app.kaset.mobile.ui.IconBtn
import app.kaset.mobile.ui.KasetAppModel
import app.kaset.mobile.ui.KasetButton
import app.kaset.mobile.ui.KasetChip
import app.kaset.mobile.ui.KasetIcons
import app.kaset.mobile.ui.KasetTextField
import app.kaset.mobile.ui.LepaskanFokus
import app.kaset.mobile.ui.LoadingDot
import app.kaset.mobile.ui.MinTouchTarget
import app.kaset.mobile.ui.Mono10
import app.kaset.mobile.ui.Mono11
import app.kaset.mobile.ui.PilihPlaylistDialog
import app.kaset.mobile.ui.ScreenFrame
import app.kaset.mobile.ui.SysHead
import app.kaset.mobile.ui.TrackMenuSheet
import app.kaset.mobile.ui.TrackRow
import app.kaset.mobile.ui.pasangMenu
import app.kaset.mobile.ui.theme.KasetAccentText
import app.kaset.mobile.ui.theme.KasetInk
import app.kaset.mobile.ui.theme.KasetInkMuted
import app.kaset.mobile.ui.theme.KasetLine
import app.kaset.mobile.ui.theme.KasetTepi
import kotlinx.coroutines.delay

/**
 * Pencarian — parity A5.
 *
 * Saat kolom kosong: riwayat pencarian lokal (instan, hapus per item / semua).
 * Saat mengetik: saran katalog dengan debounce 250 ms di model (job lama
 * dibatalkan, jadi respons basi tidak menimpa), lalu hasil penuh setelah
 * 450 ms. Menu ⋮ tiap lagu punya pintasan "Lagu terkait".
 */
@Composable
fun SearchScreen(
    model: KasetAppModel,
    state: PlaybackUiState,
    onOpenPlaylist: (AndroidPlaylist) -> Unit,
    onOpenRelated: (AndroidTrack) -> Unit,
) {
    var teks by remember { mutableStateOf(model.query) }
    var menuTrack by remember { mutableStateOf<AndroidTrack?>(null) }
    var pilihUntuk by remember { mutableStateOf<AndroidTrack?>(null) }

    LaunchedEffect(teks) {
        val q = teks.trim()
        if (q.length < 2) {
            model.cari("")
            model.saranCariUntuk("")
            return@LaunchedEffect
        }
        model.saranCariUntuk(q)
        delay(450)
        model.cari(q)
    }

    val kosong = teks.isBlank()

    ScreenFrame(
        header = {
            Spacer(Modifier.height(10.dp))
            AccentHairline()
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    "02 / ${I18n.t("Cari", "CARI").uppercase()}",
                    style = Display20,
                    color = KasetInk,
                    modifier = Modifier.weight(1f),
                )
                if (model.hasilCari.isNotEmpty()) {
                    Text(
                        "${model.hasilCari.size} ${I18n.p("HASIL", "RESULTS")}",
                        style = Mono10,
                        color = KasetInkMuted,
                    )
                }
            }
            Spacer(Modifier.height(12.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                KasetTextField(
                    nilai = teks,
                    onNilai = { teks = it },
                    placeholder = I18n.t("CariLagu", "Cari lagu, artis, atau album"),
                    modifier = Modifier.weight(1f),
                    onIme = { model.cariDanSimpan(teks) },
                )
                Spacer(Modifier.width(8.dp))
                KasetButton(I18n.t("Cari", "CARI"), { model.cariDanSimpan(teks) }, aksen = true)
            }
            Spacer(Modifier.height(14.dp))
        },
    ) {
        Column(Modifier.fillMaxSize().padding(horizontal = KasetTepi.Layar)) {
            val galat = model.galatCari
            if (galat != null) {
                ErrorBanner(galat)
                Spacer(Modifier.height(10.dp))
            }

            when {
                kosong -> {
                    val riwayat = model.riwayatCari.take(10)
                    if (riwayat.isEmpty()) {
                        EmptyState(
                            "SYS//STANDBY",
                            I18n.p("Ketik judul lagu atau nama artis. Riwayat pencarian akan muncul di sini.", "Type a song title or artist. Search history will appear here."),
                        )
                    } else {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            SysHead(
                                I18n.t("RiwayatPencarian", "Riwayat Pencarian"),
                                meta = "${model.riwayatCari.size}",
                                modifier = Modifier.weight(1f),
                                jarakBawah = 0.dp,
                            )
                            Box(
                                Modifier
                                    .height(MinTouchTarget)
                                    .clickable { model.hapusSemuaRiwayatCari() }
                                    .padding(start = 10.dp),
                                contentAlignment = Alignment.Center,
                            ) {
                                Text(
                                    I18n.t("HapusRiwayat", "HAPUS SEMUA"),
                                    style = Mono10.copy(fontWeight = FontWeight.Bold),
                                    color = KasetInkMuted,
                                    maxLines = 1,
                                )
                            }
                        }
                        LazyColumn(Modifier.fillMaxSize()) {
                            itemsIndexed(riwayat, key = { i, q -> "hist_${i}_${q}" }) { _, q ->
                                Row(
                                    Modifier
                                        .fillMaxWidth()
                                        .clickable {
                                            teks = q
                                            model.cariDanSimpan(q)
                                        }
                                        .padding(vertical = 2.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(
                                        q,
                                        style = Body13,
                                        color = KasetInk,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.weight(1f),
                                    )
                                    IconBtn(
                                        KasetIcons.Close,
                                        "Hapus riwayat",
                                        { model.hapusRiwayatCari(q) },
                                        tint = KasetInkMuted,
                                        size = 40.dp,
                                        iconSize = 16.dp,
                                    )
                                }
                                Spacer(Modifier.fillMaxWidth().height(1.dp).background(KasetLine))
                            }
                        }
                    }
                }

                model.sedangCari -> Row(
                    Modifier.padding(top = 24.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    LoadingDot()
                    Spacer(Modifier.width(10.dp))
                    Text("MENCARI…", style = Mono10, color = KasetInkMuted)
                }

                model.hasilCari.isNotEmpty() -> {
                    if (model.saranCari.isNotEmpty()) {
                        Text(
                            "SARAN: " + model.saranCari.take(3).joinToString(" · "),
                            style = Mono10,
                            color = KasetInkMuted,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.padding(bottom = 6.dp),
                        )
                    }
                    SysHead("Hasil Pencarian", meta = "${model.hasilCari.size} ${I18n.p("LAGU", "TRACKS")}")
                    LazyColumn(Modifier.fillMaxSize()) {
                        itemsIndexed(model.hasilCari, key = { i, t -> "res_${i}_${t.videoId}" }) { i, t ->
                            TrackRow(
                                index = i,
                                track = t,
                                aktif = state.videoId == t.videoId,
                                offline = t.videoId in model.offline.offlineIds,
                                mengunduh = t.videoId in model.offline.downloadingIds || t.videoId in model.offline.queuedDownloadIds,
                                onClick = {
                                    model.cariDanSimpan(model.query)
                                    model.putar(model.hasilCari, i)
                                },
                                modifier = Modifier.fillMaxWidth(),
                                aksi = {
                                    IconBtn(
                                        if (model.likedIds.contains(t.videoId)) KasetIcons.HeartFilled else KasetIcons.HeartOutline,
                                        "Suka",
                                        { model.toggleSuka(t) },
                                        tint = if (model.likedIds.contains(t.videoId)) KasetAccentText else KasetInkMuted,
                                        size = 34.dp,
                                        iconSize = 16.dp,
                                    )
                                    IconBtn(
                                        KasetIcons.More,
                                        I18n.t("AksiLagu"),
                                        { menuTrack = t },
                                        tint = KasetInkMuted,
                                        size = 34.dp,
                                        iconSize = 16.dp,
                                    )
                                },
                            )
                        }
                    }
                }

                model.sudahCari -> EmptyState(
                    "TIDAK ADA HASIL",
                    "Coba kata kunci lain, atau periksa koneksi.",
                )

                else -> {
                    // Mengetik tapi hasil belum tiba: tampilkan saran katalog.
                    if (model.saranCari.isNotEmpty()) {
                        SysHead(I18n.t("Saran", "Saran Katalog"), meta = "${model.saranCari.size}")
                        LazyRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
                        ) {
                            itemsIndexed(model.saranCari, key = { i, s -> "sug_${i}_${s}" }) { _, s ->
                                KasetChip(s, onClick = {
                                    teks = s
                                    model.cariDanSimpan(s)
                                })
                            }
                        }
                    } else {
                        Row(
                            Modifier.padding(top = 24.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            LoadingDot()
                            Text("MENGAMBIL…", style = Mono10, color = KasetInkMuted)
                        }
                    }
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
