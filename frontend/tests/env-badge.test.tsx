import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { EnvBadge } from "@/shared/components/env-badge";

describe("EnvBadge", () => {
  it("renders the environment name", () => {
    render(<EnvBadge appEnv="dev-local" />);

    expect(screen.getByText("dev-local")).toBeDefined();
  });
});
