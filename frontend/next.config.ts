import type { NextConfig } from "next";
import { loadEnv } from "./src/shared/utils/env";

// Fail fast at dev, build and start when the public environment variables are missing or unsafe.
loadEnv();

const nextConfig: NextConfig = {
  turbopack: {
    rules: {
      "*.css": {
        loaders: ["@tailwindcss/turbopack"],
        as: "*.css",
      },
    },
  },
};

export default nextConfig;
