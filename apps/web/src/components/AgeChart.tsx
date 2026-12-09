import { type PointerEvent, useState } from "react";
import type { Sample } from "../history";

/** Props of {@link AgeChart}. */
interface AgeChartProps {
  samples: Sample[];
}

/** The drawing's size, in its own units; it scales to the card's width. */
const W = 600;
const H = 220;
/** Room for the axes' labels. */
const LEFT = 48;
const RIGHT = 8;
const TOP = 10;
const BOTTOM = 24;

/** Round tops for the age axis, in seconds. */
const TOPS = [60, 180, 300, 600, 1800, 3600, 3 * 3600, 6 * 3600, 12 * 3600, 86400, 7 * 86400];

/** "45 s", "3 min", "2 h" or "1 d". */
export function formatAge(seconds: number): string {
  if (seconds < 60) {
    return `${Math.round(seconds)} s`;
  }
  if (seconds < 3600) {
    return `${Math.round(seconds / 60)} min`;
  }
  if (seconds < 86400) {
    return `${Math.round(seconds / 3600)} h`;
  }
  return `${Math.round(seconds / 86400)} d`;
}

/** "14:05", in the device's time zone. */
function clock(t: number): string {
  return new Date(t * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

/**
 * How long since each check the device had last been seen, over time: a
 * healthy WireGuard peer stays under a few minutes, a sleeping one climbs.
 * Checks where it was offline are marked red under the line.
 */
export function AgeChart({ samples }: AgeChartProps) {
  const [hover, setHover] = useState<Sample | null>(null);
  const first = samples[0];
  const last = samples[samples.length - 1];
  if (first === undefined || last === undefined) {
    return <p className="empty">No checks yet.</p>;
  }

  const start = first.t === last.t ? first.t - 60 : first.t;
  const end = last.t;
  const highest = Math.max(0, ...samples.map((sample) => sample.age ?? 0));
  const top = TOPS.find((value) => value >= highest) ?? highest;
  const x = (t: number) => LEFT + ((t - start) / (end - start)) * (W - LEFT - RIGHT);
  const y = (age: number) => TOP + (1 - Math.min(age, top) / top) * (H - TOP - BOTTOM);
  const base = H - BOTTOM;

  // One run of the line per stretch of checks where the device had been seen.
  const runs: Sample[][] = [];
  let run: Sample[] = [];
  for (const sample of samples) {
    if (sample.age === null) {
      if (run.length > 0) runs.push(run);
      run = [];
    } else {
      run.push(sample);
    }
  }
  if (run.length > 0) runs.push(run);
  const line = (points: Sample[]) =>
    points.map((p, i) => `${i === 0 ? "M" : "L"}${x(p.t)},${y(p.age ?? 0)}`).join("");

  const move = (event: PointerEvent<SVGSVGElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    const t =
      start +
      (((event.clientX - box.left) / box.width) * W - LEFT) / ((W - LEFT - RIGHT) / (end - start));
    let nearest = first;
    for (const sample of samples) {
      if (Math.abs(sample.t - t) < Math.abs(nearest.t - t)) nearest = sample;
    }
    setHover(nearest);
  };

  const ticks = [0, top / 2, top];
  const times = [start, start + (end - start) / 2, end];
  return (
    <figure className="chart">
      <svg
        viewBox={`0 0 ${W} ${H}`}
        role="img"
        aria-label={`Time since last seen, from ${clock(start)} to ${clock(end)}, up to ${formatAge(highest)}`}
        onPointerMove={move}
        onPointerLeave={() => setHover(null)}
      >
        <defs>
          <linearGradient id="age-fill" x1="0" x2="0" y1="0" y2="1">
            <stop offset="0" stopColor="var(--accent)" stopOpacity="0.35" />
            <stop offset="1" stopColor="var(--accent)" stopOpacity="0" />
          </linearGradient>
        </defs>
        {ticks.map((tick) => (
          <g key={tick} className="grid">
            <line x1={LEFT} x2={W - RIGHT} y1={y(tick)} y2={y(tick)} />
            <text x={LEFT - 6} y={y(tick)} textAnchor="end" dominantBaseline="middle">
              {formatAge(tick)}
            </text>
          </g>
        ))}
        {times.map((t, i) => (
          <text
            key={t}
            className="axis"
            x={x(t)}
            y={H - 6}
            textAnchor={i === 0 ? "start" : i === times.length - 1 ? "end" : "middle"}
          >
            {clock(t)}
          </text>
        ))}
        {samples
          .filter((sample) => !sample.up)
          .map((sample) => (
            <rect
              key={sample.t}
              className="down"
              x={x(sample.t) - 1}
              y={base - 6}
              width={2}
              height={6}
            />
          ))}
        {runs.map((points) => {
          const head = points[0];
          const tail = points[points.length - 1];
          if (head === undefined || tail === undefined) return null;
          return (
            <g key={head.t}>
              <path
                className="area"
                d={`${line(points)}L${x(tail.t)},${base}L${x(head.t)},${base}Z`}
                fill="url(#age-fill)"
              />
              <path className="line" d={line(points)} />
            </g>
          );
        })}
        {hover && (
          <g className="hover">
            <line x1={x(hover.t)} x2={x(hover.t)} y1={TOP} y2={base} />
            {hover.age !== null && <circle cx={x(hover.t)} cy={y(hover.age)} r={4} />}
          </g>
        )}
      </svg>
      <figcaption className={hover ? "readout" : "readout muted"}>
        {hover
          ? `${clock(hover.t)} · ${hover.up ? "online" : "offline"} · last seen ${
              hover.age === null ? "never" : `${formatAge(hover.age)} before`
            }`
          : "Point at the chart to read a check."}
      </figcaption>
    </figure>
  );
}
