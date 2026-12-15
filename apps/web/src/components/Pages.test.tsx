import { fireEvent, render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { Pages } from "./Pages";

/** Two pages, each saying whether it is active. */
function renderPages() {
  render(
    <Pages
      label="Views"
      pages={[
        { id: "one", label: "One", render: (active) => `one ${active ? "on" : "off"}` },
        { id: "two", label: "Two", render: (active) => `two ${active ? "on" : "off"}` },
      ]}
    />,
  );
}

/** The tab that is picked. */
function picked(): string | null {
  return screen.getByRole("tab", { selected: true }).textContent;
}

test("moves between pages with the tabs", () => {
  renderPages();
  expect(picked()).toBe("One");
  expect(screen.getByText("two off")).toBeDefined();
  fireEvent.click(screen.getByRole("tab", { name: "Two" }));
  expect(picked()).toBe("Two");
  expect(screen.getByText("two on")).toBeDefined();
  fireEvent.click(screen.getByRole("tab", { name: "One" }));
  expect(picked()).toBe("One");
});

test("moves between pages with a swipe, not a scroll", () => {
  renderPages();
  const pager = screen.getByRole("tabpanel").parentElement?.parentElement;
  if (!pager) throw new Error("no pager");
  const touch = { pointerId: 1, pointerType: "touch" };

  // Up the page: a scroll.
  fireEvent.pointerDown(pager, { ...touch, clientX: 200, clientY: 300 });
  fireEvent.pointerMove(pager, { ...touch, clientX: 190, clientY: 100 });
  fireEvent.pointerUp(pager, { ...touch, clientX: 190, clientY: 100 });
  expect(picked()).toBe("One");

  // To the left: the next page.
  fireEvent.pointerDown(pager, { ...touch, clientX: 300, clientY: 300 });
  fireEvent.pointerMove(pager, { ...touch, clientX: 200, clientY: 305 });
  fireEvent.pointerUp(pager, { ...touch, clientX: 150, clientY: 305 });
  expect(picked()).toBe("Two");

  // Back to the right.
  fireEvent.pointerDown(pager, { ...touch, clientX: 100, clientY: 300 });
  fireEvent.pointerMove(pager, { ...touch, clientX: 200, clientY: 300 });
  fireEvent.pointerUp(pager, { ...touch, clientX: 250, clientY: 300 });
  expect(picked()).toBe("One");
});
