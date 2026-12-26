package app.kaset.mobile.ui.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.kaset.mobile.audio.PlaybackUiState
import app.kaset.mobile.data.RecapCardExporter
import app.kaset.mobile.data.StatsCardExporter
import app.kaset.mobile.data.bacaTeks
import app.kaset.mobile.kasetcore.AndroidListeningStats
import app.kaset.mobile.kasetcore.AndroidStatsPng
import app.kaset.mobile.kasetcore.AndroidTopTrack
import app.kaset.mobile.kasetcore.AndroidTrack
import app.kaset.mobile.kasetcore.MonthlyRecapDto
import app.kaset.mobile.kasetcore.RecapRemoteConfigDto
import app.kaset.mobile.ui.AccentHairline
import app.kaset.mobile.ui.Body12
import app.kaset.mobile.ui.Body13
import app.kaset.mobile.ui.ChamferShape
import app.kaset.mobile.ui.Display20
import app.kaset.mobile.ui.Display26
import app.kaset.mobile.ui.ErrorBanner
import app.kaset.mobile.ui.I18n
import app.kaset.mobile.ui.KasetAppModel
import app.kaset.mobile.ui.KasetButton
import app.kaset.mobile.ui.KasetChip
import app.kaset.mobile.ui.KasetMotion
import app.kaset.mobile.ui.KasetSnackbarHost
import app.kaset.mobile.ui.Mono10
import app.kaset.mobile.ui.Mono11
import app.kaset.mobile.ui.PanelBox
import app.kaset.mobile.ui.ScreenFrame
import app.kaset.mobile.ui.SegTab
import app.kaset.mobile.ui.SysHead
import app.kaset.mobile.ui.theme.KasetAccent
import app.kaset.mobile.ui.theme.KasetAccentText
import app.kaset.mobile.ui.theme.KasetBg
import app.kaset.mobile.ui.theme.KasetDanger
import app.kaset.mobile.ui.theme.KasetHuruf
import app.kaset.mobile.ui.theme.KasetInk
import app.kaset.mobile.ui.theme.KasetInkMuted
import app.kaset.mobile.ui.theme.KasetLine
import app.kaset.mobile.ui.theme.KasetPanel
import app.kaset.mobile.ui.theme.KasetPanel2
import app.kaset.mobile.ui.theme.KasetPanel3
import app.kaset.mobile.ui.theme.KasetSegFill
import app.kaset.mobile.ui.theme.KasetSudut
import app.kaset.mobile.ui.theme.KasetTepi
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlinx.coroutines.launch

@Composable
fun StatsScreen(model: KasetAppModel, state: PlaybackUiState) {
    val context = LocalContext.current
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    var konfirmReset by remember { mutableStateOf(false) }
    var modeArsip by remember { mutableStateOf(false) }
    val snackbar = remember { SnackbarHostState() }

    LaunchedEffect(Unit) {
        model.muatStatistik()
    }

    val ekspor = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        model.eksporStatistik { hasil ->
            hasil.onSuccess { isi ->
                scope.launch {
                    runCatching {
                        withContextIo { context.contentResolver.openOutputStream(uri)?.use { it.write(isi.toByteArray()) } }
                    }.onSuccess { model.laporPesan("Statistik diekspor") }
                        .onFailure { model.laporGalat(it.message ?: "gagal menulis berkas") }
                }
            }.onFailure { model.laporGalat(model.pesanError(it)) }
        }
    }
    val impor = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        bacaTeks(context, uri)
            .onSuccess { teks ->
                model.imporStatistik(teks) {
                    it.onSuccess { n -> model.laporPesan("$n catatan putar diimpor") }
                        .onFailure { e -> model.laporGalat(model.pesanError(e)) }
                }
            }
            .onFailure { model.laporGalat(it.message ?: "berkas tidak bisa dibaca") }
    }

    fun bagikanStatistik(png: AndroidStatsPng) {
        StatsCardExporter.share(
            context = context,
            fileName = png.fileName,
            bytes = png.bytes,
            chooserTitle = I18n.t("StatGambarBagikan", "Bagikan gambar statistik"),
        ).onFailure {
            model.laporGalat(it.message ?: I18n.t("StatGambarGagalBagikan", "Gagal membagikan gambar statistik"))
        }
    }

    Box(Modifier.fillMaxSize()) {
    ScreenFrame(
        header = {
            Spacer(Modifier.height(10.dp))
            AccentHairline()
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    "04 / ${I18n.t("Statistik", "STATISTIK").uppercase()}",
                    style = app.kaset.mobile.ui.Display20,
                    color = KasetInk,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Spacer(Modifier.width(8.dp))
                SegTab(
                    I18n.p("ARSIP PITA", "TAPE ARCHIVE"),
                    modeArsip,
                    onClick = { modeArsip = !modeArsip },
                    peran = Role.Switch,
                )
            }
            Spacer(Modifier.height(10.dp))
        },
    ) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = KasetTepi.Layar),
        ) {
            val pesan = model.pesanAksi
            if (pesan != null) {
                Row(
                    Modifier
                        .fillMaxWidth()
                        .background(KasetPanel)
                        .border(1.dp, KasetAccent.copy(alpha = 0.5f))
                        .padding(start = 12.dp, top = 4.dp, bottom = 4.dp, end = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(pesan, style = Mono10, color = KasetAccentText, modifier = Modifier.weight(1f))
                    app.kaset.mobile.ui.IconBtn(
                        app.kaset.mobile.ui.KasetIcons.Close,
                        "Tutup pesan",
                        { model.bersihkanPesanAksi() },
                        tint = KasetInkMuted,
                        size = 40.dp,
                        iconSize = 14.dp,
                    )
                }
                Spacer(Modifier.height(8.dp))
            }
            val galat = model.galatAksi
            if (galat != null) {
                ErrorBanner(galat, onDismiss = { model.bersihkanGalatAksi() })
                Spacer(Modifier.height(8.dp))
            }

            val cfg = model.recapRemoteConfig
            if (cfg != null && cfg.bannerEnabled && (model.bulanArsip.isNotEmpty() || cfg.featuredMonth != null)) {
                val targetBulan = cfg.featuredMonth?.takeIf { model.bulanArsip.contains(it) }
                    ?: model.bulanArsip.firstOrNull()
                RecapRemoteBanner(
                    cfg = cfg,
                    targetBulan = targetBulan,
                    onOpen = {
                        if (targetBulan != null) model.pilihBulanArsip(targetBulan)
                        modeArsip = true
                    },
                )
                Spacer(Modifier.height(10.dp))
            }

            val st = model.stats
            // Lima rentang selalu muat selebar layar; lebar mengikuti panjang label.
            val rentang = listOf(
                "today" to I18n.t("HariIni", "HARI INI"),
                "week" to I18n.t("Minggu", "MINGGU"),
                "month" to I18n.t("Bulan", "BULAN"),
                "year" to I18n.t("Tahun", "TAHUN"),
                "all" to I18n.t("Semua", "SEMUA"),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.fillMaxWidth()) {
                rentang.forEach { (kode, label) ->
                    SegTab(
                        label,
                        !modeArsip && model.statsRentang == kode,
                        onClick = { modeArsip = false; model.muatStatistik(kode) },
                        modifier = Modifier.weight(label.length + 2f),
                        padatSamping = 4.dp,
                    )
                }
            }
            Spacer(Modifier.height(14.dp))

            if (modeArsip) {
                MonthlyRecapSection(model)
            } else if (st == null) {
                Text(if (model.sibukStats) I18n.t("Memuat", "MEMUAT…") else "—", style = Mono10, color = KasetInkMuted)
            } else {
                KpiGrid(st)
                Spacer(Modifier.height(18.dp))
                SysHead(I18n.t("Heatmap", "HEATMAP 12 MINGGU"), nomor = "01")
                Panel {
                    Heatmap(st)
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "TOTAL ${fmtDur(st.totalMs)} · " + I18n.p(
                            "${st.heatmap.count { it.totalMs > 0 }} hari aktif",
                            "${st.heatmap.count { it.totalMs > 0 }} active days",
                        ),
                        style = Mono10,
                        color = KasetInkMuted,
                    )
                }
                Spacer(Modifier.height(18.dp))
                SysHead(I18n.t("JamSibuk", "AKTIVITAS PER JAM"), nomor = "02")
                Panel { JamBars(st) }

                Spacer(Modifier.height(18.dp))
                SysHead(I18n.t("LaguTeratas", "TOP LAGU"), nomor = "03")
                st.topLagu.take(5).forEachIndexed { i, l ->
                    TopTrackRow(i + 1, l) { putarDariTop(model, l) }
                }
                if (st.topLagu.isEmpty()) Text("Belum ada data.", style = Body12, color = KasetInkMuted)

                Spacer(Modifier.height(18.dp))
                SysHead(I18n.t("ArtisTeratas", "TOP ARTIS"), nomor = "04")
                st.topArtis.take(5).forEachIndexed { i, a ->
                    Row(Modifier.fillMaxWidth().padding(vertical = 7.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text("${i + 1}".padStart(2, '0'), style = Mono10, color = KasetAccentText, modifier = Modifier.width(26.dp))
                        Column(Modifier.weight(1f)) {
                            Text(a.artist, style = Body13.copy(fontWeight = FontWeight.SemiBold), color = KasetInk, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text("${a.putaran} putaran · ${a.jumlahLagu} lagu", style = Mono10, color = KasetInkMuted)
                        }
                        Text(fmtDur(a.totalMs), style = Mono10, color = KasetInkMuted)
                    }
                }
            }

            if (!modeArsip) {
                Spacer(Modifier.height(18.dp))
                KasetButton(
                    I18n.t("UnduhGambar", "UNDUH GAMBAR"),
                    onClick = {
                        model.eksporStatistikPng { hasil ->
                            hasil.onSuccess { png ->
                                scope.launch {
                                    val simpan = withContextIo {
                                        StatsCardExporter.simpanKeGaleri(context, png.fileName, png.bytes)
                                    }
                                    val pesan = if (simpan.isSuccess) {
                                        model.pesanStatistikTersimpan(png.fileName)
                                    } else {
                                        model.pesanStatistikGagalSimpan(simpan.exceptionOrNull()?.message ?: "")
                                    }
                                    snackbar.currentSnackbarData?.dismiss()
                                    val aksi = snackbar.showSnackbar(
                                        message = pesan,
                                        actionLabel = I18n.t("StatGambarBagikanAksi", "BAGIKAN"),
                                        duration = SnackbarDuration.Long,
                                    )
                                    if (aksi == SnackbarResult.ActionPerformed) bagikanStatistik(png)
                                }
                            }.onFailure { model.laporGalat(model.pesanError(it)) }
                        }
                    },
                    kecil = true,
                    aksen = true,
                )
            }

            Spacer(Modifier.height(18.dp))
            SysHead(I18n.t("DataBackup", "STATISTIK"), nomor = "05", meta = "JSON")
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                KasetButton("EKSPOR", { ekspor.launch("kaset-statistik.json") }, kecil = true)
                KasetButton("IMPOR", { impor.launch(arrayOf("application/json", "text/*", "*/*")) }, kecil = true)
                KasetButton(I18n.p("ATUR ULANG", "RESET"), { konfirmReset = true }, kecil = true)
            }
            Spacer(Modifier.height(28.dp))
        }
    }

    KasetSnackbarHost(
        snackbar,
        Modifier
            .align(Alignment.BottomCenter)
            .navigationBarsPadding()
            .padding(bottom = 72.dp),
    )
    }

    if (konfirmReset) {
        AlertDialog(
            onDismissRequest = { konfirmReset = false },
            title = { Text("Atur ulang statistik?") },
            text = { Text("Seluruh riwayat mendengar di perangkat ini dihapus permanen.") },
            confirmButton = {
                TextButton(onClick = {
                    konfirmReset = false
                    model.resetStatistik()
                }) { Text("HAPUS", color = KasetDanger) }
            },
            dismissButton = { TextButton(onClick = { konfirmReset = false }) { Text("BATAL") } },
        )
    }
}

private fun putarDariTop(model: KasetAppModel, l: AndroidTopTrack) {
    model.putarSekarang(
        AndroidTrack(
            videoId = l.videoId,
            title = l.title,
            artist = l.artist,
            album = null,
            durationMs = null,
            coverKey = "v:${l.videoId}",
            coverUrl = "https://i.ytimg.com/vi/${l.videoId}/hqdefault.jpg",
        ),
    )
}

@Composable
private fun KpiGrid(st: AndroidListeningStats) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
            Kpi("WAKTU", fmtDur(st.totalMs), Modifier.weight(1f))
            Kpi("PUTAR", "${st.totalPutaran}", Modifier.weight(1f))
            Kpi("LAGU", "${st.laguUnik}", Modifier.weight(1f))
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
            Kpi("ARTIS", "${st.artisUnik}", Modifier.weight(1f))
            Kpi("STREAK", I18n.p("${st.streakHari} hari", "${st.streakHari} days"), Modifier.weight(1f))
            Kpi("RATA/HARI", fmtDur(st.rataHarianMs), Modifier.weight(1f))
        }
        Text(
            I18n.p("HARI TERAKTIF", "MOST ACTIVE DAY") + " · " + (st.hariTeraktif?.let { fmtTanggal(it) } ?: "—"),
            style = Mono10,
            color = KasetAccentText,
        )
    }
}

@Composable
private fun Kpi(label: String, nilai: String, modifier: Modifier = Modifier) {
    val shape = ChamferShape(KasetSudut.Besar)
    Column(
        modifier
            .clip(shape)
            .background(KasetPanel)
            .border(1.dp, KasetLine, shape)
            .padding(12.dp),
    ) {
        Text(label, style = Mono10, color = KasetInkMuted, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Spacer(Modifier.height(4.dp))
        Text(nilai, style = Display20, color = KasetInk, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun Heatmap(st: AndroidListeningStats) {
    // Kolom = minggu kalender Senin–Minggu, kolom terakhir = minggu ini.
    // Data dipetakan lewat tanggalnya: hari tanpa putaran tetap jadi sel kosong.
    val hariIni = LocalDate.now()
    val awal = hariIni.minusDays((hariIni.dayOfWeek.value - 1).toLong()).minusWeeks((MINGGU_HEATMAP - 1).toLong())
    val perTanggal = st.heatmap.associate { it.tanggal to it.totalMs }
    val max = st.heatmap.maxOfOrNull { it.totalMs }?.coerceAtLeast(1) ?: 1
    val hariAktif = (0 until MINGGU_HEATMAP * 7).count { i ->
        (perTanggal[awal.plusDays(i.toLong()).toString()] ?: 0L) > 0L
    }
    val keterangan = I18n.p(
        "Heatmap $MINGGU_HEATMAP minggu, $hariAktif hari ada putaran",
        "$MINGGU_HEATMAP week heatmap, $hariAktif days with plays",
    )
    val labelHari = if (I18n.code == "en") {
        listOf("MON", "", "WED", "", "FRI", "", "SUN")
    } else {
        listOf("SEN", "", "RAB", "", "JUM", "", "MIN")
    }
    val tinggiSel = 14.dp
    val celahSel = 3.dp
    Row(
        Modifier
            .fillMaxWidth()
            .height(tinggiSel * 7 + celahSel * 6)
            .clearAndSetSemantics { contentDescription = keterangan },
    ) {
        Column(Modifier.width(28.dp), verticalArrangement = Arrangement.spacedBy(celahSel)) {
            labelHari.forEach { label ->
                Box(Modifier.height(tinggiSel), contentAlignment = Alignment.CenterStart) {
                    Text(label, style = Mono10.copy(lineHeight = KasetHuruf.Label), color = KasetInkMuted, maxLines = 1)
                }
            }
        }
        Spacer(Modifier.width(6.dp))
        Canvas(Modifier.weight(1f).fillMaxHeight()) {
            val celah = celahSel.toPx()
            val w = (size.width - celah * (MINGGU_HEATMAP - 1)) / MINGGU_HEATMAP
            val h = tinggiSel.toPx()
            for (c in 0 until MINGGU_HEATMAP) {
                for (r in 0 until 7) {
                    val tanggal = awal.plusDays((c * 7 + r).toLong())
                    if (tanggal.isAfter(hariIni)) continue
                    val ms = perTanggal[tanggal.toString()] ?: 0L
                    val intensitas = (ms.toFloat() / max).coerceIn(0f, 1f)
                    val warna = if (intensitas <= 0f) KasetPanel2 else KasetAccent.copy(alpha = 0.18f + intensitas * 0.82f)
                    drawRect(
                        color = warna,
                        topLeft = Offset(c * (w + celah), r * (h + celah)),
                        size = Size(w, h),
                    )
                }
            }
        }
    }
}

private const val MINGGU_HEATMAP = 12

@Composable
private fun JamBars(st: AndroidListeningStats) {
    val max = st.perJam.maxOrNull()?.coerceAtLeast(1) ?: 1
    Row(Modifier.fillMaxWidth().height(56.dp), verticalAlignment = Alignment.Bottom) {
        st.perJam.forEach { ms ->
            val isPeak = ms > 0 && ms == max
            val targetH = 5f + (ms.toFloat() / max) * 48f
            val animH = animateFloatAsState(
                targetValue = targetH,
                animationSpec = KasetMotion.floatSpec(KasetMotion.MED_MS),
                label = "jamBar",
            ).value
            Box(
                Modifier
                    .weight(1f)
                    .padding(horizontal = 1.dp)
                    .height(animH.dp)
                    .clip(RoundedCornerShape(topStart = 3.dp, topEnd = 3.dp))
                    .background(
                        when {
                            isPeak -> KasetAccent
                            ms > 0 -> KasetAccent.copy(alpha = 0.45f)
                            else -> KasetPanel3
                        },
                    ),
            )
        }
    }
    Spacer(Modifier.height(6.dp))
    LabelJam(celah = 0.dp)
}

/**
 * Label jam di bawah grafik 24 batang. Empat kelompok sama lebar, jadi 00/06/12/18
 * jatuh tepat di tepi kiri batangnya; 23 menempel di ujung kanan.
 */
@Composable
private fun LabelJam(celah: Dp) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(celah)) {
        listOf("00", "06", "12").forEach {
            Text(it, style = Mono10, color = KasetInkMuted, maxLines = 1, modifier = Modifier.weight(1f))
        }
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.SpaceBetween) {
            Text("18", style = Mono10, color = KasetInkMuted, maxLines = 1)
            Text("23", style = Mono10, color = KasetInkMuted, maxLines = 1)
        }
    }
}

@Composable
private fun TopTrackRow(no: Int, l: AndroidTopTrack, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("$no".padStart(2, '0'), style = Mono10, color = KasetAccentText, modifier = Modifier.width(26.dp))
        Column(Modifier.weight(1f)) {
            Text(l.title, style = Body13.copy(fontWeight = FontWeight.SemiBold), color = KasetInk, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("${l.artist} · ${l.putaran} putaran", style = Mono10, color = KasetInkMuted, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Text(fmtDur(l.totalMs), style = Mono10, color = KasetInkMuted)
    }
}

@Composable
private fun RecapRemoteBanner(
    cfg: RecapRemoteConfigDto,
    targetBulan: String?,
    onOpen: () -> Unit,
) {
    val judul = cfg.bannerTitle.trim().ifEmpty { "Arsip Pita Bulanan Tersedia" }
    val sub = cfg.bannerSubtitle.trim().ifEmpty { "Lihat rangkuman lagu, artis, dan jam puncak mendengarmu." }
    val kode = if (targetBulan != null) "TAPE // $targetBulan" else "TAPE // ARSIP PITA"
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(KasetPanel)
            .border(1.dp, KasetAccent)
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Text(kode, style = Mono10, color = KasetAccentText, maxLines = 1)
            Text(
                judul,
                style = Body13.copy(fontWeight = FontWeight.Bold),
                color = KasetInk,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                sub,
                style = Body12,
                color = KasetInkMuted,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        KasetButton("BUKA ARSIP", onClick = onOpen, kecil = true, aksen = true)
    }
}

@Composable
private fun MonthlyRecapSection(model: KasetAppModel) {
    val context = LocalContext.current
    val daftarBulan = model.bulanArsip
    if (daftarBulan.isEmpty()) {
        Panel {
            Text("TAPE // KOSONG", style = Mono10, color = KasetAccentText)
            Spacer(Modifier.height(6.dp))
            Text(
                "Belum ada arsip pita bulanan. Putar lagu untuk mulai merekam rangkuman bulananmu.",
                style = Body12,
                color = KasetInkMuted,
            )
        }
        return
    }

    LazyRow(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        items(daftarBulan) { periode ->
            val aktif = model.bulanArsipAktif == periode
            SegTab(
                teks = fmtLabelBulan(periode),
                aktif = aktif,
                onClick = { model.pilihBulanArsip(periode) },
            )
        }
    }
    Spacer(Modifier.height(12.dp))

    val rekap: MonthlyRecapDto? = model.rekapBulanan
    if (rekap == null) {
        Text("MEMUAT ARSIP…", style = Mono10, color = KasetInkMuted)
        return
    }

    // Kartu Pita Kaset (J-Card)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(KasetPanel)
            .border(1.dp, KasetAccent)
            .padding(14.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(rekap.kodePita, style = Mono11.copy(fontWeight = FontWeight.Bold), color = KasetAccentText)
                val statusLabel = if (rekap.sedangBerjalan) "REC" else "ARCHIVED"
                val statusColor = if (rekap.sedangBerjalan) KasetDanger else KasetInkMuted
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier
                        .background(KasetPanel2)
                        .border(1.dp, if (rekap.sedangBerjalan) KasetDanger else KasetLine)
                        .padding(horizontal = 6.dp, vertical = 2.dp),
                ) {
                    if (rekap.sedangBerjalan) {
                        // Titik rekam: kotak kecil, bukan glyph `●`.
                        Box(Modifier.size(5.dp).background(KasetDanger))
                        Spacer(Modifier.width(5.dp))
                    }
                    Text(statusLabel, style = Mono10, color = statusColor)
                }
            }
            Text(
                "${rekap.tierPitaKode} // ${rekap.tierPitaLabel}",
                style = Mono10,
                color = KasetAccentText,
                modifier = Modifier
                    .background(KasetPanel2)
                    .border(1.dp, KasetAccent)
                    .padding(horizontal = 6.dp, vertical = 2.dp),
            )
        }
        Spacer(Modifier.height(10.dp))
        // Motif geometris dual cassette reels
        DualReelStrip(label = "${rekap.kodePita} · ${fmtLabelBulan(rekap.periode)}")
        Spacer(Modifier.height(10.dp))
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(fmtDur(rekap.totalMs), style = Display26, color = KasetInk)
            val delta = rekap.deltaTotalMsPersen
            if (delta != null) {
                val naik = delta >= 0f
                val label = if (naik) "+${delta.toInt()}% vs bulan lalu" else "${delta.toInt()}% vs bulan lalu"
                Text(
                    label,
                    style = Mono10,
                    color = if (naik) KasetAccentText else KasetInkMuted,
                    modifier = Modifier
                        .background(KasetPanel2)
                        .border(1.dp, if (naik) KasetAccent else KasetLine)
                        .padding(horizontal = 6.dp, vertical = 2.dp),
                )
            }
        }
        Spacer(Modifier.height(10.dp))
        // Blok Persona Pendengar
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .background(KasetPanel2)
                .border(1.dp, KasetLine)
                .padding(horizontal = 10.dp, vertical = 8.dp),
        ) {
            Text(
                "${rekap.personaKode} // ${rekap.personaJudul}",
                style = Mono10.copy(fontWeight = FontWeight.Bold),
                color = KasetAccentText,
            )
            Spacer(Modifier.height(2.dp))
            Text(rekap.personaSubjudul, style = Body12, color = KasetInkMuted)
        }
        Spacer(Modifier.height(12.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            RecapMiniKpi("PUTAR", "${rekap.jumlahPutar}", Modifier.weight(1f))
            RecapMiniKpi("LAGU", "${rekap.laguUnik}", Modifier.weight(1f))
            RecapMiniKpi("ARTIS", "${rekap.artisUnik}", Modifier.weight(1f))
            RecapMiniKpi("HARI", "${rekap.hariAktif}", Modifier.weight(1f))
        }
        Spacer(Modifier.height(12.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Column(Modifier.weight(1f)) {
                Text("HARI TERAKTIF", style = Mono10, color = KasetInkMuted)
                Spacer(Modifier.height(2.dp))
                val hariTeks = rekap.hariTeraktif?.let { "${fmtTanggal(it)} · ${fmtDur(rekap.hariTeraktifMs)}" } ?: "—"
                Text(hariTeks, style = Mono11, color = KasetInk, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
            Column(Modifier.weight(1f)) {
                Text("JAM PUNCAK", style = Mono10, color = KasetInkMuted)
                Spacer(Modifier.height(2.dp))
                val jamTeks = rekap.jamPuncak?.let { fmtJamPuncak(it.toInt()) } ?: "—"
                Text(jamTeks, style = Mono11, color = KasetAccentText, maxLines = 1)
            }
        }
        Spacer(Modifier.height(12.dp))
        Text("RITME 24 JAM", style = Mono10, color = KasetInkMuted)
        Spacer(Modifier.height(4.dp))
        RecapHourlyBars(
            distribusiJam = rekap.distribusiJam,
            jamPuncak = rekap.jamPuncak?.toInt(),
        )
        Spacer(Modifier.height(12.dp))
        Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.horizontalScroll(rememberScrollState()),
        ) {
            if (rekap.topLagu.isNotEmpty()) {
                KasetButton(
                    "PUTAR SEMUA",
                    onClick = { model.putarTopArsip() },
                    kecil = true,
                    aksen = true,
                )
                KasetButton(
                    "SIMPAN PLAYLIST",
                    onClick = { model.simpanPlaylistArsip("Arsip ${fmtNamaBulanPanjang(rekap.periode)}") },
                    kecil = true,
                )
            }
            KasetButton(
                "BAGIKAN KARTU",
                onClick = {
                    RecapCardExporter.exportAndShare(context, rekap, model.profil?.name)
                        .onFailure { model.laporGalat(it.message ?: "Gagal mengekspor kartu PNG") }
                },
                kecil = true,
            )
        }
    }

    Spacer(Modifier.height(16.dp))
    SysHead("TOP LAGU BULAN INI", nomor = "01", meta = "${rekap.topLagu.size}")
    rekap.topLagu.take(5).forEachIndexed { i, l ->
        TopTrackRow(i + 1, l) { putarDariTop(model, l) }
    }
    if (rekap.topLagu.isEmpty()) {
        Text("Belum ada data lagu untuk bulan ini.", style = Body12, color = KasetInkMuted)
    }

    Spacer(Modifier.height(16.dp))
    SysHead("TOP ARTIS BULAN INI", nomor = "02", meta = "${rekap.topArtis.size}")
    rekap.topArtis.take(5).forEachIndexed { i, a ->
        Row(
            Modifier
                .fillMaxWidth()
                .padding(vertical = 7.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("${i + 1}".padStart(2, '0'), style = Mono10, color = KasetAccentText, modifier = Modifier.width(26.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    a.artist,
                    style = Body13.copy(fontWeight = FontWeight.SemiBold),
                    color = KasetInk,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text("${a.putaran} putaran · ${a.jumlahLagu} lagu", style = Mono10, color = KasetInkMuted)
            }
            Text(fmtDur(a.totalMs), style = Mono10, color = KasetInkMuted)
        }
    }
    if (rekap.topArtis.isEmpty()) {
        Text("Belum ada data artis untuk bulan ini.", style = Body12, color = KasetInkMuted)
    }
}

@Composable
private fun DualReelStrip(label: String) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(KasetPanel2)
            .border(1.dp, KasetLine)
            .padding(horizontal = 10.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Canvas(modifier = Modifier.size(22.dp)) {
            val s = size.minDimension
            drawRect(
                color = KasetLine,
                size = Size(s, s),
                style = androidx.compose.ui.graphics.drawscope.Stroke(width = 1.dp.toPx()),
            )
            val inner = s * 0.45f
            val off = (s - inner) / 2f
            drawRect(
                color = KasetSegFill,
                topLeft = Offset(off, off),
                size = Size(inner, inner),
                style = androidx.compose.ui.graphics.drawscope.Stroke(width = 1.dp.toPx()),
            )
        }
        Box(
            modifier = Modifier
                .weight(1f)
                .height(14.dp)
                .background(KasetPanel)
                .border(1.dp, KasetLine),
            contentAlignment = Alignment.Center,
        ) {
            Text(label, style = Mono10, color = KasetInkMuted, maxLines = 1)
        }
        Canvas(modifier = Modifier.size(22.dp)) {
            val s = size.minDimension
            drawRect(
                color = KasetLine,
                size = Size(s, s),
                style = androidx.compose.ui.graphics.drawscope.Stroke(width = 1.dp.toPx()),
            )
            val inner = s * 0.45f
            val off = (s - inner) / 2f
            drawRect(
                color = KasetSegFill,
                topLeft = Offset(off, off),
                size = Size(inner, inner),
                style = androidx.compose.ui.graphics.drawscope.Stroke(width = 1.dp.toPx()),
            )
        }
    }
}

@Composable
private fun RecapHourlyBars(distribusiJam: List<Long>, jamPuncak: Int?) {
    val maks = (distribusiJam.maxOrNull() ?: 0L).coerceAtLeast(1L)
    Column(Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(42.dp),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
            verticalAlignment = Alignment.Bottom,
        ) {
            for (j in 0 until 24) {
                val ms = distribusiJam.getOrElse(j) { 0L }
                val frac = if (ms == 0L) 0.08f else (ms.toFloat() / maks.toFloat()).coerceIn(0.14f, 1f)
                val isPuncak = jamPuncak == j && ms > 0L
                val color = when {
                    ms == 0L -> KasetPanel3
                    isPuncak -> KasetAccent
                    else -> KasetInkMuted.copy(alpha = 0.55f)
                }
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .height((40f * frac).dp)
                        .background(color),
                )
            }
        }
        Spacer(Modifier.height(4.dp))
        LabelJam(celah = 2.dp)
    }
}

private fun fmtNamaBulanPanjang(periode: String): String {
    val namaPanjang = arrayOf(
        "Januari", "Februari", "Maret", "April", "Mei", "Juni",
        "Juli", "Agustus", "September", "Oktober", "November", "Desember",
    )
    val parts = periode.split("-")
    if (parts.size != 2) return periode
    val y = parts[0]
    val m = parts[1].toIntOrNull() ?: return periode
    return if (m in 1..12) "${namaPanjang[m - 1]} $y" else periode
}

@Composable
private fun RecapMiniKpi(label: String, nilai: String, modifier: Modifier = Modifier) {
    Column(
        modifier = modifier
            .background(KasetPanel2)
            .border(1.dp, KasetLine)
            .padding(horizontal = 8.dp, vertical = 6.dp),
    ) {
        Text(label, style = Mono10, color = KasetInkMuted, maxLines = 1)
        Spacer(Modifier.height(2.dp))
        Text(nilai, style = Body13.copy(fontWeight = FontWeight.Bold), color = KasetInk, maxLines = 1)
    }
}

private fun fmtLabelBulan(periode: String): String {
    val bulanNama = arrayOf("JAN", "FEB", "MAR", "APR", "MEI", "JUN", "JUL", "AGU", "SEP", "OKT", "NOV", "DES")
    val parts = periode.split("-")
    if (parts.size != 2) return periode
    val y = parts[0]
    val m = parts[1].toIntOrNull() ?: return periode
    return if (m in 1..12) "${bulanNama[m - 1]} $y" else periode
}

private fun fmtJamPuncak(jam: Int): String {
    val j = jam.coerceIn(0, 23)
    val next = (j + 1) % 24
    return "${j.toString().padStart(2, '0')}:00 – ${next.toString().padStart(2, '0')}:00"
}

@Composable
private fun Panel(isi: @Composable () -> Unit) {
    PanelBox(Modifier.fillMaxWidth()) {
        Column { isi() }
    }
}

private fun fmtDur(ms: Long): String {
    val s = (ms / 1000).coerceAtLeast(0)
    val j = s / 3600
    val m = (s % 3600) / 60
    val jam = I18n.p("j", "h")
    val detik = I18n.p("dtk", "s")
    return if (j > 0) "${j}$jam ${m}m" else "${m}m ${s % 60}$detik"
}

/** "2026-12-11" → "Jum, 11 Des 2026". */
private fun fmtTanggal(iso: String): String = runCatching {
    val lokal = Locale.forLanguageTag(if (I18n.code == "en") "en-US" else "id-ID")
    LocalDate.parse(iso).format(DateTimeFormatter.ofPattern("EEE, d MMM yyyy", lokal))
}.getOrDefault(iso)

private suspend fun <T> withContextIo(blok: suspend () -> T): T =
    kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { blok() }
