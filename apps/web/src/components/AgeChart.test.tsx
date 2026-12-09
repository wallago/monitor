import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { AgeChart, formatAge } from "./AgeChart";

test("formats ages for the axis", () => {
  expect(formatAge(45)).toBe("45 s");
  expect(formatAge(180)).toBe("3 min");
  expect(formatAge(7200)).toBe("2 h");
  expect(formatAge(172800)).toBe("2 d");
});

test("says so before the first check", () => {
  render(<AgeChart samples={[]} />);
  expect(screen.getByText("No checks yet.")).toBeDefined();
});

test("draws the checks it has", () => {
  render(
    <AgeChart
      samples={[
        { t: 0, up: true, age: 30 },
        { t: 60, up: false, age: 200 },
      ]}
    />,
  );
  expect(screen.getByRole("img").getAttribute("aria-label")).toContain("up to 3 min");
});
