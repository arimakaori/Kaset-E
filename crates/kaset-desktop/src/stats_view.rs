//! Halaman `01 // STATISTIK`: KPI, heatmap aktivitas, top lagu/artis, dan
//! ekspor/impor/reset data mendengar. Semua angka berasal dari `kaset-core`.

use chrono::{Datelike, Duration, Local};
use gpui::{div, prelude::*, px, Context, Div, Hsla, SharedString};
use kaset_core::db::stats::Rentang;

use crate::model::ToastKind;
use crate::{theme, ui, Root};

/// Hari lokal pengguna dalam menit ke timur (dipakai core untuk bucket hari).
fn ofset_lokal() -> i32 {
    Local::now().offset().local_minus_utc() / 60
}

/// Offset zona waktu lokal dalam milidetik (dipakai rekap bulanan).
fn ofset_lokal_ms() -> i64 {
    i64::from(Local::now().offset().local_minus_utc()) * 1_000
}

fn parse_periode(periode: &str) -> Option<(i32, u32)> {
    let (y, m) = periode.split_once('-')?;
    let tahun = y.parse::<i32>().ok()?;
    let bulan = m.parse::<u32>().ok()?;
    (1..=12).contains(&bulan).then_some((tahun, bulan))
}

fn fmt_label_bulan(periode: &str) -> String {
    const NAMA_BULAN: [&str; 12] = [
        "JAN", "FEB", "MAR", "APR", "MEI", "JUN", "JUL", "AGU", "SEP", "OKT", "NOV", "DES",
    ];
    if let Some((y, m)) = parse_periode(periode) {
        let nama = NAMA_BULAN[(m - 1) as usize];
        format!("{nama} {y}")
    } else {
        periode.to_string()
    }
}

fn fmt_nama_bulan_panjang(periode: &str) -> String {
    const NAMA_PANJANG: [&str; 12] = [
        "Januari",
        "Februari",
        "Maret",
        "April",
        "Mei",
        "Juni",
        "Juli",
        "Agustus",
        "September",
        "Oktober",
        "November",
        "Desember",
    ];
    if let Some((y, m)) = parse_periode(periode) {
        format!("{} {y}", NAMA_PANJANG[(m - 1) as usize])
    } else {
        periode.to_string()
    }
}

fn fmt_jam_puncak(jam: u8) -> String {
    format!("{jam:02}:00 - {:02}:00", (jam + 1) % 24)
}

/// Muat rekap untuk bulan yang sedang dipilih (`root.stats_bulan_aktif`).
pub fn muat_rekap_aktif(root: &mut Root) {
    let Some(periode) = root.stats_bulan_aktif.clone() else {
        root.stats_rekap = None;
        return;
    };
    let Some((tahun, bulan)) = parse_periode(&periode) else {
        root.stats_rekap = None;
        return;
    };
    let sekarang_ms = kaset_core::clock::trusted_now_ms(&root.state.db);
    root.stats_rekap = kaset_core::db::stats::hitung_rekap_bulanan(
        &root.state.db,
        tahun,
        bulan,
        ofset_lokal_ms(),
        sekarang_ms,
    )
    .ok();
}

/// Buka mode Arsip Pita untuk bulan tertentu (atau default featured/terbaru).
pub fn buka_arsip_bulan(root: &mut Root, periode: Option<String>) {
    root.stats_arsip_mode = true;
    if let Some(p) = periode {
        root.stats_bulan_aktif = Some(p);
    } else if root.stats_bulan_aktif.is_none() {
        root.stats_bulan_aktif = root.stats_bulan_arsip.first().cloned();
    }
    muat_rekap_aktif(root);
}

/// Muat ulang ringkasan statistik dari DB (dipanggil saat masuk halaman).
pub fn muat(root: &mut Root) {
    let sekarang_ms = kaset_core::clock::trusted_now_ms(&root.state.db);
    match kaset_core::db::stats::hitung(
        &root.state.db,
        root.stats_range,
        ofset_lokal(),
        sekarang_ms,
        8,
    ) {
        Ok(st) => {
            root.stats = Some(st);
            root.stats_err = None;
        }
        Err(e) => {
            root.stats = None;
            root.stats_err = Some(format!("gagal memuat statistik: {e}"));
        }
    }

    let raw_cfg = kaset_core::remote_config::muat_recap_config(&root.state.db);
    root.stats_bulan_arsip =
        kaset_core::db::stats::daftar_bulan_arsip(&root.state.db, ofset_lokal_ms(), sekarang_ms)
            .unwrap_or_default();
    root.recap_remote_cfg = kaset_core::remote_config::resolve_recap_banner(
        &raw_cfg,
        &root.stats_bulan_arsip,
        ofset_lokal_ms(),
        sekarang_ms,
    )
    .unwrap_or_default();

    let pilihan_masih_ada = root
        .stats_bulan_aktif
        .as_ref()
        .is_some_and(|p| root.stats_bulan_arsip.contains(p));
    if !pilihan_masih_ada {
        let featured = root
            .recap_remote_cfg
            .featured_month
            .as_ref()
            .filter(|m| root.stats_bulan_arsip.contains(*m))
            .cloned();
        root.stats_bulan_aktif = featured.or_else(|| root.stats_bulan_arsip.first().cloned());
    }
    muat_rekap_aktif(root);
}

pub fn ekspor(root: &mut Root) {
    let hasil = kaset_core::db::listen::ekspor_event(&root.state.db, 2000)
        .map_err(|e| e.to_string())
        .and_then(|ev| serde_json::to_string_pretty(&ev).map_err(|e| e.to_string()));
    match hasil {
        Ok(teks) => crate::files::save_text(
            root.pick_queue.clone(),
            "Ekspor data mendengar",
            "kaset-events.json",
            teks,
        ),
        Err(e) => {
            root.show_toast(format!("Ekspor gagal: {e}"), ToastKind::Danger);
        }
    }
}

/// Baca berkas event lalu impor. Dipanggil dari `handle_pick` setelah dialog.
pub fn impor(root: &mut Root, isi: &str) {
    let events: Vec<kaset_core::db::listen::ListenEventSync> = match serde_json::from_str(isi) {
        Ok(v) => v,
        Err(e) => {
            root.show_toast(format!("File JSON-nya tidak valid: {e}"), ToastKind::Danger);
            return;
        }
    };
    match kaset_core::db::listen::impor_event(&root.state.db, &events) {
        Ok(n) => {
            muat(root);
            root.show_toast(format!("{n} data mendengar diimpor"), ToastKind::Ok);
        }
        Err(e) => root.show_toast(format!("Impor data gagal: {e}"), ToastKind::Danger),
    }
}

pub fn ekspor_kartu_png(root: &mut Root) {
    let Some(rekap) = root.stats_rekap.clone() else {
        root.show_toast("Belum ada rekap bulanan untuk diekspor", ToastKind::Danger);
        return;
    };
    let nama_profil = Some(root.auth.nama().to_string());
    crate::files::save_recap_png(root.pick_queue.clone(), rekap, nama_profil);
}

/// Render gambar ringkasan statistik untuk rentang aktif lalu buka dialog
/// simpan PNG (lebar tetap 1080 px, bahasa mengikuti aplikasi).
pub fn unduh_gambar_png(root: &mut Root) {
    let bahasa = root.bahasa_aktif();
    let sekarang_ms = kaset_core::clock::trusted_now_ms(&root.state.db);
    match kaset_core::statistik_gambar::siapkan(
        &root.state.db,
        root.stats_range,
        bahasa,
        ofset_lokal(),
        sekarang_ms,
    ) {
        Ok(spek) => crate::files::export_stats_png(root.pick_queue.clone(), spek, bahasa),
        Err(e) => root.show_toast(
            format!(
                "{}: {e}",
                kaset_core::i18n::teks(bahasa, kaset_core::i18n::Kunci::GagalMemuat)
            ),
            ToastKind::Danger,
        ),
    }
}

pub fn reset(root: &mut Root) {
    match kaset_core::db::listen::hapus_semua(&root.state.db) {
        Ok(n) => {
            muat(root);
            root.show_toast(format!("{n} data statistik dihapus"), ToastKind::Ok);
        }
        Err(e) => root.show_toast(format!("Reset gagal: {e}"), ToastKind::Danger),
    }
}

fn fmt_durasi(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    let (j, m) = (s / 3600, (s % 3600) / 60);
    if j > 0 {
        format!("{j} jam {m:02} mnt")
    } else {
        format!("{m} mnt {:02} dtk", s % 60)
    }
}

fn kartu(kode: &str, nilai: String, satuan: &str) -> Div {
    ui::surface_card()
        .flex_1()
        .min_w(px(150.0))
        .gap_1()
        .p_3()
        .child(
            div()
                .text_size(theme::ts_label())
                .font_family(theme::font_mono())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(theme::muted())
                .child(SharedString::from(kode.to_string())),
        )
        .child(
            div()
                .text_size(px(24.0))
                .line_height(px(28.0))
                .font_family(theme::font_display())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(theme::ink())
                .child(SharedString::from(nilai)),
        )
        .child(
            div()
                .text_size(theme::ts_label())
                .font_family(theme::font_mono())
                .text_color(theme::muted())
                .child(SharedString::from(satuan.to_string())),
        )
}

/// Chip filter rentang waktu (`HARI ... SEMUA`).
fn rentang_chip(
    id: &'static str,
    label: &'static str,
    aktif: bool,
    nilai: Rentang,
    cx: &mut Context<Root>,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .h(px(26.0))
        .px_2p5()
        .flex()
        .items_center()
        .rounded(theme::r_micro())
        .text_size(theme::ts_label())
        .font_family(theme::font_mono())
        .font_weight(gpui::FontWeight::BOLD)
        .bg(if aktif {
            theme::accent()
        } else {
            theme::panel()
        })
        .border_1()
        .border_color(if aktif {
            theme::accent()
        } else {
            theme::line()
        })
        .text_color(if aktif {
            theme::accent_ink()
        } else {
            theme::muted()
        })
        .hover(|s| {
            if aktif {
                s.opacity(0.88)
            } else {
                s.bg(theme::panel_2()).text_color(theme::ink())
            }
        })
        .on_click(cx.listener(move |this, _, _w, cx| {
            this.stats_arsip_mode = false;
            this.stats_range = nilai;
            muat(this);
            cx.notify();
        }))
        .child(label)
}

pub fn render(root: &Root, cx: &mut Context<Root>) -> gpui::Stateful<Div> {
    let Some(st) = root.stats.clone() else {
        return div()
            .id("stats")
            .flex_1()
            .p_6()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .font_family(theme::font_mono())
                    .text_color(theme::accent_text())
                    .child("01 // STATISTIK"),
            )
            .child(
                div()
                    .text_sm()
                    .font_family(theme::font_body())
                    .text_color(theme::muted())
                    .child(SharedString::from(
                        root.stats_err
                            .clone()
                            .unwrap_or_else(|| "Belum ada data mendengar.".to_string()),
                    )),
            );
    };

    let head = div()
        .flex()
        .flex_col()
        .gap_3()
        .pb_1()
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_end()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .when(root.accent_lines, |el| el.child(ui::hairline()))
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme::muted())
                                .child("01 // STATISTIK"),
                        )
                        .child(
                            div()
                                .text_size(px(22.0))
                                .line_height(px(26.0))
                                .font_family(theme::font_display())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme::ink())
                                .child("JEJAK // MENDENGAR"),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(ui::ghost("stat-expor", "EKSPOR DATA").on_click(cx.listener(
                            |this, _, _w, cx| {
                                ekspor(this);
                                cx.notify();
                            },
                        )))
                        .when(!root.stats_arsip_mode, |el| {
                            el.child(
                                ui::ghost(
                                    "stat-unduh-gambar",
                                    kaset_core::i18n::teks(
                                        root.bahasa_aktif(),
                                        kaset_core::i18n::Kunci::UnduhGambar,
                                    ),
                                )
                                .on_click(cx.listener(
                                    |this, _, _w, cx| {
                                        unduh_gambar_png(this);
                                        cx.notify();
                                    },
                                )),
                            )
                        })
                        .child(ui::ghost("stat-impor", "IMPOR DATA").on_click(cx.listener(
                            |this, _, _w, cx| {
                                crate::files::open_stats(this.pick_queue.clone());
                                cx.notify();
                            },
                        )))
                        .child(ui::danger_ghost("stat-reset", "HAPUS STATISTIK").on_click(
                            cx.listener(|this, _, _w, cx| {
                                this.stats_reset_open = true;
                                cx.notify();
                            }),
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .flex_wrap()
                .child(
                    div()
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(theme::muted())
                        .pr_1()
                        .child("RENTANG"),
                )
                .child(rentang_chip(
                    "stat-rentang-hari",
                    "HARI",
                    !root.stats_arsip_mode && matches!(root.stats_range, Rentang::Hari),
                    Rentang::Hari,
                    cx,
                ))
                .child(rentang_chip(
                    "stat-rentang-minggu",
                    "MINGGU",
                    !root.stats_arsip_mode && matches!(root.stats_range, Rentang::Minggu),
                    Rentang::Minggu,
                    cx,
                ))
                .child(rentang_chip(
                    "stat-rentang-bulan",
                    "BULAN",
                    !root.stats_arsip_mode && matches!(root.stats_range, Rentang::Bulan),
                    Rentang::Bulan,
                    cx,
                ))
                .child(rentang_chip(
                    "stat-rentang-tahun",
                    "TAHUN",
                    !root.stats_arsip_mode && matches!(root.stats_range, Rentang::Tahun),
                    Rentang::Tahun,
                    cx,
                ))
                .child(rentang_chip(
                    "stat-rentang-semua",
                    "SEMUA",
                    !root.stats_arsip_mode && matches!(root.stats_range, Rentang::Semua),
                    Rentang::Semua,
                    cx,
                ))
                .child(
                    div()
                        .id("stat-mode-arsip")
                        .cursor_pointer()
                        .h(px(26.0))
                        .px_2p5()
                        .flex()
                        .items_center()
                        .rounded(theme::r_micro())
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .font_weight(gpui::FontWeight::BOLD)
                        .bg(if root.stats_arsip_mode {
                            theme::accent()
                        } else {
                            theme::panel()
                        })
                        .border_1()
                        .border_color(if root.stats_arsip_mode {
                            theme::accent()
                        } else {
                            theme::line()
                        })
                        .text_color(if root.stats_arsip_mode {
                            theme::accent_ink()
                        } else {
                            theme::accent_text()
                        })
                        .hover(|s| {
                            if root.stats_arsip_mode {
                                s.opacity(0.88)
                            } else {
                                s.bg(theme::panel_2()).text_color(theme::ink())
                            }
                        })
                        .on_click(cx.listener(|this, _, _w, cx| {
                            buka_arsip_bulan(this, None);
                            cx.notify();
                        }))
                        .child("ARSIP PITA"),
                ),
        );

    let kpi = div()
        .flex()
        .flex_row()
        .gap_2()
        .flex_wrap()
        .child(kartu(
            "TOTAL WAKTU",
            fmt_durasi(st.total_ms),
            "waktu mendengar",
        ))
        .child(kartu(
            "TOTAL PUTAR",
            format!("{}", st.total_putaran),
            "sesi lagu",
        ))
        .child(kartu(
            "LAGU UNIK",
            format!("{}", st.total_lagu_unik),
            "lagu",
        ))
        .child(kartu(
            "ARTIS UNIK",
            format!("{}", st.total_artis_unik),
            "artis",
        ))
        .child(kartu(
            "STREAK",
            format!("{}", st.streak_hari),
            "hari berturut",
        ))
        .child(kartu(
            "CATATAN",
            format!("{}", st.event_rows),
            "data tersimpan",
        ));

    // ---- Heatmap 12 minggu x 7 hari ----
    let peta: std::collections::HashMap<&str, i64> = st
        .per_hari
        .iter()
        .map(|h| (h.tanggal.as_str(), h.total_ms))
        .collect();
    let maks = st
        .per_hari
        .iter()
        .map(|h| h.total_ms)
        .max()
        .unwrap_or(0)
        .max(1);
    let hari_ini = Local::now().date_naive();

    let mut heat = div().flex().flex_row().gap_1();
    let mut total_ms: i64 = 0;
    let mut hari_aktif: u32 = 0;
    let mut terbaik_ms: i64 = 0;
    let mut terbaik_tgl = String::new();
    for minggu in (0..12).rev() {
        let mut kolom = div().flex().flex_col().gap_1();
        for dow in 0..7 {
            let tanggal = hari_ini - Duration::days(minggu * 7 + (6 - dow));
            let kunci = format!(
                "{:04}-{:02}-{:02}",
                tanggal.year(),
                tanggal.month(),
                tanggal.day()
            );
            let ms = *peta.get(kunci.as_str()).unwrap_or(&0);
            total_ms += ms;
            if ms > 0 {
                hari_aktif += 1;
            }
            if ms > terbaik_ms {
                terbaik_ms = ms;
                terbaik_tgl = kunci.clone();
            }
            let rasio = ms as f32 / maks as f32;
            let isi = if ms == 0 {
                theme::seg_empty()
            } else {
                lerp(theme::seg_fill(), theme::accent(), rasio)
            };
            kolom = kolom.child(
                div()
                    .w(px(14.0))
                    .h(px(14.0))
                    .bg(isi)
                    .border_1()
                    .border_color(theme::line())
                    .id(SharedString::from(format!("hm-{kunci}"))),
            );
        }
        heat = heat.child(kolom);
    }

    let legenda = |warna: gpui::Hsla, teks: &'static str| {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .child(div().w(px(10.0)).h(px(10.0)).bg(warna))
            .child(
                div()
                    .text_xs()
                    .font_family(theme::font_mono())
                    .text_color(theme::muted())
                    .child(teks),
            )
    };
    let rata = fmt_durasi(total_ms / 84);
    let heat_card = ui::surface_card()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(theme::muted())
                        .child("AKTIVITAS // 12 MINGGU"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(legenda(theme::seg_empty(), "KOSONG"))
                        .child(legenda(theme::seg_fill(), "SEDANG"))
                        .child(legenda(theme::accent(), "PADAT")),
                ),
        )
        .child(ui::card_rule())
        .child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap_4()
                .child(heat)
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .min_w(px(170.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(theme::ts_label())
                                        .font_family(theme::font_mono())
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(theme::muted())
                                        .child("HARI TERAKTIF"),
                                )
                                .child(
                                    div()
                                        .text_size(theme::ts_body())
                                        .font_family(theme::font_display())
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::ink())
                                        .child(SharedString::from(format!("{} hari", hari_aktif))),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(theme::ts_label())
                                        .font_family(theme::font_mono())
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(theme::muted())
                                        .child("RATA-RATA HARIAN"),
                                )
                                .child(
                                    div()
                                        .text_size(theme::ts_body())
                                        .font_family(theme::font_display())
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::ink())
                                        .child(SharedString::from(rata)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(theme::ts_label())
                                        .font_family(theme::font_mono())
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(theme::muted())
                                        .child("HARI TERBAIK"),
                                )
                                .child(
                                    div()
                                        .text_size(theme::ts_body())
                                        .font_family(theme::font_display())
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::accent_text())
                                        .child(SharedString::from(if terbaik_tgl.is_empty() {
                                            "-".to_string()
                                        } else {
                                            terbaik_tgl
                                        })),
                                ),
                        ),
                ),
        );

    // ---- Top lagu & artis ----
    let mut top_lagu = div().flex().flex_col().gap_1();
    for (i, l) in st.lagu_teratas.iter().enumerate() {
        let vid = l.video_id.clone();
        let judul = l.judul.clone();
        let artis = l.artis.clone();
        top_lagu = top_lagu.child(
            div()
                .id(SharedString::from(format!("top-lagu-{i}")))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .px_2()
                .py_1()
                .relative()
                .hover(|s| s.bg(theme::panel_2()))
                .on_click(cx.listener(move |this, _, _w, cx| {
                    this.putar_video_id(&vid, cx);
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_1()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::font_mono())
                                .text_color(theme::accent_text())
                                .child(SharedString::from(format!("{:02}", i + 1))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_family(theme::font_body())
                                        .text_color(theme::ink())
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .line_clamp(1)
                                        .child(SharedString::from(judul)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(theme::font_body())
                                        .text_color(theme::muted())
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .line_clamp(1)
                                        .child(SharedString::from(artis)),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .flex_shrink_0()
                        .text_xs()
                        .font_family(theme::font_mono())
                        .text_color(theme::muted())
                        .child(SharedString::from(format!(
                            "{}x \u{00B7} {}",
                            l.putaran,
                            fmt_durasi(l.total_ms)
                        ))),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .bottom_0()
                        .w_full()
                        .h(px(2.0))
                        .bg(theme::accent().opacity(0.18)),
                ),
        );
    }

    let mut top_artis = div().flex().flex_col().gap_1();
    for (i, a) in st.artis_teratas.iter().enumerate() {
        top_artis = top_artis.child(
            div()
                .id(SharedString::from(format!("top-artis-{i}")))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .px_2()
                .py_1()
                .relative()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_1()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::font_mono())
                                .text_color(theme::accent_text())
                                .child(SharedString::from(format!("{:02}", i + 1))),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_family(theme::font_body())
                                .text_color(theme::ink())
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .line_clamp(1)
                                .child(SharedString::from(a.artis.clone())),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .flex_shrink_0()
                        .text_xs()
                        .font_family(theme::font_mono())
                        .text_color(theme::muted())
                        .child(SharedString::from(format!(
                            "{} lagu \u{00B7} {}",
                            a.jumlah_lagu,
                            fmt_durasi(a.total_ms)
                        ))),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .bottom_0()
                        .w_full()
                        .h(px(2.0))
                        .bg(theme::accent().opacity(0.18)),
                ),
        );
    }

    let kolom = div()
        .flex()
        .flex_row()
        .gap_3()
        .items_start()
        .child(
            ui::surface_card()
                .flex_1()
                .min_w(px(0.0))
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme::muted())
                                .child("TERATAS // LAGU"),
                        )
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .text_color(theme::muted())
                                .child(SharedString::from(format!(
                                    "{} ENTRI",
                                    st.lagu_teratas.len()
                                ))),
                        ),
                )
                .child(ui::card_rule())
                .child(top_lagu),
        )
        .child(
            ui::surface_card()
                .flex_1()
                .min_w(px(0.0))
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme::muted())
                                .child("TERATAS // ARTIS"),
                        )
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .text_color(theme::muted())
                                .child(SharedString::from(format!(
                                    "{} ENTRI",
                                    st.artis_teratas.len()
                                ))),
                        ),
                )
                .child(ui::card_rule())
                .child(top_artis),
        );

    let tampil_banner = root.recap_remote_cfg.banner_enabled
        && (!root.stats_bulan_arsip.is_empty() || root.recap_remote_cfg.featured_month.is_some());

    let mut body = div()
        .id("stats")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_6()
        .flex()
        .flex_col()
        .gap_3();

    if tampil_banner {
        body = body.child(render_recap_banner(root, cx));
    }

    body = body.child(head);

    if root.stats_arsip_mode {
        body = body.child(render_arsip_pita(root, cx));
    } else {
        body = body.child(kpi).child(heat_card).child(kolom);
    }

    if root.stats_reset_open {
        body = body.child(
            div()
                .absolute()
                .inset_0()
                .bg(gpui::rgba(0x00000088))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(380.0))
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_4()
                        .bg(theme::panel())
                        .border_1()
                        .border_color(theme::danger())
                        .child(
                            div()
                                .text_sm()
                                .font_family(theme::font_display())
                                .text_color(theme::ink())
                                .child("HAPUS SEMUA STATISTIK?"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::font_body())
                                .text_color(theme::muted())
                                .child("Seluruh data mendengar di perangkat ini dihapus permanen."),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap_2()
                                .justify_end()
                                .child(ui::ghost("stat-batal", "BATAL").on_click(cx.listener(
                                    |this, _, _w, cx| {
                                        this.stats_reset_open = false;
                                        cx.notify();
                                    },
                                )))
                                .child(ui::danger_ghost("stat-hapus", "HAPUS").on_click(
                                    cx.listener(|this, _, _w, cx| {
                                        this.stats_reset_open = false;
                                        reset(this);
                                        cx.notify();
                                    }),
                                )),
                        ),
                ),
        );
    }

    body
}

fn render_recap_banner(root: &Root, cx: &mut Context<Root>) -> Div {
    let cfg = &root.recap_remote_cfg;
    let judul = if cfg.banner_title.trim().is_empty() {
        "Arsip Pita Bulanan Tersedia".to_string()
    } else {
        cfg.banner_title.clone()
    };
    let sub = if cfg.banner_subtitle.trim().is_empty() {
        "Lihat rangkuman lagu, artis, dan jam puncak mendengarmu.".to_string()
    } else {
        cfg.banner_subtitle.clone()
    };
    let target_bulan = cfg
        .featured_month
        .as_ref()
        .filter(|m| root.stats_bulan_arsip.contains(*m))
        .cloned()
        .or_else(|| root.stats_bulan_arsip.first().cloned());
    let kode_pita = target_bulan
        .as_deref()
        .map(|m| format!("PITA // {m}"))
        .unwrap_or_else(|| "PITA // ARSIP".to_string());

    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .px_4()
        .py_3()
        .bg(theme::panel())
        .border_1()
        .border_color(theme::accent())
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(theme::accent_text())
                        .child(SharedString::from(kode_pita)),
                )
                .child(
                    div()
                        .text_size(theme::ts_title())
                        .font_family(theme::font_display())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(theme::ink())
                        .child(SharedString::from(judul)),
                )
                .child(
                    div()
                        .text_xs()
                        .font_family(theme::font_body())
                        .text_color(theme::muted())
                        .child(SharedString::from(sub)),
                ),
        )
        .child(
            div()
                .id("recap-banner-open")
                .cursor_pointer()
                .flex_none()
                .h(px(30.0))
                .px_3()
                .flex()
                .items_center()
                .bg(theme::accent())
                .border_1()
                .border_color(theme::accent())
                .text_size(theme::ts_label())
                .font_family(theme::font_mono())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(theme::accent_ink())
                .hover(|s| s.opacity(0.88))
                .on_click(cx.listener(move |this, _, _w, cx| {
                    buka_arsip_bulan(this, target_bulan.clone());
                    cx.notify();
                }))
                .child("BUKA ARSIP"),
        )
}

#[inline(never)]
fn render_jcard_header(rekap: &kaset_core::db::stats::RekapBulanan) -> Div {
    let status_badge = if rekap.sedang_berjalan {
        div()
            .px_2()
            .py_0p5()
            .bg(theme::panel_2())
            .border_1()
            .border_color(theme::danger())
            .text_size(theme::ts_label())
            .font_family(theme::font_mono())
            .font_weight(gpui::FontWeight::BOLD)
            .flex()
            .flex_row()
            .items_center()
            .gap_1p5()
            .text_color(theme::danger())
            .child(div().w(px(6.0)).h(px(6.0)).bg(theme::danger()))
            .child("REC")
    } else {
        div()
            .px_2()
            .py_0p5()
            .bg(theme::panel_2())
            .border_1()
            .border_color(theme::line())
            .text_size(theme::ts_label())
            .font_family(theme::font_mono())
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(theme::muted())
            .child("ARCHIVED")
    };

    let tier_badge = div()
        .px_2()
        .py_0p5()
        .bg(theme::panel_2())
        .border_1()
        .border_color(theme::accent())
        .text_size(theme::ts_label())
        .font_family(theme::font_mono())
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(theme::accent_text())
        .child(SharedString::from(format!(
            "{} // {}",
            rekap.tier_pita_kode, rekap.tier_pita_label
        )));

    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .flex_wrap()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(theme::accent_text())
                        .child(SharedString::from(rekap.kode_pita.clone())),
                )
                .child(status_badge),
        )
        .child(tier_badge)
}

#[inline(never)]
fn render_dual_reel(rekap: &kaset_core::db::stats::RekapBulanan) -> Div {
    let reel = || {
        div()
            .w(px(28.0))
            .h(px(28.0))
            .border_1()
            .border_color(theme::line())
            .bg(theme::panel_2())
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(12.0))
                    .h(px(12.0))
                    .border_1()
                    .border_color(theme::accent())
                    .bg(theme::panel()),
            )
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py_1p5()
        .bg(theme::panel_2())
        .border_1()
        .border_color(theme::line())
        .child(reel())
        .child(
            div()
                .flex_1()
                // 14 px: label pita di dalamnya sekarang 11 px (skala B1).
                .h(px(14.0))
                .border_1()
                .border_color(theme::line())
                .bg(theme::panel())
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .text_color(theme::muted())
                        .child(SharedString::from(format!(
                            "{} \u{00B7} {}",
                            rekap.kode_pita,
                            fmt_label_bulan(&rekap.periode)
                        ))),
                ),
        )
        .child(reel())
}

#[inline(never)]
fn render_hourly_rhythm(rekap: &kaset_core::db::stats::RekapBulanan) -> Div {
    let maks_jam = rekap
        .distribusi_jam
        .iter()
        .copied()
        .max()
        .unwrap_or(0)
        .max(1);
    let mut grafik_jam = div()
        .flex()
        .flex_row()
        .items_end()
        .gap_1()
        .h(px(44.0))
        .pt_1();
    for j in 0..24usize {
        let ms = rekap.distribusi_jam.get(j).copied().unwrap_or(0);
        let h_px = if ms == 0 {
            3.0
        } else {
            ((ms as f32 / maks_jam as f32) * 38.0).max(5.0)
        };
        let is_puncak = rekap.jam_puncak == Some(j as u8) && ms > 0;
        let warna = if ms == 0 {
            theme::seg_empty()
        } else if is_puncak {
            theme::accent()
        } else {
            theme::muted()
        };
        grafik_jam = grafik_jam.child(div().flex_1().h(px(h_px)).bg(warna));
    }
    let skala_jam = div()
        .flex()
        .flex_row()
        .justify_between()
        .text_size(theme::ts_label())
        .font_family(theme::font_mono())
        .text_color(theme::muted())
        .child("00")
        .child("06")
        .child("12")
        .child("18")
        .child("23");

    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(theme::ts_label())
                .font_family(theme::font_mono())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(theme::muted())
                .child("RITME 24 JAM"),
        )
        .child(grafik_jam)
        .child(skala_jam)
}

#[inline(never)]
fn render_arsip_top_lists(
    rekap: &kaset_core::db::stats::RekapBulanan,
    cx: &mut Context<Root>,
) -> Div {
    // 01 TOP LAGU (Maks 5)
    let mut daftar_lagu = div().flex().flex_col().gap_1();
    if rekap.top_lagu.is_empty() {
        daftar_lagu = daftar_lagu.child(
            div()
                .text_xs()
                .font_family(theme::font_body())
                .text_color(theme::muted())
                .py_2()
                .child("Belum ada data lagu untuk bulan ini."),
        );
    } else {
        for (i, l) in rekap.top_lagu.iter().take(5).enumerate() {
            let vid = l.video_id.clone();
            daftar_lagu = daftar_lagu.child(
                div()
                    .id(SharedString::from(format!("arsip-top-lagu-{i}")))
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_2()
                    .py_1p5()
                    .hover(|s| s.bg(theme::panel_2()))
                    .on_click(cx.listener(move |this, _, _w, cx| {
                        this.putar_video_id(&vid, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_1()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme::font_mono())
                                    .text_color(theme::accent_text())
                                    .child(SharedString::from(format!("{:02}", i + 1))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_family(theme::font_body())
                                            .text_color(theme::ink())
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .line_clamp(1)
                                            .child(SharedString::from(l.judul.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(theme::font_body())
                                            .text_color(theme::muted())
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .line_clamp(1)
                                            .child(SharedString::from(l.artis.clone())),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .font_family(theme::font_mono())
                            .text_color(theme::muted())
                            .child(SharedString::from(format!(
                                "{}x \u{00B7} {}",
                                l.putaran,
                                fmt_durasi(l.total_ms)
                            ))),
                    ),
            );
        }
    }

    // 02 TOP ARTIS (Maks 5)
    let mut daftar_artis = div().flex().flex_col().gap_1();
    if rekap.top_artis.is_empty() {
        daftar_artis = daftar_artis.child(
            div()
                .text_xs()
                .font_family(theme::font_body())
                .text_color(theme::muted())
                .py_2()
                .child("Belum ada data artis untuk bulan ini."),
        );
    } else {
        for (i, a) in rekap.top_artis.iter().enumerate() {
            daftar_artis = daftar_artis.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_2()
                    .py_1p5()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_1()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme::font_mono())
                                    .text_color(theme::accent_text())
                                    .child(SharedString::from(format!("{:02}", i + 1))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_family(theme::font_body())
                                            .text_color(theme::ink())
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .line_clamp(1)
                                            .child(SharedString::from(a.artis.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(theme::font_mono())
                                            .text_color(theme::muted())
                                            .child(SharedString::from(format!(
                                                "{} lagu",
                                                a.jumlah_lagu
                                            ))),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .font_family(theme::font_mono())
                            .text_color(theme::muted())
                            .child(SharedString::from(format!(
                                "{}x \u{00B7} {}",
                                a.putaran,
                                fmt_durasi(a.total_ms)
                            ))),
                    ),
            );
        }
    }

    div()
        .flex()
        .flex_row()
        .gap_3()
        .child(
            ui::surface_card()
                .flex_1()
                .min_w(px(0.0))
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme::muted())
                                .child("01 // LAGU TERATAS"),
                        )
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .text_color(theme::muted())
                                .child(SharedString::from(format!(
                                    "{} ENTRI",
                                    rekap.top_lagu.len().min(5)
                                ))),
                        ),
                )
                .child(ui::card_rule())
                .child(daftar_lagu),
        )
        .child(
            ui::surface_card()
                .flex_1()
                .min_w(px(0.0))
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme::muted())
                                .child("02 // ARTIS TERATAS"),
                        )
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .text_color(theme::muted())
                                .child(SharedString::from(format!(
                                    "{} ENTRI",
                                    rekap.top_artis.len()
                                ))),
                        ),
                )
                .child(ui::card_rule())
                .child(daftar_artis),
        )
}

#[inline(never)]
fn render_arsip_pita(root: &Root, cx: &mut Context<Root>) -> Div {
    let mut wrap = div().flex().flex_col().gap_3();

    if root.stats_bulan_arsip.is_empty() {
        return wrap.child(
            ui::surface_card()
                .p_5()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(theme::ts_label())
                        .font_family(theme::font_mono())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(theme::accent_text())
                        .child("PITA // KOSONG"),
                )
                .child(
                    div()
                        .text_sm()
                        .font_family(theme::font_body())
                        .text_color(theme::muted())
                        .child("Belum ada arsip pita bulanan. Putar lagu untuk mulai merekam rangkuman bulananmu."),
                ),
        );
    }

    // Pemilih bulan (YYYY-MM)
    let mut bar_bulan = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1p5()
        .flex_wrap()
        .child(
            div()
                .text_size(theme::ts_label())
                .font_family(theme::font_mono())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(theme::muted())
                .pr_1()
                .child("PERIODE"),
        );

    for (idx, periode) in root.stats_bulan_arsip.iter().enumerate() {
        let aktif = root.stats_bulan_aktif.as_deref() == Some(periode.as_str());
        let p_click = periode.clone();
        bar_bulan = bar_bulan.child(
            div()
                .id(SharedString::from(format!("arsip-bulan-{idx}")))
                .cursor_pointer()
                .h(px(26.0))
                .px_2p5()
                .flex()
                .items_center()
                .text_size(theme::ts_label())
                .font_family(theme::font_mono())
                .font_weight(gpui::FontWeight::BOLD)
                .bg(if aktif {
                    theme::accent()
                } else {
                    theme::panel()
                })
                .border_1()
                .border_color(if aktif {
                    theme::accent()
                } else {
                    theme::line()
                })
                .text_color(if aktif {
                    theme::accent_ink()
                } else {
                    theme::muted()
                })
                .hover(|s| {
                    if aktif {
                        s.opacity(0.88)
                    } else {
                        s.bg(theme::panel_2()).text_color(theme::ink())
                    }
                })
                .on_click(cx.listener(move |this, _, _w, cx| {
                    this.stats_bulan_aktif = Some(p_click.clone());
                    muat_rekap_aktif(this);
                    cx.notify();
                }))
                .child(SharedString::from(fmt_label_bulan(periode))),
        );
    }
    wrap = wrap.child(bar_bulan);

    let Some(rekap) = root.stats_rekap.as_ref() else {
        return wrap.child(
            ui::surface_card().p_4().child(
                div()
                    .text_sm()
                    .font_family(theme::font_body())
                    .text_color(theme::muted())
                    .child("Pilih bulan untuk melihat arsip pita."),
            ),
        );
    };

    // Kartu Pita Kaset (Summary Header)
    let mut header_durasi = div()
        .flex()
        .flex_row()
        .items_baseline()
        .gap_3()
        .flex_wrap()
        .child(
            div()
                .text_size(px(32.0))
                .line_height(px(36.0))
                .font_family(theme::font_display())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(theme::ink())
                .child(SharedString::from(fmt_durasi(rekap.total_ms))),
        );

    if let Some(delta) = rekap.delta_total_ms_persen {
        let naik = delta >= 0.0;
        let teks_delta = if naik {
            format!("+{:.0}% vs bulan lalu", delta)
        } else {
            format!("{:.0}% vs bulan lalu", delta)
        };
        header_durasi = header_durasi.child(
            div()
                .px_2()
                .py_0p5()
                .border_1()
                .border_color(if naik { theme::accent() } else { theme::line() })
                .bg(theme::panel_2())
                .text_size(theme::ts_label())
                .font_family(theme::font_mono())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(if naik {
                    theme::accent_text()
                } else {
                    theme::muted()
                })
                .child(SharedString::from(teks_delta)),
        );
    }

    let hari_teraktif_teks = match &rekap.hari_teraktif {
        Some(tgl) => format!("{tgl} \u{00B7} {}", fmt_durasi(rekap.hari_teraktif_ms)),
        None => "-".to_string(),
    };
    let jam_puncak_teks = rekap
        .jam_puncak
        .map(fmt_jam_puncak)
        .unwrap_or_else(|| "-".to_string());

    let nama_playlist = format!("Arsip {}", fmt_nama_bulan_panjang(&rekap.periode));
    let ada_top_lagu = !rekap.top_lagu.is_empty();

    let kartu_pita = ui::surface_card()
        .rounded(px(2.0))
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .border_color(theme::accent())
        .child(render_jcard_header(rekap))
        .child(render_dual_reel(rekap))
        .child(header_durasi)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .px_3()
                .py_2()
                .bg(theme::panel_2())
                .border_1()
                .border_color(theme::line())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme::accent_text())
                                .child(SharedString::from(format!(
                                    "{} // {}",
                                    rekap.persona_kode, rekap.persona_judul
                                ))),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::font_body())
                                .text_color(theme::muted())
                                .child(SharedString::from(rekap.persona_subjudul.clone())),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .flex_wrap()
                .child(
                    kartu("PUTAR", format!("{}", rekap.jumlah_putar), "sesi lagu").rounded(px(2.0)),
                )
                .child(kartu("LAGU UNIK", format!("{}", rekap.lagu_unik), "judul").rounded(px(2.0)))
                .child(
                    kartu("ARTIS UNIK", format!("{}", rekap.artis_unik), "artis").rounded(px(2.0)),
                )
                .child(
                    kartu("HARI AKTIF", format!("{}", rekap.hari_aktif), "hari").rounded(px(2.0)),
                ),
        )
        .child(ui::card_rule())
        .child(
            div()
                .flex()
                .flex_row()
                .gap_6()
                .flex_wrap()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme::muted())
                                .child("HARI TERAKTIF"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::font_mono())
                                .text_color(theme::ink())
                                .child(SharedString::from(hari_teraktif_teks)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_size(theme::ts_label())
                                .font_family(theme::font_mono())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme::muted())
                                .child("JAM PUNCAK"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme::font_mono())
                                .text_color(theme::accent_text())
                                .child(SharedString::from(jam_puncak_teks)),
                        ),
                ),
        )
        .child(render_hourly_rhythm(rekap))
        .child(ui::card_rule())
        .child({
            let nama_pl = nama_playlist.clone();
            let mut aksi = div().flex().flex_row().gap_2().flex_wrap();
            if ada_top_lagu {
                aksi = aksi
                    .child(
                        div()
                            .id("arsip-putar-top")
                            .cursor_pointer()
                            .h(px(28.0))
                            .px_3()
                            .flex()
                            .items_center()
                            .bg(theme::accent())
                            .border_1()
                            .border_color(theme::accent())
                            .text_size(theme::ts_label())
                            .font_family(theme::font_mono())
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::accent_ink())
                            .hover(|s| s.opacity(0.88))
                            .on_click(cx.listener(|this, _, _w, cx| {
                                this.putar_top_arsip(cx);
                            }))
                            .child("PUTAR LAGU TERATAS"),
                    )
                    .child(
                        ui::ghost("arsip-simpan-pl", "SIMPAN PLAYLIST").on_click(cx.listener(
                            move |this, _, _w, cx| {
                                this.simpan_playlist_arsip(nama_pl.clone(), cx);
                            },
                        )),
                    );
            }
            aksi.child(
                ui::ghost("arsip-export-png", "EXPORT PNG").on_click(cx.listener(
                    |this, _, _w, cx| {
                        ekspor_kartu_png(this);
                        cx.notify();
                    },
                )),
            )
        });

    wrap = wrap.child(kartu_pita);
    wrap.child(render_arsip_top_lists(rekap, cx))
}

fn lerp(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    Hsla {
        h: a.h + (b.h - a.h) * t,
        s: a.s + (b.s - a.s) * t,
        l: a.l + (b.l - a.l) * t,
        a: 1.0,
    }
}
