/** One check, as a beat shows it. */
interface Beat {
  /** Seconds since the Unix epoch. */
  t: number;
  up: boolean;
}

/** Props of {@link Heartbeat}. */
interface HeartbeatProps {
  samples: Beat[];
  /** How many beats to show; the newest is on the right. */
  count: number;
}

/** The last checks of a device or a service as a row of beats: green when online, red when not. */
export function Heartbeat({ samples, count }: HeartbeatProps) {
  const shown = samples.slice(-count);
  const down = shown.filter((sample) => !sample.up).length;
  // Slots not checked yet, keyed apart from samples' timestamps, which are positive.
  const empty = Array.from({ length: count - shown.length }, (_, i) => -1 - i);
  return (
    <span
      className="heartbeat"
      role="img"
      aria-label={`Last ${shown.length} checks: ${shown.length - down} up, ${down} down`}
    >
      {empty.map((slot) => (
        <i key={slot} />
      ))}
      {shown.map((sample) => (
        <i key={sample.t} className={sample.up ? "up" : "down"} />
      ))}
    </span>
  );
}
