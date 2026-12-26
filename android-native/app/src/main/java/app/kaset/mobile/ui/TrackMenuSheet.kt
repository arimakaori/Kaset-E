package app.kaset.mobile.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import app.kaset.mobile.kasetcore.AndroidTrack
import app.kaset.mobile.kasetcore.menuLaguAndroid
import app.kaset.mobile.ui.theme.KasetAccentText
import app.kaset.mobile.ui.theme.KasetInk
import app.kaset.mobile.ui.theme.KasetInkMuted
import app.kaset.mobile.ui.theme.KasetLine
import app.kaset.mobile.ui.theme.KasetPanel

/**
 * Menu aksi per-lagu (pengganti baris ikon padat / tombol X di pinggir).
 * Satu komponen yang sama dipakai di Cari, Beranda, Pustaka/playlist,
 * Profil Artis, dan pemutar penuh Walkman.
 *
 * Urutan, label, dan visibilitas baris (termasuk menyembunyikan "Putar
 * berikutnya" untuk lagu aktif serta status offline BELUM/MENGUNDUH/TERSIMPAN)
 * dihitung di `kaset-core` lewat `menuLaguAndroid`, jadi tidak ada daftar
 * aksi duplikat di Kotlin dan perilakunya terkunci tes Rust.
 */
@Composable
fun TrackMenuSheet(
    track: AndroidTrack,
    liked: Boolean,
    onDismiss: () -> Unit,
    onPlayNext: () -> Unit,
    onQueue: () -> Unit,
    onPlaylist: () -> Unit,
    onLike: () -> Unit,
    onRelated: (() -> Unit)? = null,
    onArtis: (() -> Unit)? = null,
    onRemoveFromPlaylist: (() -> Unit)? = null,
    offlineStatus: OfflineMenuStatus = OfflineMenuStatus.BELUM,
    onUnduh: (() -> Unit)? = null,
    onBatalUnduh: (() -> Unit)? = null,
    onHapusUnduhan: (() -> Unit)? = null,
    laguAktif: Boolean = false,
) {
    val artisAda = track.artist.isNotBlank()
    val itemMenu = remember(
        I18n.code,
        liked,
        offlineStatus,
        laguAktif,
        artisAda,
        onRelated != null,
        onArtis != null,
        onRemoveFromPlaylist != null,
        onUnduh != null,
        onBatalUnduh != null,
        onHapusUnduhan != null,
    ) {
        menuLaguAndroid(
            I18n.code,
            liked,
            offlineStatus.name,
            laguAktif,
            artisAda,
            onRelated != null,
            onArtis != null,
            onRemoveFromPlaylist != null,
            onUnduh != null,
            onBatalUnduh != null,
            onHapusUnduhan != null,
        )
    }

    Dialog(onDismissRequest = onDismiss) {
        Column(
            Modifier
                .fillMaxWidth()
                .background(KasetPanel)
                .border(1.dp, KasetLine),
        ) {
            Column(Modifier.padding(horizontal = 14.dp, vertical = 12.dp)) {
                Text(
                    track.title.ifBlank { I18n.t("Lagu") },
                    style = Body13.copy(fontWeight = FontWeight.SemiBold),
                    color = KasetInk,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(track.artist.ifBlank { "—" }, style = Mono10, color = KasetInkMuted, maxLines = 1)
            }
            Box1()
            val jalankan: (() -> Unit) -> Unit = { blok ->
                onDismiss()
                blok()
            }
            itemMenu.forEach { item ->
                val aksi: (() -> Unit)? = when (item.jenis) {
                    "putar_berikutnya" -> onPlayNext
                    "tambah_ke_antrean" -> onQueue
                    "tambah_ke_playlist" -> onPlaylist
                    "suka", "hapus_dari_suka" -> onLike
                    "unduh_offline" -> onUnduh
                    "batalkan_unduhan" -> onBatalUnduh
                    "hapus_unduhan" -> onHapusUnduhan
                    "lagu_terkait" -> onRelated
                    "lihat_artis" -> onArtis
                    "hapus_dari_playlist" -> onRemoveFromPlaylist
                    else -> null
                }
                if (aksi != null) {
                    MenuRow(
                        icon = ikonMenu(item.jenis),
                        label = item.label,
                        tint = if (item.aksen) KasetAccentText else KasetInk,
                    ) { jalankan(aksi) }
                }
            }
            Box1()
            val tutup = I18n.t("Tutup")
            Row(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = MinTouchTarget)
                    .clickable(role = Role.Button, onClick = onDismiss)
                    .semantics { contentDescription = tutup }
                    .padding(horizontal = 14.dp),
                horizontalArrangement = Arrangement.End,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(tutup, style = Mono11.copy(fontWeight = FontWeight.Bold), color = KasetInkMuted)
            }
        }
    }
}

private fun ikonMenu(jenis: String): ImageVector = when (jenis) {
    "putar_berikutnya" -> KasetIcons.Play
    "tambah_ke_antrean" -> KasetIcons.Queue
    "tambah_ke_playlist" -> KasetIcons.Plus
    "suka" -> KasetIcons.HeartOutline
    "hapus_dari_suka" -> KasetIcons.HeartFilled
    "unduh_offline", "batalkan_unduhan", "hapus_unduhan" -> KasetIcons.Download
    "lagu_terkait" -> KasetIcons.Search
    "lihat_artis" -> KasetIcons.User
    "hapus_dari_playlist" -> KasetIcons.Close
    else -> KasetIcons.More
}

@Composable
private fun MenuRow(icon: ImageVector, label: String, tint: Color = KasetInk, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            // Target sentuh ≥ 48dp (B7): padding 13dp + ikon 18dp = 44dp saja.
            .heightIn(min = MinTouchTarget)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label }
            .padding(horizontal = 14.dp, vertical = 13.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Ikon dekoratif: label baris sudah dibacakan dari contentDescription.
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.width(18.dp).height(18.dp))
        Spacer(Modifier.width(12.dp))
        Text(label, style = Body13, color = KasetInk)
    }
}

@Composable
private fun Box1() {
    androidx.compose.foundation.layout.Box(Modifier.fillMaxWidth().height(1.dp).background(KasetLine))
}

/** Status offline sebuah lagu untuk menu aksi. */
enum class OfflineMenuStatus { BELUM, MENGUNDUH, TERSIMPAN }
