import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { cleanup, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, expect, it } from "vitest";
import { ErrorPage } from "./Error";
import type { ErrorCode } from "./types";

afterEach(cleanup);

function show(code: ErrorCode) {
  render(
    <MemoryRouter>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <ErrorPage code={code} />
      </LocaleProvider>
    </MemoryRouter>,
  );
}

it("shows the status code of a failure that has one", () => {
  show("not-found");
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("404");
});

it("shows only the icon where there is no code to show", () => {
  show("not-configured");
  expect(screen.queryByRole("heading", { level: 1 })).toBeNull();
  screen.getByRole("heading", { level: 2 });
});
