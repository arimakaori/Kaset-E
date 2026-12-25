package app.kaset.mobile.ui.player

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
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
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.kaset.mobile.audio.PlaybackUiState
import app.kaset.mobile.ui.Body12
import app.kaset.mobile.ui.ChamferShape
import app.kaset.mobile.ui.CoverArt
import app.kaset.mobile.ui.Display26
import app.kaset.mobile.ui.I18n
import app.kaset.mobile.ui.IconBtn
import app.kaset.mobile.ui.KasetButton
import app.kaset.mobile.ui.KasetIcons
import app.kaset.mobile.ui.KasetMotion
import app.kaset.mobile.ui.KasetSeekBar
import app.kaset.mobile.ui.KasetTextField
import app.kaset.mobile.ui.Mono10
import app.kaset.mobile.ui.Mono11
import app.kaset.mobile.ui.SegTab
import app.kaset.mobile.ui.Tampilan
import app.kaset.mobile.ui.formatTimer
import app.kaset.mobile.ui.ringkasPesanGalat
import app.kaset.mobile.ui.tactilePress
import app.kaset.mobile.ui.theme.KasetAccent
import app.kaset.mobile.ui.theme.KasetAccentInk
import app.kaset.mobile.ui.theme.KasetAccentSoft
import app.kaset.mobile.ui.theme.KasetAccentText
import app.kaset.mobile.ui.theme.KasetBg
import app.kaset.mobile.ui.theme.KasetDanger
import app.kaset.mobile.ui.theme.KasetHuruf
import app.kaset.mobile.ui.theme.KasetInk
import app.kaset.mobile.ui.theme.KasetInkMuted
import app.kaset.mobile.ui.theme.KasetLine
import app.kaset.mobile.ui.theme.KasetLineStrong
import app.kaset.mobile.ui.theme.KasetPanel
import app.kaset.mobile.ui.theme.KasetPanel2
import app.kaset.mobile.ui.theme.KasetSudut
import app.kaset.mobile.ui.theme.KasetTepi
import kotlinx.coroutines.delay

@Composable
fun WalkmanSheet(
    state: PlaybackUiState,
    liked: Boolean,
    onClose: () -> Unit,
    onToggle: () -> Unit,
    onNext: () -> Unit,
    onPrev: () -> Unit,
    onSeek: (Long) -> Unit,
    onShuffleMode: (String) -> Unit,
    onRepeat: (String) -> Unit,
    onLike: () -> Unit,
    onMenu: () -> Unit,
    onQueue: () -> Unit,
    onLyrics: () -> Unit,
    onSleep: (Long) -> Unit,
    tabAwal: String,
    onTabChange: (String) -> Unit,
    tiltEnabled: Boolean,
    onTiltToggle: () -> Unit,
    labelCover: Boolean = true,
    onLabelCoverChange: (Boolean) -> Unit = {},
    // v1.3.0: nama artis → sheet Profil Artis (default no-op: pemanggil lama tetap valid).
    onArtist: (String) -> Unit = {},
    // v1.3.0: tombol EQ di header → sheet Audio Engine.
    onAudio: () -> Unit = {},
    eqAktif: Boolean = false,
    // v1.3.1: chip status di label Dek Kaset (TAPE WARMTH, -14 LUFS, GAPLESS, …).
    indikator: List<String> = emptyList(),
) {
    val haptic = LocalHapticFeedback.current
    fun ketuk() = haptic.performHapticFeedback(HapticFeedbackType.LongPress)
    var detailGalat by remember { mutableStateOf<String?>(null) }
    var galatDitutup by remember(state.videoId, state.errorDetail) { mutableStateOf(false) }
    var sleepBuka by remember { mutableStateOf(false) }
    // Umpan balik singkat tombol acak/ulangi: pill melayang, tidak menggeser layout.
    var teksUmpan by remember { mutableStateOf("") }
    var urutanUmpan by remember { mutableIntStateOf(0) }
    var tampilUmpan by remember { mutableStateOf(false) }
    fun umpan(teks: String) {
        teksUmpan = teks
        urutanUmpan++
    }
    LaunchedEffect(urutanUmpan) {
        if (urutanUmpan > 0) {
            tampilUmpan = true
            delay(1_500)
            tampilUmpan = false
        }
    }

    Box(Modifier.fillMaxSize()) {
        // Perisai sentuh (touch-blocker): `.clickable(indication = null, onClick = {})`
        // TETAP menyerap ketukan yang tidak diambil konten (anti klik-tembus).
        // B5: lapisan SAUDARA di bawah konten + `clearAndSetSemantics {}` SEBELUM
        // `.clickable` → semantics klik perisai dibuang, isi Walkman tetap terbaca
        // TalkBack. (Di pembungkus, clearAndSetSemantics akan menyembunyikan semuanya.)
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
        Column(
            Modifier
                .fillMaxSize()
                .background(KasetBg)
                .background(
                    Brush.verticalGradient(
                        0.0f to KasetAccent.copy(alpha = if (app.kaset.mobile.ui.Tampilan.aksen) 0.08f else 0.0f),
                        0.42f to Color.Transparent,
                    ),
                )
                .statusBarsPadding()
                .navigationBarsPadding(),
        ) {
            Row(
                Modifier
                    .fillMaxWidth()
                    // vertical 2dp (dulu 6dp): IconBtn kini ≥ 48dp (B7), tinggi bar
                    // tetap 52dp supaya ruang transport di bawah tidak berkurang.
                    .padding(horizontal = 8.dp, vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconBtn(KasetIcons.ChevronDown, "Tutup pemutar", onClose, size = 40.dp)
                Spacer(Modifier.width(6.dp))
                Text("WALKMAN", style = Mono11.copy(fontWeight = FontWeight.Bold), color = KasetInk, modifier = Modifier.weight(1f))
                // Slot 48dp untuk target sentuh, bodi chip tetap ringkas.
                Box(
                    Modifier
                        .heightIn(min = 48.dp)
                        .clickable(
                            role = Role.Button,
                            onClickLabel = I18n.p("Buka Audio Engine", "Open Audio Engine"),
                            onClick = onAudio,
                        )
                        .padding(horizontal = 4.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    val eqShape = ChamferShape(KasetSudut.Sedang)
                    Box(
                        Modifier
                            .clip(eqShape)
                            .background(if (eqAktif) KasetAccentSoft else KasetPanel2)
                            .border(1.dp, if (eqAktif) KasetAccent else KasetLine, eqShape)
                            .padding(horizontal = 12.dp, vertical = 8.dp),
                    ) {
                        Text(
                            "EQ",
                            style = Mono10.copy(fontWeight = FontWeight.Bold),
                            color = if (eqAktif) KasetAccentText else KasetInkMuted,
                        )
                    }
                }
                val sleepShape = ChamferShape(KasetSudut.Sedang)
                val sleepAktif = state.sleepRemainingMs != 0L
                Box(
                    Modifier
                        .clip(sleepShape)
                        .background(if (sleepAktif) KasetAccentSoft else KasetPanel2)
                        .border(1.dp, if (sleepAktif) KasetAccent else KasetLine, sleepShape)
                        .clickable(role = Role.Button) { sleepBuka = true }
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                ) {
                    Text(
                        when {
                            state.sleepRemainingMs == -1L -> I18n.p("TIDUR · AKHIR LAGU", "SLEEP · END OF TRACK")
                            state.sleepRemainingMs > 0L -> "${I18n.p("TIDUR", "SLEEP")} ${formatTimer(state.sleepRemainingMs)}"
                            else -> "TIMER"
                        },
                        style = Mono10.copy(fontWeight = FontWeight.Bold),
                        color = if (sleepAktif) KasetAccentText else KasetInkMuted,
                    )
                }
            }
            Box(Modifier.fillMaxWidth().height(1.dp).background(KasetLine))

            Column(
                Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .padding(horizontal = KasetTepi.Layar),
            ) {
                Spacer(Modifier.height(8.dp))
                Text("MEMAINKAN DARI", style = Mono10, color = KasetInkMuted, modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.Center)
                Text(
                    if (state.total > 0) "ANTREAN" else "ANTREAN KOSONG",
                    style = Mono11.copy(fontWeight = FontWeight.Bold),
                    color = KasetAccentText,
                    modifier = Modifier.fillMaxWidth(),
                    textAlign = TextAlign.Center,
                )

                Spacer(Modifier.height(10.dp))
                var tampilan by remember {
                    mutableStateOf(if (tabAwal == "KASET") "KASET" else "COVER")
                }
                // Di tampilan kaset judul sudah tercetak di stiker: baris judul di bawah
                // panggung hanya muncul bila judul di stiker terpotong.
                var judulStikerTerpotong by remember(state.title) { mutableStateOf(false) }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center) {
                    val pillShape = ChamferShape(KasetSudut.Sedang)
                    Row(
                        Modifier
                            .clip(pillShape)
                            .background(KasetPanel2)
                            .border(1.dp, KasetLine, pillShape)
                            .padding(4.dp),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        listOf(
                            "COVER" to "COVER",
                            "KASET" to I18n.t("DekKaset", "DEK KASET"),
                        ).forEach { (id, label) ->
                            val aktif = tampilan == id
                            val tabShape = ChamferShape(KasetSudut.Kecil)
                            Box(
                                Modifier
                                    .clip(tabShape)
                                    .background(if (aktif) KasetAccent else Color.Transparent)
                                    // B5: tab tampilan WALKMAN/KASET → Role.Tab + selected.
                                    .selectable(selected = aktif, role = Role.Tab) {
                                        tampilan = id
                                        onTabChange(id)
                                    }
                                    .padding(horizontal = 16.dp, vertical = 6.dp),
                                contentAlignment = Alignment.Center,
                            ) {
                                Text(
                                    label,
                                    style = Mono10.copy(fontWeight = FontWeight.Bold),
                                    color = if (aktif) KasetAccentInk else KasetInkMuted,
                                )
                            }
                        }
                    }
                }
                if (tampilan == "KASET") {
                    Row(
                        Modifier.fillMaxWidth().padding(top = 6.dp),
                        horizontalArrangement = Arrangement.Center,
                    ) {
                        SegTab(
                            if (tiltEnabled) I18n.p("TILT: AKTIF", "TILT: ON") else I18n.p("TILT: MATI", "TILT: OFF"),
                            tiltEnabled,
                            onTiltToggle,
                            peran = Role.Switch,
                        )
                    }
                }

                Spacer(Modifier.height(8.dp))
                BoxWithConstraints(
                    Modifier
                        .weight(1f)
                        .fillMaxWidth(),
                    contentAlignment = Alignment.Center,
                ) {
                    val stageSize = minOf(maxWidth, maxHeight, 280.dp).coerceAtLeast(112.dp)
                    val artSize = (stageSize - 12.dp).coerceAtLeast(100.dp)
                    val tinggiPanggung = maxHeight
                    AnimatedContent(
                        targetState = tampilan,
                        transitionSpec = {
                            (fadeIn(KasetMotion.tweenSpec(KasetMotion.MED_MS)) +
                                scaleIn(KasetMotion.tweenSpec(KasetMotion.MED_MS), initialScale = 0.97f))
                                .togetherWith(
                                    fadeOut(KasetMotion.tweenSpec(KasetMotion.FAST_MS)) +
                                        scaleOut(KasetMotion.tweenSpec(KasetMotion.FAST_MS), targetScale = 0.97f),
                                )
                        },
                        label = "walkmanStage",
                    ) { mode ->
                        if (mode == "KASET") {
                            CassetteDeck(
                                state,
                                tiltEnabled = tiltEnabled,
                                indikator = indikator,
                                tinggiTersedia = tinggiPanggung,
                                pakaiCoverAwal = labelCover,
                                onLabelModeChange = onLabelCoverChange,
                                onJudulTerpotong = { judulStikerTerpotong = it },
                            )
                        } else {
                            val boxMod = Modifier.size(stageSize)
                            val coverContent: @Composable () -> Unit = {
                                Crossfade(
                                    targetState = state.coverUrl,
                                    animationSpec = KasetMotion.tweenSpec(KasetMotion.MED_MS),
                                    label = "walkmanCover",
                                ) { url ->
                                    // Crop letterbox 4:3 & upgrade resolusi ditangani
                                    // CoverArt, jadi tidak ada over-zoom ganda di sini.
                                    CoverArt(
                                        url,
                                        state.title,
                                        artSize,
                                        radius = 16.dp,
                                        modifier = Modifier.clipToBounds(),
                                        videoId = state.videoId,
                                    )
                                }
                            }
                            if (Tampilan.sudutCover) {
                                CornerBracket(boxMod) { coverContent() }
                            } else {
                                Box(boxMod, contentAlignment = Alignment.Center) { coverContent() }
                            }
                        }
                    }

                    androidx.compose.animation.AnimatedVisibility(
                        visible = tampilUmpan,
                        enter = fadeIn(KasetMotion.tweenSpec(KasetMotion.FAST_MS)),
                        exit = fadeOut(KasetMotion.tweenSpec(KasetMotion.FAST_MS)),
                        modifier = Modifier.align(Alignment.BottomCenter),
                    ) {
                        val pill = ChamferShape(KasetSudut.Kecil)
                        Text(
                            teksUmpan,
                            style = Mono11.copy(fontWeight = FontWeight.Bold),
                            color = KasetInk,
                            maxLines = 1,
                            modifier = Modifier
                                // TalkBack sudah membacakan status dari tombolnya.
                                .clearAndSetSemantics {}
                                .padding(bottom = 4.dp)
                                .clip(pill)
                                .background(KasetPanel.copy(alpha = 0.97f))
                                .border(1.dp, KasetLineStrong, pill)
                                .padding(horizontal = 14.dp, vertical = 8.dp),
                        )
                    }
                }

                // Banner galat punya barisnya sendiri di bawah panggung: tidak
                // menabrak bracket cover, teks selebar layar (tak terpotong).
                val galat = state.errorDetail
                if (galat != null && !galatDitutup) {
                    BannerGalat(
                        pesan = ringkasPesanGalat(galat),
                        onDetail = { detailGalat = galat },
                        onCobaLagi = {
                            ketuk()
                            onToggle()
                        },
                        onTutup = { galatDitutup = true },
                    )
                }

                Spacer(Modifier.height(10.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        if (tampilan != "KASET" || judulStikerTerpotong) {
                            Text(
                                state.title.ifBlank { "Belum ada lagu" },
                                style = Display26.copy(fontSize = KasetHuruf.Tajuk),
                                color = KasetInk,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        // v1.3.0: nama artis = tautan ke Profil Artis. Layout tidak diubah
                        // (Walkman sudah dipas ke tinggi layar); area sentuhnya diperluas
                        // ke 48dp oleh touch-target Compose, bukan oleh tinggi baris.
                        val artisBisaDibuka = state.videoId != null && state.artist.isNotBlank()
                        Text(
                            state.artist.ifBlank { "—" },
                            style = Body12.copy(
                                textDecoration = if (artisBisaDibuka) TextDecoration.Underline else null,
                            ),
                            color = KasetInkMuted,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = if (artisBisaDibuka) {
                                Modifier.clickable(
                                    role = Role.Button,
                                    onClickLabel = I18n.p("Lihat profil artis", "View artist profile"),
                                ) { onArtist(state.artist) }
                            } else {
                                Modifier
                            },
                        )
                    }
                    val heartScale = remember { Animatable(1f) }
                    LaunchedEffect(liked) {
                        if (liked && Tampilan.animasi) {
                            heartScale.animateTo(1.22f, KasetMotion.floatSpec(90))
                            heartScale.animateTo(1f, KasetMotion.floatSpec(140))
                        } else {
                            heartScale.snapTo(1f)
                        }
                    }
                    IconBtn(
                        if (liked) KasetIcons.HeartFilled else KasetIcons.HeartOutline,
                        if (liked) "Hapus dari favorit" else "Favoritkan",
                        { ketuk(); onLike() },
                        tint = if (liked) KasetDanger else KasetInkMuted,
                        size = 48.dp,
                        modifier = Modifier.graphicsLayer {
                            scaleX = heartScale.value
                            scaleY = heartScale.value
                        },
                    )
                    // Tombol tiga titik di baris judul (Fitur 4): target 48dp,
                    // konten dekoratif ikon diberi deskripsi lewat label IconBtn.
                    if (state.videoId != null) {
                        IconBtn(
                            KasetIcons.More,
                            I18n.t("AksiLagu"),
                            { ketuk(); onMenu() },
                            tint = KasetInkMuted,
                            size = 48.dp,
                            iconSize = 20.dp,
                        )
                    }
                }

                Spacer(Modifier.height(8.dp))
                KasetSeekBar(
                    state.positionMs,
                    state.durationMs,
                    onSeek,
                    // Tick halus saat seek "snap" (tap atau lepas drag).
                    onSeekFinished = { haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove) },
                    // Di tampilan kaset posisi/durasi sudah ada di LCD dek.
                    tampilWaktu = tampilan != "KASET",
                )

                Spacer(Modifier.height(6.dp))
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    // B5: toggle bersiklus → Role.Switch, label tetap, status di stateDescription.
                    TombolMode(
                        ikon = if (state.shuffleMode == "smart") KasetIcons.Sparkle else KasetIcons.Shuffle,
                        label = I18n.p("Acak", "Shuffle"),
                        aktif = state.shuffleMode != "off",
                        keadaan = when (state.shuffleMode) {
                            "smart" -> I18n.p("Pintar", "Smart")
                            "acak" -> I18n.p("Nyala", "On")
                            else -> I18n.p("Mati", "Off")
                        },
                    ) {
                        ketuk()
                        val berikut = when (state.shuffleMode) {
                            "off" -> "acak"
                            "acak" -> "smart"
                            else -> "off"
                        }
                        onShuffleMode(berikut)
                        umpan(
                            when (berikut) {
                                "acak" -> I18n.p("ACAK: NYALA", "SHUFFLE: ON")
                                "smart" -> I18n.p("ACAK: PINTAR", "SHUFFLE: SMART")
                                else -> I18n.p("ACAK: MATI", "SHUFFLE: OFF")
                            },
                        )
                    }
                    IconBtn(KasetIcons.Previous, "Lagu sebelumnya", { ketuk(); onPrev() }, size = 48.dp, iconSize = 24.dp)
                    Box(
                        Modifier
                            .tactilePress(scaleDown = 0.93f)
                            .size(60.dp)
                            .background(KasetAccent, ChamferShape(KasetSudut.Besar))
                            .clickable(role = Role.Button) { ketuk(); onToggle() },
                        contentAlignment = Alignment.Center,
                    ) {
                        AnimatedContent(
                            targetState = state.isPlaying,
                            transitionSpec = {
                                fadeIn(KasetMotion.tweenSpec(KasetMotion.FAST_MS))
                                    .togetherWith(fadeOut(KasetMotion.tweenSpec(KasetMotion.FAST_MS)))
                            },
                            label = "walkmanPlayIcon",
                        ) { playing ->
                            androidx.compose.material3.Icon(
                                if (playing) KasetIcons.Pause else KasetIcons.Play,
                                contentDescription = if (playing) "Jeda" else "Putar",
                                tint = KasetAccentInk,
                                modifier = Modifier.size(28.dp),
                            )
                        }
                    }
                    IconBtn(KasetIcons.Next, "Lagu berikutnya", { ketuk(); onNext() }, size = 48.dp, iconSize = 24.dp)
                    TombolMode(
                        ikon = KasetIcons.Repeat,
                        label = I18n.p("Ulangi", "Repeat"),
                        aktif = state.repeatMode != "off",
                        keadaan = when (state.repeatMode) {
                            "one" -> I18n.p("Satu lagu", "One track")
                            "all" -> I18n.p("Semua", "All")
                            else -> I18n.p("Mati", "Off")
                        },
                        angka = if (state.repeatMode == "one") "1" else null,
                    ) {
                        ketuk()
                        val berikut = when (state.repeatMode) {
                            "off" -> "all"
                            "all" -> "one"
                            else -> "off"
                        }
                        onRepeat(berikut)
                        umpan(
                            when (berikut) {
                                "all" -> I18n.p("ULANGI: SEMUA", "REPEAT: ALL")
                                "one" -> I18n.p("ULANGI: SATU LAGU", "REPEAT: ONE")
                                else -> I18n.p("ULANGI: MATI", "REPEAT: OFF")
                            },
                        )
                    }
                }

                Spacer(Modifier.height(10.dp))
            }

            Row(
                Modifier
                    .fillMaxWidth()
                    .background(KasetBg.copy(alpha = 0.96f))
                    .border(1.dp, KasetLine)
                    .padding(horizontal = KasetTepi.Layar, vertical = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                val btnShape = ChamferShape(KasetSudut.Sedang)
                Box(
                    Modifier
                        .weight(1f)
                        .height(48.dp)
                        .clip(btnShape)
                        .background(KasetPanel)
                        .border(1.dp, KasetLineStrong, btnShape)
                        .clickable(role = Role.Button) { ketuk(); onLyrics() },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(I18n.t("Lirik", "LIRIK"), style = Mono11.copy(fontWeight = FontWeight.Bold), color = KasetInk)
                }
                Box(
                    Modifier
                        .weight(1f)
                        .height(48.dp)
                        .clip(btnShape)
                        .background(KasetPanel)
                        .border(1.dp, KasetLineStrong, btnShape)
                        .clickable(role = Role.Button) { ketuk(); onQueue() },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(I18n.t("Antrean", "ANTREAN"), style = Mono11.copy(fontWeight = FontWeight.Bold), color = KasetInk)
                }
            }
        }
    }

    if (sleepBuka) {
        AlertDialog(
            onDismissRequest = { sleepBuka = false },
            title = { Text(I18n.p("TIMER TIDUR", "SLEEP TIMER"), style = Mono11.copy(fontWeight = FontWeight.Bold), color = KasetInk) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        SegTab(I18n.p("MATI", "OFF"), state.sleepChoiceMs == 0L, { ketuk(); onSleep(0L); sleepBuka = false })
                        SegTab("15m", state.sleepChoiceMs == 900_000L, { ketuk(); onSleep(15 * 60L); sleepBuka = false })
                        SegTab("30m", state.sleepChoiceMs == 1_800_000L, { ketuk(); onSleep(30 * 60L); sleepBuka = false })
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        SegTab("45m", state.sleepChoiceMs == 2_700_000L, { ketuk(); onSleep(45 * 60L); sleepBuka = false })
                        SegTab("60m", state.sleepChoiceMs == 3_600_000L, { ketuk(); onSleep(60 * 60L); sleepBuka = false })
                    }
                    SegTab(I18n.p("AKHIR LAGU", "END OF TRACK"), state.sleepChoiceMs == -1L, { ketuk(); onSleep(-1L); sleepBuka = false })
                    Spacer(Modifier.height(4.dp))
                    SleepClock(
                        onSet = { jam, menit ->
                            val kini = java.time.LocalDateTime.now()
                            var target = kini.withHour(jam).withMinute(menit).withSecond(0).withNano(0)
                            if (!target.isAfter(kini)) target = target.plusDays(1)
                            ketuk()
                            onSleep(java.time.Duration.between(kini, target).seconds)
                            sleepBuka = false
                        },
                    )
                }
            },
            confirmButton = {
                TextButton(onClick = { sleepBuka = false }) { Text(I18n.t("Tutup", "TUTUP")) }
            },
        )
    }

    val detail = detailGalat
    if (detail != null) {
        AlertDialog(
            onDismissRequest = { detailGalat = null },
            title = { Text("DETAIL ERROR") },
            text = {
                Column(
                    Modifier
                        .heightIn(max = 320.dp)
                        .verticalScroll(rememberScrollState()),
                ) {
                    Text(detail, style = Mono10, color = KasetInk)
                }
            },
            confirmButton = {
                TextButton(onClick = { detailGalat = null }) { Text("TUTUP") }
            },
        )
    }
}

/**
 * Tombol acak/ulangi: status terbaca dari tombolnya sendiri (mati = abu,
 * aktif = aksen berlatar chamfer, ulangi satu = badge "1" di sudut).
 */
@Composable
private fun TombolMode(
    ikon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    aktif: Boolean,
    keadaan: String,
    angka: String? = null,
    onClick: () -> Unit,
) {
    Box(Modifier.size(48.dp), contentAlignment = Alignment.Center) {
        if (aktif) {
            val bentuk = ChamferShape(KasetSudut.Kecil)
            Box(
                Modifier
                    .size(40.dp)
                    .clip(bentuk)
                    .background(KasetAccentSoft)
                    .border(1.dp, KasetAccentText.copy(alpha = 0.55f), bentuk),
            )
        }
        IconBtn(
            ikon,
            label,
            onClick,
            tint = if (aktif) KasetAccentText else KasetInkMuted,
            size = 48.dp,
            iconSize = 22.dp,
            peran = Role.Switch,
            keadaan = keadaan,
        )
        if (angka != null) {
            Box(
                Modifier
                    .align(Alignment.TopEnd)
                    .padding(top = 1.dp, end = 1.dp)
                    .background(KasetAccent, ChamferShape(KasetSudut.Kecil))
                    .padding(horizontal = 4.dp)
                    // Sudah disebut lewat stateDescription tombol.
                    .clearAndSetSemantics {},
            ) {
                Text(angka, style = Mono11.copy(fontWeight = FontWeight.Bold), color = KasetAccentInk)
            }
        }
    }
}

/** Banner galat pemutaran: pesan penuh di atas, aksi ber-target 48dp di bawah. */
@Composable
private fun BannerGalat(
    pesan: String,
    onDetail: () -> Unit,
    onCobaLagi: () -> Unit,
    onTutup: () -> Unit,
) {
    val bentuk = ChamferShape(KasetSudut.Sedang)
    Column(
        Modifier
            .fillMaxWidth()
            .padding(top = 8.dp)
            .clip(bentuk)
            .background(KasetPanel)
            .border(1.dp, KasetDanger.copy(alpha = 0.7f), bentuk)
            .padding(start = 12.dp, end = 4.dp, top = 8.dp),
    ) {
        Text(
            pesan,
            style = Mono11,
            color = KasetInk,
            maxLines = 3,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(end = 8.dp),
        )
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Box(
                Modifier
                    .heightIn(min = 48.dp)
                    .clickable(role = Role.Button, onClick = onDetail),
                contentAlignment = Alignment.CenterStart,
            ) {
                Text(
                    "DETAIL",
                    style = Mono11.copy(textDecoration = TextDecoration.Underline),
                    color = KasetInkMuted,
                )
            }
            Spacer(Modifier.weight(1f))
            Box(
                Modifier
                    .heightIn(min = 48.dp)
                    .clickable(role = Role.Button, onClick = onCobaLagi)
                    .padding(horizontal = 4.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    I18n.p("COBA LAGI", "RETRY"),
                    style = Mono11.copy(fontWeight = FontWeight.Bold),
                    color = KasetAccentInk,
                    modifier = Modifier
                        .background(KasetAccent, ChamferShape(KasetSudut.Kecil))
                        .padding(horizontal = 12.dp, vertical = 6.dp),
                )
            }
            Box(
                Modifier
                    .size(48.dp)
                    // "×" dibaca "kali" oleh TalkBack → label eksplisit.
                    .semantics { contentDescription = I18n.p("Tutup pesan galat", "Dismiss error") }
                    .clickable(role = Role.Button, onClick = onTutup),
                contentAlignment = Alignment.Center,
            ) {
                Text("×", style = Mono11.copy(fontWeight = FontWeight.Bold), color = KasetInkMuted)
            }
        }
    }
}

/** Input jam berhenti `hh:mm`; dipakai sekali untuk menghitung detik target. */
@Composable
private fun SleepClock(onSet: (Int, Int) -> Unit) {
    var teks by remember { mutableStateOf("") }
    val valid = teks.split(":").let { b ->
        val j = b.getOrNull(0)?.toIntOrNull()
        val m = b.getOrNull(1)?.toIntOrNull()
        j != null && m != null && j in 0..23 && m in 0..59
    }
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        KasetTextField(
            nilai = teks,
            onNilai = { baru ->
                teks = baru.filter { it.isDigit() || it == ':' }.take(5)
            },
            placeholder = "hh:mm",
            modifier = Modifier.width(110.dp),
            imeAction = androidx.compose.ui.text.input.ImeAction.Done,
            onIme = {
                if (valid) {
                    val b = teks.split(":")
                    onSet(b[0].toInt(), b[1].toInt())
                }
            },
        )
        KasetButton(
            "SET JAM",
            onClick = {
                if (valid) {
                    val b = teks.split(":")
                    onSet(b[0].toInt(), b[1].toInt())
                }
            },
            kecil = true,
            enabled = valid,
        )
        Text(
            if (valid) "berhenti pukul $teks" else "mis. 23:30",
            style = Mono10,
            color = KasetInkMuted,
        )
    }
}

/** Empat sudut siku aksen, pengganti radius. */
@Composable
fun CornerBracket(modifier: Modifier = Modifier, isi: @Composable () -> Unit) {
    Box(modifier, contentAlignment = Alignment.Center) {
        isi()
        Canvas(Modifier.fillMaxSize()) {
            val p = KasetAccent
            val len = 16.dp.toPx()
            val w = 2.dp.toPx()
            val ww = size.width
            val hh = size.height
            drawLine(p, androidx.compose.ui.geometry.Offset(0f, 0f), androidx.compose.ui.geometry.Offset(len, 0f), w)
            drawLine(p, androidx.compose.ui.geometry.Offset(0f, 0f), androidx.compose.ui.geometry.Offset(0f, len), w)
            drawLine(p, androidx.compose.ui.geometry.Offset(ww, 0f), androidx.compose.ui.geometry.Offset(ww - len, 0f), w)
            drawLine(p, androidx.compose.ui.geometry.Offset(ww, 0f), androidx.compose.ui.geometry.Offset(ww, len), w)
            drawLine(p, androidx.compose.ui.geometry.Offset(0f, hh), androidx.compose.ui.geometry.Offset(len, hh), w)
            drawLine(p, androidx.compose.ui.geometry.Offset(0f, hh), androidx.compose.ui.geometry.Offset(0f, hh - len), w)
            drawLine(p, androidx.compose.ui.geometry.Offset(ww, hh), androidx.compose.ui.geometry.Offset(ww - len, hh), w)
            drawLine(p, androidx.compose.ui.geometry.Offset(ww, hh), androidx.compose.ui.geometry.Offset(ww, hh - len), w)
        }
    }
}
