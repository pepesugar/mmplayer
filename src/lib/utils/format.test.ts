import { describe, expect, it } from "vitest";
import {
  clamp,
  findActiveLyricIndex,
  formatAudioMetadata,
  formatChannelMode,
  formatDuration,
  formatSampleRate,
  pluralize,
} from "./format";

describe("formatDuration", () => {
  it("formats sub-hour durations as m:ss", () => {
    expect(formatDuration(0)).toBe("0:00");
    expect(formatDuration(45000)).toBe("0:45");
    expect(formatDuration(202000)).toBe("3:22");
  });

  it("formats hour+ durations as h:mm:ss", () => {
    expect(formatDuration(3661000)).toBe("1:01:01");
  });

  it("handles negative and non-finite inputs safely", () => {
    expect(formatDuration(-100)).toBe("0:00");
    expect(formatDuration(Number.NaN)).toBe("0:00");
  });
});

describe("pluralize", () => {
  const forms = ["трек", "трека", "треков"] as const;

  it("picks correct Russian plural forms", () => {
    expect(pluralize(1, forms)).toBe("1 трек");
    expect(pluralize(2, forms)).toBe("2 трека");
    expect(pluralize(5, forms)).toBe("5 треков");
    expect(pluralize(11, forms)).toBe("11 треков");
    expect(pluralize(21, forms)).toBe("21 трек");
    expect(pluralize(24, forms)).toBe("24 трека");
  });
});

describe("findActiveLyricIndex", () => {
  const lines = [
    { timeMs: 0 },
    { timeMs: 12000 },
    { timeMs: 24000 },
  ];

  it("returns active line for current timestamp", () => {
    expect(findActiveLyricIndex(lines, 0)).toBe(0);
    expect(findActiveLyricIndex(lines, 11999)).toBe(0);
    expect(findActiveLyricIndex(lines, 12000)).toBe(1);
    expect(findActiveLyricIndex(lines, 50000)).toBe(2);
  });

  it("returns -1 when no timed lines match", () => {
    expect(findActiveLyricIndex([{ timeMs: null }], 1000)).toBe(-1);
  });
});

describe("clamp", () => {
  it("clamps values into [min, max]", () => {
    expect(clamp(5, 0, 10)).toBe(5);
    expect(clamp(-3, 0, 10)).toBe(0);
    expect(clamp(15, 0, 10)).toBe(10);
  });
});

describe("audio metadata formatting", () => {
  it("formats sample rates cleanly", () => {
    expect(formatSampleRate(44100)).toBe("44.1kHz");
    expect(formatSampleRate(48000)).toBe("48kHz");
    expect(formatSampleRate(96000)).toBe("96kHz");
    expect(formatSampleRate(null)).toBeNull();
    expect(formatSampleRate(0)).toBeNull();
  });

  it("formats channel counts to channel mode labels", () => {
    expect(formatChannelMode(1)).toBe("Mono");
    expect(formatChannelMode(2)).toBe("Stereo");
    expect(formatChannelMode(6)).toBe("5.1");
    expect(formatChannelMode(8)).toBe("7.1");
    expect(formatChannelMode(4)).toBe("4ch");
    expect(formatChannelMode(null)).toBeNull();
  });

  it("formats lossless FLAC metadata with bit depth, sample rate, bitrate, and channels", () => {
    expect(
      formatAudioMetadata({
        codec: "FLAC",
        bitDepth: 16,
        sampleRate: 44100,
        bitrateKbps: 950,
        channels: 2,
      })
    ).toBe("FLAC 16bit/44.1kHz · 950 kbps · Stereo");
  });

  it("formats lossy MP3 metadata with bitrate, sample rate, and channels", () => {
    expect(
      formatAudioMetadata({
        format: "mp3",
        bitDepth: null,
        sampleRate: 44100,
        bitrateKbps: 320,
        channels: 2,
      })
    ).toBe("MP3 · 320 kbps · 44.1kHz · Stereo");
  });

  it("omits missing fields cleanly", () => {
    expect(
      formatAudioMetadata({
        format: "flac",
        bitDepth: 16,
        sampleRate: 44100,
        bitrateKbps: null,
        channels: 2,
      })
    ).toBe("FLAC 16bit/44.1kHz · Stereo");
    expect(formatAudioMetadata({ format: "opus" })).toBe("OPUS");
  });
});
