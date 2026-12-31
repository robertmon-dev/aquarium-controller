import { z } from "zod";
import type { ClockDto } from "./generated";

export const CLOCK_PATH = "/api/auth/clock";

export const clockSchema = z.object({
  boot: z.string().regex(/^[0-9a-f]{16}$/),
  now: z.number().int().nonnegative().max(0xffffffff),
});

export interface DeviceTime {
  boot: string;
  ts: number;
}

interface KnownClock {
  boot: string;
  offsetS: number;
}

export class Clocks {
  private readonly known = new Map<string, KnownClock>();
  private readonly nowS: () => number;

  constructor(nowS: () => number = () => Date.now() / 1000) {
    this.nowS = nowS;
  }

  read(origin: string): DeviceTime | null {
    const known = this.known.get(origin);
    return known ? this.timeFrom(known) : null;
  }

  learn(origin: string, clock: ClockDto): DeviceTime {
    const known = { boot: clock.boot, offsetS: clock.now - this.nowS() };
    this.known.set(origin, known);
    return this.timeFrom(known);
  }

  forget(origin: string): void {
    this.known.delete(origin);
  }

  private timeFrom(known: KnownClock): DeviceTime {
    return {
      boot: known.boot,
      ts: Math.max(0, Math.round(this.nowS() + known.offsetS)),
    };
  }
}

export const clocks = new Clocks();
