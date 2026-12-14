import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { niceTop, ResourceChart } from "./ResourceChart";

const percent = (value: number) => `${value}%`;

test("rounds the axis top up to a round number", () => {
  expect(niceTop(0)).toBe(1);
  expect(niceTop(7)).toBe(10);
  expect(niceTop(38)).toBe(50);
  expect(niceTop(1_900_000)).toBe(2_000_000);
});

test("says so before the first sample", () => {
  render(
    <ResourceChart
      title="CPU and GPU"
      format={percent}
      series={[{ label: "CPU", color: "red", points: [] }]}
    />,
  );
  expect(screen.getByText("No data yet.")).toBeDefined();
  expect(screen.getByText("CPU")).toBeDefined();
});

test("draws each series with its legend", () => {
  render(
    <ResourceChart
      title="CPU and GPU"
      top={100}
      format={percent}
      note="avg 10%"
      series={[
        {
          label: "CPU",
          color: "green",
          points: [
            { t: 0, v: 10, peak: 30 },
            { t: 60, v: 20, peak: 25 },
          ],
        },
        { label: "GPU", color: "blue", points: [{ t: 0, v: null }] },
      ]}
    />,
  );
  expect(screen.getByRole("img").getAttribute("aria-label")).toContain("CPU and GPU");
  expect(screen.getByText("GPU")).toBeDefined();
  expect(screen.getByText("avg 10%")).toBeDefined();
  expect(screen.getByText("Point at the chart to read a value.")).toBeDefined();
});

test("names days on the axis over a week", () => {
  const week = 7 * 86400;
  render(
    <ResourceChart
      title="Power"
      format={(value) => `${value} W`}
      series={[
        {
          label: "CPU package",
          color: "green",
          points: [
            { t: 0, v: 10, peak: 20 },
            { t: week, v: 12, peak: 30 },
          ],
        },
      ]}
    />,
  );
  const last = new Date(week * 1000).toLocaleDateString([], { month: "short", day: "numeric" });
  expect(screen.getByRole("img").getAttribute("aria-label")).toContain(`to ${last}`);
});
