import { describe, expect, it } from "vitest";
import { parseNativeAudioDetail } from "./nativeAudioEvent";

describe("parseNativeAudioDetail", () => {
  it("menerima objek langsung dari desktop", () => {
    expect(parseNativeAudioDetail({ type: "time", pos: 10, dur: 200 })).toEqual({
      type: "time",
      pos: 10,
      dur: 200,
      message: undefined,
    });
  });

  it("mem-parse string JSON dari Android", () => {
    expect(parseNativeAudioDetail('{"type":"error","message":"gagal \\"putar\\""}')).toEqual({
      type: "error",
      pos: undefined,
      dur: undefined,
      message: 'gagal "putar"',
    });
  });

  it("menolak string yang bukan JSON", () => {
    expect(parseNativeAudioDetail("window.alert(1)")).toBeNull();
    expect(parseNativeAudioDetail('{"type":"ended"} ; alert(1)')).toBeNull();
    expect(parseNativeAudioDetail("")).toBeNull();
  });

  it("menolak payload tanpa type", () => {
    expect(parseNativeAudioDetail({})).toBeNull();
    expect(parseNativeAudioDetail({ type: 42 })).toBeNull();
    expect(parseNativeAudioDetail(null)).toBeNull();
  });
});
