import { type PointerEvent, useState } from "react";

/** A point of a series: its value, and the peak around it when the point sums up a minute. */
export interface Point {
  /** Seconds since the Unix epoch. */
  t: number;
  v: number | null;
  peak?: number | null;
}

/** A line of the chart. */
export interface Series {
  label: string;
  /** A CSS colour, such as `var(--accent)`. */
  color: string;
  points: Point[];
}

/** Props of {@link ResourceChart}. */
interface ResourceChartProps {
  title: string;
  series: Series[];
  /** Formats a value for the axis and the readout. */
  format: (value: number) => string;
  /** Fixed top of the axis, as 100 for a percentage; else it fits the data. */
  top?: number | undefined;
  /** A line under the title, such as totals over the range. */
  note?: string | undefined;
  /**
   * Seconds between two points past which the machine counts as off: the
   * line breaks there, and the span is shaded as offline.
   */
  gap?: number | undefined;
  /** Start and end of the axis, in seconds since the Unix epoch; else it fits the data. */
  span?: [number, number] | undefined;
}

/** The drawing's size, in its own units; it scales to the card's width. */
const W = 600;
const H = 200;
/** Room for the axes' labels. */
const LEFT = 56;
const RIGHT = 8;
const TOP = 10;
const BOTTOM = 24;

/** "14:05", in the device's time zone. */
function clock(t: number): string {
  return new Date(t * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

/** "Dec 3", in the device's time zone. */
function day(t: number): string {
  return new Date(t * 1000).toLocaleDateString([], { month: "short", day: "numeric" });
}

/** Over more than a day and a half, axis labels name days rather than times. */
const DAYS_FROM = 36 * 3600;

/**
 * Spans from `from` to `to` with no time in `times` for longer than `gap`:
 * when the machine was off or out of reach. Edges count too.
 */
export function gaps(times: number[], gap: number, from: number, to: number): [number, number][] {
  const sorted = [...new Set(times)].sort((a, b) => a - b);
  const found: [number, number][] = [];
  let previous = from;
  for (const t of [...sorted, to]) {
    if (t - previous > gap) {
      found.push([previous, t]);
    }
    previous = Math.max(previous, t);
  }
  return found;
}

/** `points` cut where two follow each other more than `gap` seconds apart. */
function split(points: Point[], gap: number): Point[][] {
  const parts: Point[][] = [];
  let previous: number | null = null;
  for (const point of points) {
    const last = parts[parts.length - 1];
    if (last === undefined || previous === null || point.t - previous > gap) {
      parts.push([point]);
    } else {
      last.push(point);
    }
    previous = point.t;
  }
  return parts;
}

/** The smallest of 1, 2, 2.5 or 5 times a power of ten at or above `value`. */
export function niceTop(value: number): number {
  if (value <= 0) {
    return 1;
  }
  const power = 10 ** Math.floor(Math.log10(value));
  const step = [1, 2, 2.5, 5, 10].find((factor) => factor * power >= value) ?? 10;
  return step * power;
}

/**
 * Values over time, one line per series, as a card. Where a point sums up a
 * minute, a light band rises from its mean to its peak.
 */
export function ResourceChart({
  title,
  series,
  format,
  top,
  note,
  gap = Number.POSITIVE_INFINITY,
  span,
}: ResourceChartProps) {
  const [hover, setHover] = useState<number | null>(null);
  const times = series.flatMap((line) => line.points.map((point) => point.t));
  const values = series.flatMap((line) =>
    line.points.flatMap((point) => [point.v, point.peak ?? null]),
  );
  const known = values.filter((value): value is number => value !== null);
  const legend = (
    <span className="legend">
      {series.map((line) => (
        <span key={line.label}>
          <span className="swatch" style={{ background: line.color }} />
          {line.label}
        </span>
      ))}
    </span>
  );
  if (times.length === 0 || known.length === 0) {
    return (
      <section className="card resource-chart" aria-label={title}>
        <h3>
          <span className="grow">{title}</span>
          {legend}
        </h3>
        <p className="empty">No data yet.</p>
      </section>
    );
  }

  const first = span?.[0] ?? Math.min(...times);
  const end = span?.[1] ?? Math.max(...times);
  const start = first >= end ? end - 60 : first;
  const axisTop = top ?? niceTop(Math.max(...known));
  const x = (t: number) => LEFT + ((t - start) / (end - start)) * (W - LEFT - RIGHT);
  const y = (value: number) =>
    TOP + (1 - Math.min(Math.max(value, 0), axisTop) / axisTop) * (H - TOP - BOTTOM);

  /** One path per run of known values, broken where the machine was off. */
  const runs = (points: Point[], pick: (point: Point) => number | null | undefined) => {
    let d = "";
    for (const part of split(points, gap)) {
      let drawing = false;
      for (const point of part) {
        const value = pick(point);
        if (value === null || value === undefined) {
          drawing = false;
          continue;
        }
        d += `${drawing ? "L" : "M"}${x(point.t).toFixed(1)},${y(value).toFixed(1)}`;
        drawing = true;
      }
    }
    return d;
  };

  /** The band from each point's mean up to its peak, broken where the machine was off. */
  const band = (points: Point[]) =>
    split(points, gap)
      .map((part) => {
        const known = part.filter(
          (point): point is Point & { v: number; peak: number } =>
            point.v !== null && point.peak !== null && point.peak !== undefined,
        );
        if (known.length < 2) {
          return "";
        }
        const up = known.map((point) => `${x(point.t).toFixed(1)},${y(point.peak).toFixed(1)}`);
        const down = known
          .slice()
          .reverse()
          .map((point) => `${x(point.t).toFixed(1)},${y(point.v).toFixed(1)}`);
        return `M${up.join("L")}L${down.join("L")}Z`;
      })
      .join("");

  const offline = gaps(times, gap, start, end);

  const move = (event: PointerEvent<SVGSVGElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    const t =
      start +
      (((event.clientX - box.left) / (box.width || 1)) * W - LEFT) /
        ((W - LEFT - RIGHT) / (end - start));
    let nearest = times[0] ?? t;
    for (const time of times) {
      if (Math.abs(time - t) < Math.abs(nearest - t)) nearest = time;
    }
    setHover(nearest);
  };

  const label = end - start > DAYS_FROM ? day : clock;
  const ticks = [0, axisTop / 2, axisTop];
  const labels = [start, start + (end - start) / 2, end];
  const readout =
    hover === null
      ? null
      : [
          end - start > DAYS_FROM ? `${day(hover)} ${clock(hover)}` : clock(hover),
          ...series.map((line) => {
            const point = line.points.find((candidate) => candidate.t === hover);
            return `${line.label} ${point?.v == null ? "–" : format(point.v)}`;
          }),
        ].join(" · ");

  return (
    <section className="card resource-chart" aria-label={title}>
      <h3>
        <span className="grow">{title}</span>
        {legend}
      </h3>
      {note && <p className="note">{note}</p>}
      <figure className="chart">
        <svg
          viewBox={`0 0 ${W} ${H}`}
          role="img"
          aria-label={`${title}, from ${label(start)} to ${label(end)}`}
          onPointerMove={move}
          onPointerDown={move}
          onPointerLeave={() => setHover(null)}
        >
          {ticks.map((tick) => (
            <g key={tick} className="grid">
              <line x1={LEFT} x2={W - RIGHT} y1={y(tick)} y2={y(tick)} />
              <text x={LEFT - 6} y={y(tick)} textAnchor="end" dominantBaseline="middle">
                {format(tick)}
              </text>
            </g>
          ))}
          {labels.map((t, i) => (
            <text
              key={t}
              x={x(t)}
              y={H - 6}
              textAnchor={i === 0 ? "start" : i === labels.length - 1 ? "end" : "middle"}
            >
              {label(t)}
            </text>
          ))}
          {offline.map(([from, to]) => (
            <rect
              key={from}
              className="offline"
              x={x(from)}
              y={TOP}
              width={Math.max(1, x(to) - x(from))}
              height={H - TOP - BOTTOM}
            >
              <title>{`Offline from ${label(from)} to ${label(to)}`}</title>
            </rect>
          ))}
          {series.map((line) => (
            <g key={line.label}>
              <path d={band(line.points)} fill={line.color} opacity={0.15} />
              <path
                d={runs(line.points, (point) => point.v)}
                fill="none"
                stroke={line.color}
                strokeWidth={2}
                strokeLinejoin="round"
              />
            </g>
          ))}
          {hover !== null && (
            <g className="hover">
              <line x1={x(hover)} x2={x(hover)} y1={TOP} y2={H - BOTTOM} />
            </g>
          )}
        </svg>
        <figcaption className={readout ? "readout" : "readout muted"}>
          {readout ?? "Point at the chart to read a value."}
        </figcaption>
      </figure>
    </section>
  );
}
