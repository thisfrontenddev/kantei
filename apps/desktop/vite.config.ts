import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";
import { devPort } from "../../scripts/ports.ts";

export default defineConfig(async () => ({
  plugins: [react(), tailwindcss()],
  // Keep Rust compiler output visible when running under `tauri dev`.
  clearScreen: false,
  server: {
    // The port given by `scripts/dev.ts` (which tells Tauri the same one) or
    // by a preview tool, else the first free one from 1420: several
    // worktrees can run at the same time.
    port: await devPort(),
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  test: {
    environment: "node",
    include: ["src/**/*.test.ts"],
  },
}));
