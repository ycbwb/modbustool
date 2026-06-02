import { describe, expect, it } from "vitest";
import { decodeRegisters, formatDecodedBinary, formatDecodedHex } from "./modbusDecode";

describe("decodeRegisters", () => {
  it("decodes 16-bit register values", () => {
    expect(decodeRegisters([0xffff], "uint16", "ABCD")).toEqual([
      {
        addressOffset: 0,
        registers: [0xffff],
        value: "65535",
        hex: "0xFFFF",
        binary: "1111 1111 1111 1111",
      },
    ]);

    expect(decodeRegisters([0xffff], "int16", "ABCD")).toEqual([
      {
        addressOffset: 0,
        registers: [0xffff],
        value: "-1",
        hex: "0xFFFF",
        binary: "1111 1111 1111 1111",
      },
    ]);
  });

  it("decodes 32-bit integers with configurable word order", () => {
    expect(decodeRegisters([0x1234, 0x5678], "uint32", "ABCD")).toEqual([
      {
        addressOffset: 0,
        registers: [0x1234, 0x5678],
        value: "305419896",
        hex: "0x12345678",
        binary: "0001 0010 0011 0100 0101 0110 0111 1000",
      },
    ]);

    expect(decodeRegisters([0x1234, 0x5678], "uint32", "CDAB")).toEqual([
      {
        addressOffset: 0,
        registers: [0x1234, 0x5678],
        value: "1450709556",
        hex: "0x56781234",
        binary: "0101 0110 0111 1000 0001 0010 0011 0100",
      },
    ]);

    expect(decodeRegisters([0xffff, 0xfffe], "int32", "ABCD")).toEqual([
      {
        addressOffset: 0,
        registers: [0xffff, 0xfffe],
        value: "-2",
        hex: "0xFFFFFFFE",
        binary: "1111 1111 1111 1111 1111 1111 1111 1110",
      },
    ]);
  });

  it("decodes 32-bit floating point values", () => {
    expect(decodeRegisters([0x3f80, 0x0000], "float32", "ABCD")).toEqual([
      {
        addressOffset: 0,
        registers: [0x3f80, 0x0000],
        value: "1",
        hex: "0x3F800000",
        binary: "0011 1111 1000 0000 0000 0000 0000 0000",
      },
    ]);
  });

  it("marks incomplete 32-bit register groups", () => {
    expect(decodeRegisters([0x1234, 0x5678, 0x9abc], "uint32", "ABCD")).toEqual([
      {
        addressOffset: 0,
        registers: [0x1234, 0x5678],
        value: "305419896",
        hex: "0x12345678",
        binary: "0001 0010 0011 0100 0101 0110 0111 1000",
      },
      {
        addressOffset: 2,
        registers: [0x9abc],
        value: "Incomplete",
        hex: "Incomplete",
        binary: "Incomplete",
      },
    ]);
  });
});

describe("decoded value formatters", () => {
  it("formats 16-bit decoded values as hex and binary", () => {
    expect(formatDecodedHex([0x00ff], "uint16", "ABCD")).toBe("0x00FF");
    expect(formatDecodedBinary([0x00ff], "uint16", "ABCD")).toBe("0000 0000 1111 1111");
  });

  it("formats 32-bit decoded values with word order", () => {
    expect(formatDecodedHex([0x1234, 0x5678], "uint32", "ABCD")).toBe("0x12345678");
    expect(formatDecodedBinary([0x1234, 0x5678], "uint32", "CDAB")).toBe(
      "0101 0110 0111 1000 0001 0010 0011 0100",
    );
  });

  it("formats float32 as its raw IEEE-754 bit pattern", () => {
    expect(formatDecodedHex([0x3f80, 0x0000], "float32", "ABCD")).toBe("0x3F800000");
    expect(formatDecodedBinary([0x3f80, 0x0000], "float32", "ABCD")).toBe(
      "0011 1111 1000 0000 0000 0000 0000 0000",
    );
  });

  it("marks incomplete decoded formats", () => {
    expect(formatDecodedHex([0x9abc], "uint32", "ABCD")).toBe("Incomplete");
    expect(formatDecodedBinary([0x9abc], "uint32", "ABCD")).toBe("Incomplete");
  });
});
