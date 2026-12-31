import type { FloatsMetricsDto, FloodStatus, WaterLevelMetricsDto } from "@aquarium/api-client";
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

const floats: FloatsMetricsDto = {
  available: true,
  sump_min: "ok",
  sump_max: "tripped",
  reservoir_min: "ok",
  reservoir_max: "ok",
  power_suspect: false,
  suspect_sensors: [],
};

const flood: FloodStatus = { probes: { reservoir: true, sump: false }, latched: true };

describe("WaterLevelSchematic", () => {
  it("labels every sensor with its state", () => {
    render(<WaterLevelSchematic data={waterLevelSchematic(levels, undefined, undefined, t)} labels={t} />);

    expect(screen.getAllByText("wet", { selector: "text" })).toHaveLength(6);
    expect(screen.getAllByText("dry", { selector: "text" })).toHaveLength(1);
    expect(screen.getAllByText("faulty", { selector: "text" })).toHaveLength(1);
    expect(screen.getByText("water change", { selector: "text" })).toBeTruthy();
  });

  it("draws water only where the fill is known", () => {
    const { container } = render(
      <WaterLevelSchematic data={waterLevelSchematic(levels, undefined, undefined, t)} labels={t} />,
    );

    expect(container.querySelectorAll(".water-schematic__water")).toHaveLength(4);
    expect(container.querySelectorAll(".water-schematic__hatch")).toHaveLength(1);
  });

  it("dims the drawing and drops the states without data", () => {
    const { container } = render(
      <WaterLevelSchematic
        data={waterLevelSchematic({ ...levels, available: false }, undefined, undefined, t)}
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
    render(<WaterLevelSchematic data={waterLevelSchematic(levels, undefined, undefined, t)} labels={t} />);

    const legend = screen.getByRole("list", { name: "sensor states" });
    expect(legend.textContent).toBe("wetdryfaulty");
  });

  it("lists the float markers in the legend when floats are drawn", () => {
    render(<WaterLevelSchematic data={waterLevelSchematic(levels, floats, undefined, t)} labels={t} />);

    const legend = screen.getByRole("list", { name: "sensor states" });
    expect(legend.textContent).toBe("wetdryfaultyfloat normalfloat alarm");
  });

  it("draws the floats with their state", () => {
    const { container } = render(
      <WaterLevelSchematic data={waterLevelSchematic(levels, floats, undefined, t)} labels={t} />,
    );

    expect(container.querySelectorAll(".water-schematic__float")).toHaveLength(4);
    expect(screen.getAllByText("float min", { selector: "text" })).toHaveLength(2);
    expect(screen.getAllByText("up", { selector: "text" })).toHaveLength(3);
    expect(screen.getByText("down", { selector: "text" })).toBeTruthy();
    expect(container.querySelectorAll(".water-schematic__float--tripped")).toHaveLength(1);
  });

  it("raises the water to a tripped maximum float", () => {
    const { container } = render(
      <WaterLevelSchematic data={waterLevelSchematic(levels, floats, undefined, t)} labels={t} />,
    );

    const water = [...container.querySelectorAll(".water-schematic__water")].find(
      (rect) => rect.getAttribute("x") === "331",
    );
    expect(water?.getAttribute("y")).toBe("138");
  });

  it("dims the floats without readings", () => {
    const { container } = render(
      <WaterLevelSchematic
        data={waterLevelSchematic(levels, { ...floats, available: false }, undefined, t)}
        labels={t}
      />,
    );

    expect(container.querySelectorAll(".water-schematic__float--unknown")).toHaveLength(4);
    expect(screen.queryByText("up", { selector: "text" })).toBeNull();
  });

  it("draws the flood probes on the floor with their state", () => {
    const { container } = render(
      <WaterLevelSchematic
        data={waterLevelSchematic(levels, undefined, flood, t)}
        labels={t}
      />,
    );

    expect(container.querySelector(".water-schematic__floor")).not.toBeNull();
    expect(container.querySelectorAll(".water-schematic__probe")).toHaveLength(2);
    expect(container.querySelectorAll(".water-schematic__probe--flooded")).toHaveLength(1);
    expect(screen.getAllByText("flood probe", { selector: "text" })).toHaveLength(2);
  });

  it("dims the flood probes without a reading", () => {
    const { container } = render(
      <WaterLevelSchematic
        data={waterLevelSchematic(levels, undefined, { probes: null, latched: false }, t)}
        labels={t}
      />,
    );

    expect(container.querySelectorAll(".water-schematic__probe--unknown")).toHaveLength(2);
  });

  it("draws no floor or probes without flood data", () => {
    const { container } = render(
      <WaterLevelSchematic data={waterLevelSchematic(levels, undefined, undefined, t)} labels={t} />,
    );

    expect(container.querySelector(".water-schematic__floor")).toBeNull();
    expect(container.querySelectorAll(".water-schematic__probe")).toHaveLength(0);
  });

  it("lists the flood probes in the legend when they are drawn", () => {
    render(
      <WaterLevelSchematic
        data={waterLevelSchematic(levels, undefined, flood, t)}
        labels={t}
      />,
    );

    const legend = screen.getByRole("list", { name: "sensor states" });
    expect(legend.textContent).toBe("wetdryfaultyprobe dryprobe flooded");
  });

  it("puts the probes after the floats in the legend", () => {
    render(
      <WaterLevelSchematic data={waterLevelSchematic(levels, floats, flood, t)} labels={t} />,
    );

    const legend = screen.getByRole("list", { name: "sensor states" });
    expect(legend.textContent).toBe("wetdryfaultyfloat normalfloat alarmprobe dryprobe flooded");
  });
});
