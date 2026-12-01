export const writeModes = {
  default: 0, "single-packet": 1, chunked: 2, "ivt-ff03": 3, "custom-flow": 1000,
} as const;
export type WriteMode = keyof typeof writeModes;
export const bleProfiles = { auto: 0, "ivt-ff00": 1, "fsc-uart": 2, custom: 1000 } as const;
export type BleProfile = keyof typeof bleProfiles;
export interface FlowDecision {
  creditDelta?: number;
  newMtu?: number;
}
export interface CustomFlowConfig {
  initialCredits: number;
  initialMtu?: number;
  parsePacket(packet: Uint8Array): FlowDecision;
}
