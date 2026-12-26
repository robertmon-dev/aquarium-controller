import type { Translate } from "@aquarium/i18n";
import type {
  SchematicChamber,
  SchematicFloat,
  SchematicProbe,
  SchematicSensor,
  WaterLevelSchematicData,
} from "@aquarium/view-model";
import { useId } from "react";
import { bem } from "@/components/utility/bem";
import {
  BAFFLES,
  CAPTIONS,
  CHAMBER_BOXES,
  FLOAT_Y,
  FLOOR,
  LABEL_OFFSET,
  MARKER_OFFSET,
  PIPES,
  POINT_Y,
  PROBE_LABEL_Y,
  PROBE_STATE_Y,
  PROBE_X,
  SENSOR_Y,
  VIEW_BOX,
  WALLS,
} from "./geometry";
import "./WaterLevelSchematic.scss";

function SensorMarker({ sensor, x }: { sensor: SchematicSensor; x: number }) {
  const y = SENSOR_Y[sensor.role];
  const filled = sensor.state === "wet" || sensor.state === "faulty";
  return (
    <g className={bem("water-schematic__marker", [sensor.state])}>
      <circle cx={x} cy={y} r={filled ? 6 : 5} />
      {sensor.state === "faulty" ? (
        <text className="water-schematic__bang" x={x} y={y + 3.5} textAnchor="middle">
          !
        </text>
      ) : null}
    </g>
  );
}

function FloatMarker({ float, x }: { float: SchematicFloat; x: number }) {
  return (
    <rect
      className={bem("water-schematic__float", [float.state])}
      x={x - 6}
      y={FLOAT_Y[float.role] - 4}
      width={12}
      height={8}
      rx={2}
    />
  );
}

function FloodProbe({ probe }: { probe: SchematicProbe }) {
  const x = PROBE_X[probe.zone];
  const y = FLOOR.y;
  return (
    <g>
      <polygon
        className={bem("water-schematic__probe", [probe.state])}
        points={`${x},${y - 6} ${x + 6},${y} ${x},${y + 6} ${x - 6},${y}`}
      />
      <text className="water-schematic__label" x={x} y={PROBE_LABEL_Y} textAnchor="middle">
        {probe.label}
      </text>
      {probe.stateLabel ? (
        <text
          className={bem("water-schematic__state", [`probe-${probe.state}`])}
          x={x}
          y={PROBE_STATE_Y}
          textAnchor="middle"
        >
          {probe.stateLabel}
        </text>
      ) : null}
    </g>
  );
}

function PointLabel({
  x,
  y,
  label,
  stateLabel,
  tone,
}: {
  x: number;
  y: number;
  label: string;
  stateLabel: string | null;
  tone: string;
}) {
  return (
    <>
      <text className="water-schematic__label" x={x} y={y - 2}>
        {label}
      </text>
      {stateLabel ? (
        <text className={bem("water-schematic__state", [tone])} x={x} y={y + 11}>
          {stateLabel}
        </text>
      ) : null}
    </>
  );
}

function Chamber({ chamber, hatch }: { chamber: SchematicChamber; hatch: string }) {
  const box = CHAMBER_BOXES[chamber.id];
  const markerX = box.x + MARKER_OFFSET;
  const labelX = box.x + LABEL_OFFSET;
  const top = Math.min(...chamber.sensors.map((s) => SENSOR_Y[s.role]));
  const surface =
    chamber.fill !== null && chamber.fill !== "unknown" ? POINT_Y[chamber.fill] : null;
  const faulty = chamber.sensors.some((s) => s.state === "faulty");

  return (
    <g>
      {surface !== null ? (
        <>
          <rect
            className="water-schematic__water"
            x={box.x + 1}
            y={surface}
            width={box.width - 2}
            height={box.bottom - 1 - surface}
          />
          <line
            className="water-schematic__surface"
            x1={box.x + 1}
            x2={box.x + box.width - 1}
            y1={surface}
            y2={surface}
          />
        </>
      ) : null}
      {faulty ? (
        <rect
          className="water-schematic__hatch"
          x={box.x + 1}
          y={top - 12}
          width={box.width - 2}
          height={box.bottom - 1 - (top - 12)}
          fill={`url(#${hatch})`}
        />
      ) : null}
      {chamber.sensors.map((sensor) => {
        const y = SENSOR_Y[sensor.role];
        return (
          <g key={sensor.role}>
            <SensorMarker sensor={sensor} x={markerX} />
            <PointLabel
              x={labelX}
              y={y}
              label={sensor.label}
              stateLabel={sensor.stateLabel}
              tone={sensor.state}
            />
          </g>
        );
      })}
      {chamber.floats.map((float) => (
        <g key={float.role}>
          <FloatMarker float={float} x={markerX} />
          <PointLabel
            x={labelX}
            y={FLOAT_Y[float.role]}
            label={float.label}
            stateLabel={float.stateLabel}
            tone={`float-${float.state}`}
          />
        </g>
      ))}
    </g>
  );
}

export function WaterLevelSchematic({
  data,
  labels: t,
}: {
  data: WaterLevelSchematicData;
  labels: Translate;
}) {
  const id = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const hatch = `water-hatch-${id}`;
  const arrow = `water-arrow-${id}`;
  const hasFloats = Object.values(data.chambers).some((chamber) => chamber.floats.length > 0);
  const hasProbes = data.probes.length > 0;

  return (
    <div className={bem("water-schematic", data.available ? [] : ["unavailable"])}>
      <div className="water-schematic__canvas">
        <svg viewBox={VIEW_BOX} role="img" aria-label={`${data.title}: ${data.statusLabel}`}>
          <defs>
            <pattern
              id={hatch}
              width="6"
              height="6"
              patternUnits="userSpaceOnUse"
              patternTransform="rotate(45)"
            >
              <line className="water-schematic__hatch-line" x1="3" y1="0" x2="3" y2="6" />
            </pattern>
            <marker
              id={arrow}
              viewBox="0 0 10 10"
              refX="8"
              refY="5"
              markerWidth="6"
              markerHeight="6"
              orient="auto"
            >
              <path className="water-schematic__arrow" d="M0 0 L10 5 L0 10 z" />
            </marker>
          </defs>

          {(Object.keys(PIPES) as (keyof typeof PIPES)[]).map((pipe) => {
            const { d, label } = PIPES[pipe];
            return (
              <g key={pipe}>
                <path className="water-schematic__pipe" d={d} markerEnd={`url(#${arrow})`} />
                <text
                  className="water-schematic__pipe-label"
                  x={label.x}
                  y={label.y}
                  textAnchor={label.anchor}
                >
                  {t(`water.schematic.${pipe}`)}
                </text>
              </g>
            );
          })}

          {Object.values(data.chambers).map((chamber) => (
            <Chamber key={chamber.id} chamber={chamber} hatch={hatch} />
          ))}

          {WALLS.map((d) => (
            <path key={d} className="water-schematic__wall" d={d} />
          ))}
          {BAFFLES.map((b) => (
            <line
              key={b.x}
              className="water-schematic__baffle"
              x1={b.x}
              x2={b.x}
              y1={b.top}
              y2={b.bottom}
            />
          ))}

          {hasProbes ? (
            <>
              <path className="water-schematic__floor" d={FLOOR.d} />
              {data.probes.map((probe) => (
                <FloodProbe key={probe.zone} probe={probe} />
              ))}
            </>
          ) : null}

          {(Object.keys(CAPTIONS) as (keyof typeof CAPTIONS)[]).map((caption) => (
            <text
              key={caption}
              className="water-schematic__caption"
              x={CAPTIONS[caption].x}
              y={CAPTIONS[caption].y}
              textAnchor="middle"
            >
              {t(`water.schematic.${caption}`)}
            </text>
          ))}
        </svg>
      </div>

      <ul className="water-schematic__legend" aria-label={t("water.schematic.legend")}>
        {(["wet", "dry", "faulty"] as const).map((state) => (
          <li key={state} className="water-schematic__legend-item">
            <span className={bem("water-schematic__swatch", [state])} aria-hidden="true" />
            {t(`water.schematic.${state}`)}
          </li>
        ))}
        {hasFloats
          ? (["floatOk", "floatTripped"] as const).map((item) => (
              <li key={item} className="water-schematic__legend-item">
                <span
                  className={bem("water-schematic__swatch", [
                    item === "floatOk" ? "float-ok" : "float-tripped",
                  ])}
                  aria-hidden="true"
                />
                {t(`water.schematic.${item}`)}
              </li>
            ))
          : null}
        {hasProbes
          ? (["probeDry", "probeFlooded"] as const).map((item) => (
              <li key={item} className="water-schematic__legend-item">
                <span
                  className={bem("water-schematic__swatch", [
                    item === "probeDry" ? "probe-dry" : "probe-flooded",
                  ])}
                  aria-hidden="true"
                />
                {t(`water.schematic.${item}`)}
              </li>
            ))
          : null}
      </ul>
    </div>
  );
}
