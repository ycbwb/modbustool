export type RegisterDataType = "uint16" | "int16" | "uint32" | "int32" | "float32";
export type WordOrder = "ABCD" | "CDAB";

export interface DecodedRegisterValue {
  addressOffset: number;
  registers: number[];
  value: string;
  hex: string;
  binary: string;
}

export function decodeRegisters(
  registers: number[],
  dataType: RegisterDataType,
  wordOrder: WordOrder,
): DecodedRegisterValue[] {
  if (dataType === "uint16" || dataType === "int16") {
    return registers.map((register, index) => ({
      addressOffset: index,
      registers: [register],
      value: decode16Bit(register, dataType),
      hex: formatDecodedHex([register], dataType, wordOrder),
      binary: formatDecodedBinary([register], dataType, wordOrder),
    }));
  }

  const decoded: DecodedRegisterValue[] = [];
  for (let index = 0; index < registers.length; index += 2) {
    const pair = registers.slice(index, index + 2);
    if (pair.length < 2) {
      decoded.push({
        addressOffset: index,
        registers: pair,
        value: "Incomplete",
        hex: "Incomplete",
        binary: "Incomplete",
      });
      continue;
    }

    decoded.push({
      addressOffset: index,
      registers: pair,
      value: decode32Bit(pair[0], pair[1], dataType, wordOrder),
      hex: formatDecodedHex(pair, dataType, wordOrder),
      binary: formatDecodedBinary(pair, dataType, wordOrder),
    });
  }

  return decoded;
}

export function formatRegisterHex(register: number): string {
  return `0x${(register & 0xffff).toString(16).toUpperCase().padStart(4, "0")}`;
}

export function formatDecodedHex(
  registers: number[],
  dataType: RegisterDataType,
  wordOrder: WordOrder,
): string {
  const bitWidth = dataType === "uint16" || dataType === "int16" ? 16 : 32;
  const value = composeRawValue(registers, bitWidth, wordOrder);
  if (value === null) {
    return "Incomplete";
  }

  return `0x${value.toString(16).toUpperCase().padStart(bitWidth / 4, "0")}`;
}

export function formatDecodedBinary(
  registers: number[],
  dataType: RegisterDataType,
  wordOrder: WordOrder,
): string {
  const bitWidth = dataType === "uint16" || dataType === "int16" ? 16 : 32;
  const value = composeRawValue(registers, bitWidth, wordOrder);
  if (value === null) {
    return "Incomplete";
  }

  return groupBinary(value.toString(2).padStart(bitWidth, "0"));
}

function decode16Bit(register: number, dataType: "uint16" | "int16"): string {
  const value = register & 0xffff;
  if (dataType === "uint16") {
    return value.toString();
  }

  return (value & 0x8000 ? value - 0x10000 : value).toString();
}

function decode32Bit(
  firstRegister: number,
  secondRegister: number,
  dataType: "uint32" | "int32" | "float32",
  wordOrder: WordOrder,
): string {
  const [highWord, lowWord] =
    wordOrder === "ABCD" ? [firstRegister, secondRegister] : [secondRegister, firstRegister];
  const unsigned = ((highWord & 0xffff) * 0x10000 + (lowWord & 0xffff)) >>> 0;

  if (dataType === "uint32") {
    return unsigned.toString();
  }

  if (dataType === "int32") {
    return (unsigned > 0x7fffffff ? unsigned - 0x100000000 : unsigned).toString();
  }

  const buffer = new ArrayBuffer(4);
  const view = new DataView(buffer);
  view.setUint32(0, unsigned, false);
  return formatFloat(view.getFloat32(0, false));
}

function composeRawValue(registers: number[], bitWidth: 16 | 32, wordOrder: WordOrder): number | null {
  if (bitWidth === 16) {
    return registers.length >= 1 ? registers[0] & 0xffff : null;
  }

  if (registers.length < 2) {
    return null;
  }

  const [highWord, lowWord] =
    wordOrder === "ABCD" ? [registers[0], registers[1]] : [registers[1], registers[0]];
  return (((highWord & 0xffff) * 0x10000 + (lowWord & 0xffff)) >>> 0);
}

function groupBinary(binary: string): string {
  return binary.match(/.{1,4}/g)?.join(" ") ?? binary;
}

function formatFloat(value: number): string {
  if (!Number.isFinite(value)) {
    return value.toString();
  }

  const normalized = Object.is(value, -0) ? 0 : value;
  return Number.parseFloat(normalized.toPrecision(7)).toString();
}
