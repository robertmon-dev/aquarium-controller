import type { WaterLevelMetricsDto } from "@aquarium/api-client";
import { translator } from "@aquarium/i18n";
import { waterLevelSchematic } from "@aquarium/view-model";
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { WaterLevelSchematic } from "./WaterLevelSchematic";

afterEach(cleanup);

const t = translator("en");

const levels: WaterLevelMetricsDto = {
  sump_mechanical: { wet: true, faulty: false },
  sump_biological: { wet: true, faulty: true },
  sump_pump: { wet: true, faulty: false },
  main_tank: { wet: true, faulty: false },
  sump_reserve: { wet: true, faulty: false },
  sump_return_level: { wet: true, faulty: false },
  reservoir_ready: { wet: true, faulty: false },
  reservoir_full: { wet: false, faulty: false },
  sensors_healthy: true,
};

describe("WaterLevelSchematic", () => {
  it("labels every sensor with its state", () => {
    render(<WaterLevelSchematic data={waterLevelSchematic(levels, undefined, t)} labels={t} />);

    expect(screen.getAllByText("wet", { selector: "text" })).toHaveLength(6);
    expect(screen.getAllByText("dry", { selector: "text" })).toHaveLength(1);
    expect(screen.getAllByText("faulty", { selector: "text" })).toHaveLength(1);
    expect(screen.getByText("water change", { selector: "text" })).toBeTruthy();
  });

  it("draws water only where the fill is known", () => {
    const { container } = render(
      <WaterLevelSchematic data={waterLevelSchematic(levels, undefined, t)} labels={t} />,
    );

    expect(container.querySelectorAll(".water-schematic__water")).toHaveLength(4);
    expect(container.querySelectorAll(".water-schematic__hatch")).toHaveLength(1);
  });

  it("dims the drawing and drops the states without data", () => {
    const { container } = render(
      <WaterLevelSchematic
        data={waterLevelSchematic({ ...levels, available: false }, undefined, t)}
        labels={t}
      />,
    );

    expect(container.querySelector(".water-schematic--unavailable")).not.toBeNull();
    expect(container.querySelectorAll(".water-schematic__water")).toHaveLength(0);
    expect(container.querySelectorAll(".water-schematic__state")).toHaveLength(0);
    expect(container.querySelectorAll(".water-schematic__hatch")).toHaveLength(0);
    expect(screen.queryByText("wet", { selector: "text" })).toBeNull();
  });

  it("explains the markers in a legend", () => {
    render(<WaterLevelSchematic data={waterLevelSchematic(levels, undefined, t)} labels={t} />);

    const legend = screen.getByRole("list", { name: "sensor states" });
    expect(legend.textContent).toBe("wetdryfaulty");
  });
});
