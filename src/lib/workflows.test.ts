/**
 * Penjaga konfigurasi CI.
 *
 * Workflow YAML tidak dijalankan di lokal, jadi aturan keamanannya diuji
 * sebagai teks: izin minimal, aksi dipin ke SHA, dan `npm ci` tanpa script
 * pihak ketiga.
 */
import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const WORKFLOW_DIR = resolve(__dirname, "../../.github/workflows");

function baca(nama: string): string {
  return readFileSync(resolve(WORKFLOW_DIR, nama), "utf8");
}

const WORKFLOW_FILES = readdirSync(WORKFLOW_DIR)
  .filter((f) => f.endsWith(".yml") || f.endsWith(".yaml"))
  .sort();

const ANDROID_NATIVE = baca("build-android-native.yml");
const CI = baca("ci.yml");
const RELEASE_DESKTOP = baca("release-desktop.yml");
const SEMUA = WORKFLOW_FILES.map((nama) => ({ nama, isi: baca(nama) }));

describe.each([
  ["build-android-native.yml", ANDROID_NATIVE],
  ["ci.yml", CI],
  ["release-desktop.yml", RELEASE_DESKTOP],
])("%s", (_nama, isi) => {
  it("memberi izin baca di level workflow", () => {
    expect(isi).toMatch(/^permissions:\n {2}contents: read$/m);
    expect(isi).not.toMatch(/^permissions:\n {2}contents: write$/m);
  });
});

describe("ci.yml", () => {
  it("memasang dependency tanpa menjalankan script paket", () => {
    expect(CI).toContain("npm ci --ignore-scripts");
    expect(CI).not.toMatch(/run: npm ci\s*$/m);
  });

  it("punya job audit", () => {
    expect(CI).toMatch(/^ {2}audit:/m);
    expect(CI).toContain("cargo audit");
    expect(CI).toContain("npm audit");
  });
});

describe("pin SHA untuk action", () => {
  // Dua action resmi ini masih memakai tag mayor di workflow saat ini.
  const bertag = new Set(["actions/cache@v4", "actions/download-artifact@v4"]);

  it("tidak ada `uses` yang memakai tag bergerak di luar pengecualian", () => {
    expect(WORKFLOW_FILES.length).toBeGreaterThan(0);
    for (const { nama, isi } of SEMUA) {
      const baris = isi.split("\n").filter((l) => /^\s*-?\s*uses:/.test(l));
      expect(baris.length, `${nama} tidak punya uses:`).toBeGreaterThan(0);
      for (const l of baris) {
        const acuan = l.split("uses:")[1]?.trim() ?? "";
        if (bertag.has(acuan)) continue;
        expect(acuan, `${nama}: action belum dipin: ${acuan}`).toMatch(/@[0-9a-f]{40}\b/);
      }
    }
  });
});

describe("build-android-native.yml", () => {
  it("menjalankan kompilasi Kotlin pada pull_request dan fail-fast keystore pada release", () => {
    expect(ANDROID_NATIVE).toMatch(/^\s*pull_request:/m);
    expect(ANDROID_NATIVE).toContain("compileReleaseKotlin");
    expect(ANDROID_NATIVE).toContain("ANDROID_KEYSTORE_BASE64");
  });
});

describe("release-desktop.yml", () => {
  it("menulis SHA256SUMS.txt dari aset rilis dengan nama berkas dasar", () => {
    // Checksum harus merujuk nama berkas yang diunggah, bukan path direktori
    // sementara; verifikasi pembaruan desktop mencocokkan nama itu.
    expect(RELEASE_DESKTOP).toContain("cd release-assets");
    expect(RELEASE_DESKTOP).toContain("> SHA256SUMS.txt");
    expect(RELEASE_DESKTOP).toContain('"Kaset-Setup-${VER}-x64.exe"');
    expect(RELEASE_DESKTOP).toContain('"Kaset-${VER}-arm64.apk"');
  });

  it("checkout memakai tag input saat workflow_dispatch", () => {
    expect(RELEASE_DESKTOP).toContain("ref: ${{ inputs.tag || github.ref }}");
  });
});
