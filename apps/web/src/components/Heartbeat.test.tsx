import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { Heartbeat } from "./Heartbeat";

test("shows the newest checks, counting ups and downs", () => {
  const samples = [true, false, true, true].map((up, t) => ({ t: t + 1, up, age: null }));
  render(<Heartbeat samples={samples} count={3} />);
  expect(screen.getByRole("img", { name: "Last 3 checks: 2 up, 1 down" })).toBeDefined();
});
