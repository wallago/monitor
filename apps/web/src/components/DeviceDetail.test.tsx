import { render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { DeviceDetail } from "./DeviceDetail";

test("shows an offline device as down, with its uptime", () => {
  render(
    <DeviceDetail
      device={{
        id: "personal:sponge",
        name: "sponge",
        detail: "10.100.0.3/32",
        online: false,
        lastSeen: null,
        samples: [
          { t: 0, up: true, age: 10 },
          { t: 60, up: false, age: null },
        ],
      }}
      network="Personal network (wg0)"
      now={120}
      onBack={vi.fn()}
    />,
  );
  expect(screen.getByRole("heading", { name: "sponge" })).toBeDefined();
  expect(screen.getByText("Down")).toBeDefined();
  expect(screen.getByText("Offline")).toBeDefined();
  expect(screen.getByText("never")).toBeDefined();
  expect(screen.getByText("50.0%")).toBeDefined();
});
