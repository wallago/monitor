import { fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { ServerSetting } from "./ServerSetting";

test("says the site's own server is used until an address is saved", () => {
  render(<ServerSetting server="" open={false} onSave={vi.fn()} />);
  expect(screen.getByText("Server: this site")).toBeDefined();
});

test("saves the address the user types", () => {
  const onSave = vi.fn();
  render(<ServerSetting server="" open={true} onSave={onSave} />);
  fireEvent.change(screen.getByLabelText("Server address"), {
    target: { value: "http://10.100.0.1:3000" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(onSave).toHaveBeenCalledWith("http://10.100.0.1:3000");
});

test("opens the form from the server button and cancels it", () => {
  const onSave = vi.fn();
  render(<ServerSetting server="" open={false} onSave={onSave} />);
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Server: this site" }));
  expect(screen.getByRole("dialog", { name: "Server" })).toBeDefined();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(onSave).not.toHaveBeenCalled();
});

test("can't be cancelled while the app needs an address", () => {
  render(<ServerSetting server="" open={true} onSave={vi.fn()} />);
  expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
});
